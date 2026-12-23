//! A pasta de saves do VODKA ou do Victory no disco.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use super::source::FileSource;
use crate::application::ports::{Container, RawFile, Res, SaveSource, SlotStore, VersionFiles};
use crate::domain::SaveError;
use crate::domain::asav::is_story_slot;
use crate::domain::container::{
    GAME_DIR, TITLE_DIR, USER_DIR, folder_name, is_complete, version_number,
};

/// Acha a pasta dos saves a partir do que o usuário escolheu: a pasta `data`, a pasta
/// que contém `data`, a do jogo (`7952987A`) ou a `saves`.
pub fn resolve(picked: &Path) -> Option<PathBuf> {
    let title_dir = [
        Some(picked.join(TITLE_DIR)),
        Some(picked.join("data").join(TITLE_DIR)),
        Some(picked.to_path_buf()),
        picked.parent().map(Path::to_path_buf),
    ]
    .into_iter()
    .flatten()
    .find(|p| {
        p.is_dir()
            && p.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(TITLE_DIR))
    })?;
    Some(title_dir.join("saves").join(USER_DIR).join(GAME_DIR))
}

pub struct FolderStore {
    root: PathBuf,
}

impl FolderStore {
    /// `root`: o que `resolve` devolveu.
    pub fn new(root: PathBuf) -> Self {
        FolderStore { root }
    }

    /// A pasta do jogo (`7952987A`) ainda existe? Sem ela, nada é criado.
    fn ensure_target(&self) -> Res<()> {
        match self.root.ancestors().nth(3) {
            Some(title) if title.is_dir() => Ok(()),
            _ => Err(SaveError::TargetNotFound),
        }
    }

    /// Só mexe em saves de história: o nome vira caminho de pasta.
    fn slot_dir(&self, name: &str) -> Res<PathBuf> {
        if !is_story_slot(name) {
            return Err(SaveError::UnknownLayout(name.into()));
        }
        Ok(self.root.join(folder_name(name)))
    }

    /// Outro usuário ou outro jogo aqui quer dizer que não é o formato que conhecemos.
    fn ensure_known_parents(&self) -> Res<()> {
        for (level, known) in [(2, USER_DIR), (1, GAME_DIR)] {
            let Some(parent) = self.root.ancestors().nth(level) else {
                continue;
            };
            for dir in sub_dirs(parent)? {
                if !dir.eq_ignore_ascii_case(known) {
                    return Err(SaveError::UnknownLayout(dir));
                }
            }
        }
        Ok(())
    }
}

/// Nomes das subpastas; pasta que não existe é vazia.
fn sub_dirs(dir: &Path) -> Res<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for e in entries {
        let e = e?;
        if e.file_type()?.is_dir() {
            out.push(e.file_name().to_string_lossy().into_owned());
        }
    }
    out.sort();
    Ok(out)
}

fn read_version(dir: &Path) -> Res<VersionFiles> {
    Ok(FileSource::default()
        .read(dir)?
        .into_iter()
        .map(|f| (f.name, f.data))
        .collect())
}

fn write_version(dir: &Path, files: &VersionFiles) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    for (name, data) in files {
        let mut f = fs::File::create_new(dir.join(name))?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    Ok(())
}

impl SlotStore for FolderStore {
    fn containers(&self) -> Res<Vec<Container>> {
        self.ensure_known_parents()?;
        let mut out = Vec::new();
        for dir in sub_dirs(&self.root)? {
            // Ignorar uma pasta estranha faria o Victory apagá-la ao importar o zip.
            let name = dir.split_once('~').map_or("", |(n, _)| n);
            if dir != folder_name(name) {
                return Err(SaveError::UnknownLayout(dir));
            }
            let path = self.root.join(&dir);
            let versions: BTreeMap<u64, String> = sub_dirs(&path)?
                .into_iter()
                .filter_map(|d| Some((version_number(&d)?, d)))
                .collect();
            let mut found = None;
            for (version, v_dir) in versions.iter().rev() {
                let files = read_version(&path.join(v_dir))?;
                // O perfil só é copiado como está; dos saves de história conferimos tudo.
                let ok = if is_story_slot(name) {
                    is_complete(name, &files)
                } else {
                    ["0", "1", "manifest"]
                        .iter()
                        .all(|f| files.contains_key(*f))
                };
                if ok {
                    found = Some(Container {
                        name: name.into(),
                        version: *version,
                        files,
                    });
                    break;
                }
            }
            match found {
                Some(c) => out.push(c),
                // Pasta sem versão nenhuma é só um resto; com versões, é formato novo.
                None if versions.is_empty() => {}
                None => return Err(SaveError::UnknownLayout(dir)),
            }
        }
        Ok(out)
    }

    fn all_files(&self) -> Res<Vec<RawFile>> {
        if !self.root.is_dir() {
            return Ok(Vec::new());
        }
        FileSource::default().read(&self.root)
    }

    fn install(&self, name: &str, files: &VersionFiles) -> Res<u64> {
        self.ensure_target()?;
        let slot = self.slot_dir(name)?;
        // Conta também as pastas `.new` que sobraram de uma gravação interrompida.
        let highest = sub_dirs(&slot)?
            .iter()
            .filter_map(|d| version_number(d.strip_suffix(".new").unwrap_or(d)))
            .max()
            .unwrap_or(0);
        let version = highest
            .checked_add(1)
            .ok_or_else(|| SaveError::UnknownLayout(name.into()))?;
        let temp = slot.join(format!("v{version}.new"));
        let last = slot.join(format!("v{version}"));
        let written = write_version(&temp, files)
            .and_then(|()| fs::rename(&temp, &last))
            .map_err(SaveError::from)
            .and_then(|()| match read_version(&last)? == *files {
                true => Ok(version),
                false => Err(SaveError::VerifyFailed),
            });
        if written.is_err() {
            let _ = fs::remove_dir_all(&temp);
            let _ = self.remove_version(name, version);
        }
        written
    }

    fn remove_version(&self, name: &str, version: u64) -> Res<()> {
        let slot = self.slot_dir(name)?;
        match fs::remove_dir_all(slot.join(format!("v{version}"))) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        // Só sai se ficou vazia (o save não existia antes).
        let _ = fs::remove_dir(&slot);
        Ok(())
    }

    fn remove(&self, name: &str) -> Res<()> {
        match fs::remove_dir_all(self.slot_dir(name)?) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::asav::fixtures::*;
    use crate::domain::container::version_files;

    fn setup() -> (tempfile::TempDir, FolderStore) {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("data").join(TITLE_DIR)).unwrap();
        let store = FolderStore::new(resolve(t.path()).unwrap());
        (t, store)
    }

    fn files(at: u64) -> VersionFiles {
        version_files("SARC0000", &fake_save(&fake_keys(), 2, "SARC0000", "t", at))
    }

    #[test]
    fn accepts_the_folders_a_person_would_pick() {
        let t = tempfile::tempdir().unwrap();
        let data = t.path().join("data");
        assert_eq!(resolve(t.path()), None);
        fs::create_dir_all(data.join(TITLE_DIR).join("saves")).unwrap();
        let expected = data
            .join(TITLE_DIR)
            .join("saves")
            .join(USER_DIR)
            .join(GAME_DIR);
        for p in [
            t.path().to_path_buf(),
            data.clone(),
            data.join(TITLE_DIR),
            data.join(TITLE_DIR).join("saves"),
        ] {
            assert_eq!(resolve(&p), Some(expected.clone()), "{p:?}");
        }
    }

    #[test]
    fn new_version_goes_above_the_others_and_old_ones_stay() {
        let (_t, store) = setup();
        assert!(store.containers().unwrap().is_empty());
        assert_eq!(store.install("SARC0000", &files(1)).unwrap(), 1);
        let slot = store.root.join(folder_name("SARC0000"));
        fs::create_dir(slot.join("v7.new")).unwrap();
        assert_eq!(store.install("SARC0000", &files(2)).unwrap(), 8);
        let c = store.containers().unwrap();
        assert_eq!((c[0].version, &c[0].files), (8, &files(2)));
        assert!(slot.join("v1").is_dir());
    }

    #[test]
    fn half_written_version_is_skipped_like_the_game_does() {
        let (_t, store) = setup();
        store.install("SARC0000", &files(1)).unwrap();
        let half = store.root.join(folder_name("SARC0000")).join("v2");
        fs::create_dir(&half).unwrap();
        fs::write(half.join("0"), b"meio").unwrap();
        assert_eq!(store.containers().unwrap()[0].version, 1);
    }

    #[test]
    fn unknown_formats_are_refused() {
        let (_t, store) = setup();
        let odd = store.root.join(folder_name("SARC0000")).join("v1");
        fs::create_dir_all(&odd).unwrap();
        fs::write(odd.join("0"), b"outro").unwrap();
        assert!(matches!(
            store.containers(),
            Err(SaveError::UnknownLayout(_))
        ));

        let (_t, store) = setup();
        fs::create_dir_all(store.root.join("SARC0000~1234")).unwrap();
        assert!(matches!(
            store.containers(),
            Err(SaveError::UnknownLayout(_))
        ));

        for level in 0..=2 {
            let (_t, store) = setup();
            let parent = store.root.ancestors().nth(level).unwrap();
            fs::create_dir_all(parent.join("outro")).unwrap();
            assert!(matches!(
                store.containers(),
                Err(SaveError::UnknownLayout(_))
            ));
        }
    }

    #[test]
    fn removing_the_only_version_leaves_no_empty_save() {
        let (_t, store) = setup();
        let v = store.install("SARC0000", &files(1)).unwrap();
        store.remove_version("SARC0000", v).unwrap();
        assert!(!store.root.join(folder_name("SARC0000")).exists());
        store.remove("SARC0000").unwrap();
    }

    #[test]
    fn nothing_is_created_when_the_program_is_gone_or_the_name_is_odd() {
        let (t, store) = setup();
        assert!(store.install("..\\x", &files(1)).is_err());
        assert!(store.remove("Player").is_err());
        fs::remove_dir_all(t.path().join("data")).unwrap();
        assert!(matches!(
            store.install("SARC0000", &files(1)),
            Err(SaveError::TargetNotFound)
        ));
        assert!(!t.path().join("data").exists());
    }
}
