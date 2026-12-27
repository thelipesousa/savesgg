//! O disco de verdade, com cache das pastas já lidas.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use globset::GlobBuilder;
use walkdir::WalkDir;

use crate::paths::norm;
use crate::scan::application::ports::{Disk, Found};
use crate::scan::domain::emulators::EMULATORS;

/// Guarda o conteúdo de cada pasta lida, para checar milhares de caminhos do
/// manifesto sem ir ao disco de novo. Ignora maiúsculas (Windows).
#[derive(Default)]
pub struct DirCache {
    /// pasta (minúsculas) → nome em minúsculas → nome original
    listings: HashMap<String, Option<HashMap<String, String>>>,
}

impl DirCache {
    fn listing(&mut self, dir: &Path) -> Option<&HashMap<String, String>> {
        let key = norm(dir).to_lowercase();
        self.listings
            .entry(key)
            .or_insert_with(|| {
                std::fs::read_dir(dir).ok().map(|rd| {
                    rd.flatten()
                        .map(|e| {
                            let n = e.file_name().to_string_lossy().into_owned();
                            (n.to_lowercase(), n)
                        })
                        .collect()
                })
            })
            .as_ref()
    }

    /// Filhos de `dir` (nomes originais).
    fn children(&mut self, dir: &Path) -> Vec<String> {
        self.listing(dir)
            .map(|l| l.values().cloned().collect())
            .unwrap_or_default()
    }

    fn exists(&mut self, p: &Path) -> bool {
        let (Some(parent), Some(name)) = (p.parent(), p.file_name()) else {
            return p.exists();
        };
        if parent.as_os_str().is_empty() || parent.parent().is_none() {
            return p.exists();
        }
        if !self.exists(parent) {
            return false;
        }
        let name = name.to_string_lossy().to_lowercase();
        if self.listing(parent).is_some_and(|l| l.contains_key(&name)) {
            return true;
        }
        // A listagem traz só nomes longos; um nome curto 8.3 (ex. RUNNER~1, que aparece
        // em %TEMP% e em perfis com nome comprido) só é confirmado indo ao disco.
        name.contains('~') && p.exists()
    }
}

/// Só `*` e `?` são curingas. Colchetes aparecem literais em nomes de pasta do manifesto.
fn has_glob(s: &str) -> bool {
    s.contains(['*', '?'])
}

/// Escapa colchetes para o globset tratá-los como texto.
fn escape_brackets(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '[' => out.push_str("[[]"),
            ']' => out.push_str("[]]"),
            _ => out.push(c),
        }
    }
    out
}

fn matcher(glob: &str) -> Option<globset::GlobMatcher> {
    GlobBuilder::new(&escape_brackets(glob))
        .case_insensitive(true)
        .literal_separator(true)
        .build()
        .ok()
        .map(|g| g.compile_matcher())
}

fn files_under(dir: &Path, out: &mut BTreeSet<PathBuf>) {
    for e in WalkDir::new(dir).into_iter().flatten() {
        if e.file_type().is_file() {
            out.insert(e.into_path());
        }
    }
}

/// Resolve um padrão já expandido, nível por nível, usando o cache de pastas.
/// Adiciona os arquivos encontrados e a pasta-raiz do save.
fn collect(cache: &mut DirCache, pattern: &str, Found { files, roots }: &mut Found) {
    let parts: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
    let Some((first, rest)) = parts.split_first() else {
        return;
    };
    let first_glob = parts.iter().position(|p| has_glob(p));
    let mut current = vec![PathBuf::from(format!("{first}/"))];
    for comp in rest {
        let mut next = Vec::new();
        if *comp == "**" {
            // Raro no manifesto: casa o resto do padrão andando nas subpastas.
            let Some(m) = matcher(pattern) else { return };
            for dir in &current {
                for e in WalkDir::new(dir).min_depth(1).into_iter().flatten() {
                    if m.is_match(norm(e.path())) {
                        next.push(e.into_path());
                    }
                }
            }
            current = next;
            break;
        }
        if has_glob(comp) {
            let Some(m) = matcher(comp) else { return };
            for dir in &current {
                for child in cache.children(dir) {
                    if m.is_match(&child) {
                        next.push(dir.join(child));
                    }
                }
            }
        } else {
            for dir in &current {
                let p = dir.join(comp);
                if cache.exists(&p) {
                    next.push(p);
                }
            }
        }
        if next.is_empty() {
            return;
        }
        current = next;
    }
    let before = files.len();
    for p in &current {
        if p.is_file() {
            files.insert(p.clone());
        } else if p.is_dir() {
            files_under(p, files);
        }
    }
    if files.len() == before {
        return;
    }
    match first_glob {
        Some(idx) => {
            roots.insert(PathBuf::from(parts[..idx].join("/")));
        }
        None => {
            for p in current {
                let root = if p.is_file() {
                    p.parent().map(Path::to_path_buf)
                } else {
                    Some(p)
                };
                roots.extend(root);
            }
        }
    }
}

impl Disk for DirCache {
    fn collect(&mut self, pattern: &str, found: &mut Found) {
        collect(self, pattern, found);
    }

    fn files_under(&self, dir: &Path) -> BTreeSet<PathBuf> {
        let mut out = BTreeSet::new();
        files_under(dir, &mut out);
        out
    }

    fn size_and_newest(&self, files: &BTreeSet<PathBuf>) -> (u64, Option<DateTime<Utc>>) {
        let mut total = 0;
        let mut newest: Option<DateTime<Utc>> = None;
        for m in files.iter().filter_map(|f| f.metadata().ok()) {
            total += m.len();
            if let Ok(t) = m.modified() {
                let t: DateTime<Utc> = t.into();
                newest = Some(newest.map_or(t, |n| n.max(t)));
            }
        }
        (total, newest)
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn sub_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        let Ok(rd) = fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut v: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect();
        v.sort();
        v
    }

    fn any_file(&self, dir: &Path, depth: usize, wanted: &dyn Fn(&Path) -> bool) -> bool {
        WalkDir::new(dir)
            .max_depth(depth)
            .into_iter()
            .flatten()
            .any(|e| e.file_type().is_file() && wanted(e.path()))
    }
}

/// Executáveis de emuladores conhecidos até 3 níveis abaixo das pastas dadas.
pub fn find_emulator_roots(search_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let exes: Vec<String> = EMULATORS
        .iter()
        .flat_map(|e| e.exes.iter().map(|x| x.to_lowercase()))
        .collect();
    let mut found = BTreeSet::new();
    for dir in search_dirs {
        for e in WalkDir::new(dir).max_depth(3).into_iter().flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if e.file_type().is_file()
                && exes.contains(&name)
                && let Some(parent) = e.path().parent()
            {
                found.insert(parent.to_path_buf());
            }
        }
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(p: &Path, bytes: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![b'x'; bytes]).unwrap();
    }

    /// Nome curto 8.3 do Windows (ex. `RUNNER~1`) para um caminho que existe.
    #[cfg(windows)]
    fn short_path(p: &std::path::Path) -> std::path::PathBuf {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let wide: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
        let mut buf = vec![0u16; 1024];
        // SAFETY: `wide` termina em zero e `buf` tem o tamanho informado.
        let n = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(
                wide.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        } as usize;
        std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]))
    }

    #[cfg(windows)]
    #[test]
    fn dir_cache_accepts_short_8_3_names() {
        let t = tempfile::tempdir().unwrap();
        let long_name = t.path().join("Pasta Com Nome Bem Comprido");
        touch(&long_name.join("slot.sav"), 1);
        let short_name = short_path(&long_name);
        if short_name.file_name() == long_name.file_name() {
            eprintln!("nomes 8.3 desligados neste volume; teste sem efeito");
            return;
        }
        let mut cache = DirCache::default();
        assert!(cache.exists(&short_name.join("slot.sav")), "{short_name:?}");
        assert!(!cache.exists(&short_name.join("outro.sav")));
    }

    #[test]
    fn dir_cache_ignores_case() {
        let t = tempfile::tempdir().unwrap();
        touch(&t.path().join("Pasta/Arquivo.SAV"), 1);
        let mut cache = DirCache::default();
        assert!(cache.exists(&t.path().join("pasta/arquivo.sav")));
        assert!(!cache.exists(&t.path().join("pasta/outro.sav")));
        assert!(!cache.exists(&t.path().join("nada/arquivo.sav")));
    }
}
