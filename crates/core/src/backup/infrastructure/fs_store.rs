//! Um destino no disco.
//!
//! ```text
//! <destino>\SavesGG\
//!   biblioteca.json
//!   <jogo-id>\2026-11-20_21-40-05.zip
//!   <jogo-id>\2026-11-20_21-40-05.json
//! ```

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use super::atomic::{copy_atomic, write_atomic};
use super::save_files::stream_file;
use crate::CoreError;
use crate::backup::application::ports::{BackupStore, VersionId, VersionReader};
use crate::backup::domain::index::LibraryIndex;
use crate::backup::domain::snapshot::SnapshotMeta;

pub const APP_FOLDER: &str = "SavesGG";
pub const INDEX_FILE: &str = "biblioteca.json";

/// `<destino>\SavesGG`.
pub fn backup_root(dest_root: &Path) -> PathBuf {
    dest_root.join(APP_FOLDER)
}

/// Caminhos do zip e do json de uma versão.
pub fn snapshot_paths(dest_root: &Path, game_id: &str, stem: &str) -> (PathBuf, PathBuf) {
    let dir = backup_root(dest_root).join(game_id);
    (
        dir.join(format!("{stem}.zip")),
        dir.join(format!("{stem}.json")),
    )
}

fn fmt_err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Format(e.to_string())
}

/// Ponto de falha simulado nos testes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailPoint {
    Never,
    #[cfg_attr(not(test), allow(dead_code))]
    BeforeRename,
    /// Simula o jogo gravando o primeiro arquivo entre a leitura e a cópia.
    #[cfg_attr(not(test), allow(dead_code))]
    ChangeBetweenPasses,
}

pub struct FsBackupStore {
    root: PathBuf,
    fail: FailPoint,
}

impl FsBackupStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::failing(root, FailPoint::Never)
    }

    pub fn failing(root: impl Into<PathBuf>, fail: FailPoint) -> Self {
        FsBackupStore {
            root: root.into(),
            fail,
        }
    }

    fn write_zip(
        &self,
        tmp: &Path,
        meta: &SnapshotMeta,
        sources: &[&Path],
    ) -> Result<(), CoreError> {
        let mut zw = zip::ZipWriter::new(fs::File::create(tmp)?);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        if self.fail == FailPoint::ChangeBetweenPasses {
            fs::OpenOptions::new()
                .append(true)
                .open(sources[0])?
                .write_all(b"gravando")?;
        }
        // 2ª passada: copia em blocos para o zip e confere que o arquivo não mudou
        // desde a primeira (jogo gravando sem travar o arquivo = versão pela metade).
        for (f, path) in meta.files.iter().zip(sources) {
            let opts = opts.large_file(f.size >= u32::MAX as u64);
            zw.start_file(f.zip_path.as_str(), opts).map_err(fmt_err)?;
            let (size, hash) = stream_file(path, |chunk| zw.write_all(chunk))?;
            if size != f.size || hash != f.blake3 {
                return Err(CoreError::FileChanged(path.to_path_buf()));
            }
        }
        zw.finish().map_err(fmt_err)?.sync_all()?;
        Ok(())
    }
}

impl BackupStore for FsBackupStore {
    fn location(&self) -> &Path {
        &self.root
    }

    fn is_available(&self) -> bool {
        self.root.is_dir()
    }

    fn load_index(&self) -> Result<LibraryIndex, CoreError> {
        LibraryIndex::load(&self.root)
    }

    fn save_index(&self, index: &LibraryIndex) -> Result<(), CoreError> {
        index.save_atomic(&self.root)
    }

    fn rebuild_index(&self) -> LibraryIndex {
        LibraryIndex::rebuild_from_sidecars(&self.root)
    }

    fn load_meta(&self, game_id: &str, stem: &str) -> Result<SnapshotMeta, CoreError> {
        let (_, json) = snapshot_paths(&self.root, game_id, stem);
        serde_json::from_str(&fs::read_to_string(json)?).map_err(fmt_err)
    }

    fn save_meta(&self, game_id: &str, stem: &str, meta: &SnapshotMeta) -> Result<(), CoreError> {
        let (_, json) = snapshot_paths(&self.root, game_id, stem);
        write_atomic(&json, &serde_json::to_vec_pretty(meta).map_err(fmt_err)?)
    }

    fn has_zip(&self, game_id: &str, stem: &str) -> bool {
        snapshot_paths(&self.root, game_id, stem).0.exists()
    }

    /// Grava `.tmp` e só renomeia quando tudo estiver no disco.
    fn write_version(
        &self,
        stem: &str,
        meta: &SnapshotMeta,
        sources: &[&Path],
    ) -> Result<(), CoreError> {
        let (zip, json) = snapshot_paths(&self.root, &meta.game_id, stem);
        let tmp = zip.with_extension("zip.tmp");
        fs::create_dir_all(backup_root(&self.root).join(&meta.game_id))?;
        let write = || {
            self.write_zip(&tmp, meta, sources)?;
            if self.fail == FailPoint::BeforeRename {
                return Err(CoreError::Io(std::io::Error::other("falha simulada")));
            }
            fs::rename(&tmp, &zip)?;
            self.save_meta(&meta.game_id, stem, meta)
        };
        write().inspect_err(|_| {
            for file in [&tmp, &zip, &json] {
                let _ = fs::remove_file(file);
            }
        })
    }

    fn delete_version(&self, game_id: &str, stem: &str) {
        let (zip, json) = snapshot_paths(&self.root, game_id, stem);
        let _ = fs::remove_file(zip);
        let _ = fs::remove_file(json);
    }

    fn open_version(&self, game_id: &str, stem: &str) -> Result<Box<dyn VersionReader>, CoreError> {
        let (zip, _) = snapshot_paths(&self.root, game_id, stem);
        let archive = zip::ZipArchive::new(fs::File::open(zip)?).map_err(fmt_err)?;
        Ok(Box::new(ZipVersion(archive)))
    }

    fn complete_versions(&self) -> Vec<VersionId> {
        let Ok(games) = fs::read_dir(backup_root(&self.root)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for g in games.flatten().filter(|e| e.path().is_dir()) {
            let Ok(files) = fs::read_dir(g.path()) else {
                continue;
            };
            for zip in files.flatten().map(|f| f.path()) {
                if zip.extension().is_some_and(|x| x == "zip")
                    && zip.with_extension("json").is_file()
                    && let Some(stem) = zip.file_stem()
                {
                    out.push(VersionId {
                        game_id: g.file_name().to_string_lossy().into_owned(),
                        stem: stem.to_string_lossy().into_owned(),
                    });
                }
            }
        }
        out.sort();
        out
    }

    fn has_version(&self, version: &VersionId) -> bool {
        let (zip, json) = self.version_files(version);
        zip.is_file() && json.is_file()
    }

    fn version_files(&self, version: &VersionId) -> (PathBuf, PathBuf) {
        snapshot_paths(&self.root, &version.game_id, &version.stem)
    }

    fn import(&self, version: &VersionId, zip: &Path, json: &Path) -> Result<(), CoreError> {
        let (to_zip, to_json) = self.version_files(version);
        fs::create_dir_all(backup_root(&self.root).join(&version.game_id))?;
        copy_atomic(zip, &to_zip)?;
        copy_atomic(json, &to_json)
    }

    fn clear(&self) {
        let _ = fs::remove_dir_all(backup_root(&self.root));
    }
}

struct ZipVersion(zip::ZipArchive<fs::File>);

impl VersionReader for ZipVersion {
    fn read(&mut self, zip_path: &str) -> Result<Vec<u8>, CoreError> {
        let mut bytes = Vec::new();
        self.0
            .by_name(zip_path)
            .map_err(fmt_err)?
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

impl LibraryIndex {
    /// Lê o índice do destino e completa com as versões cujos `.json` existem mas não
    /// estão nele (índice sumido, corrompido ou sobrescrito por outro PC na nuvem).
    pub fn load(dest_root: &Path) -> Result<Self, CoreError> {
        let path = backup_root(dest_root).join(INDEX_FILE);
        let mut idx: LibraryIndex = match fs::read_to_string(&path) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_default(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.into()),
        };
        idx.merge_sidecars(dest_root);
        Ok(idx)
    }

    /// Índice montado só pelos `.json` (ignora o `biblioteca.json`).
    pub fn rebuild_from_sidecars(dest_root: &Path) -> Self {
        let mut idx = Self::default();
        idx.merge_sidecars(dest_root);
        idx.games.retain(|_, v| !v.is_empty());
        idx
    }

    /// Os `<jogo>/<stem>.json` (com o `.zip` ao lado) são a fonte da verdade.
    fn merge_sidecars(&mut self, dest_root: &Path) {
        let Ok(games) = fs::read_dir(backup_root(dest_root)) else {
            return;
        };
        for game_dir in games.flatten().filter(|e| e.path().is_dir()) {
            let Ok(files) = fs::read_dir(game_dir.path()) else {
                continue;
            };
            for f in files.flatten() {
                let p = f.path();
                if p.extension().is_none_or(|x| x != "json") || !p.with_extension("zip").is_file() {
                    continue;
                }
                let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                    continue;
                };
                let Some(meta) = fs::read_to_string(&p)
                    .ok()
                    .and_then(|t| serde_json::from_str::<SnapshotMeta>(&t).ok())
                else {
                    continue;
                };
                if !self.has(&meta.game_id, &stem) {
                    self.add(&meta.game_id, meta.to_ref(stem));
                }
            }
        }
    }

    pub fn save_atomic(&self, dest_root: &Path) -> Result<(), CoreError> {
        let dir = backup_root(dest_root);
        fs::create_dir_all(&dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(|e| CoreError::Format(e.to_string()))?;
        write_atomic(&dir.join(INDEX_FILE), &json)
    }
}

/// Apaga temporários (`*.tmp`) deixados por backups interrompidos em `SavesGG\`
/// e `SavesGG\<jogo>\`. Chamar com a trava do destino. Devolve quantos apagou.
pub fn cleanup_temp(dest_root: &Path) -> usize {
    let root = backup_root(dest_root);
    let mut dirs = vec![root.clone()];
    if let Ok(rd) = fs::read_dir(&root) {
        dirs.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    }
    let mut n = 0;
    for d in dirs {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for f in rd.flatten() {
            let p = f.path();
            if p.is_file()
                && p.extension().is_some_and(|x| x == "tmp")
                && fs::remove_file(&p).is_ok()
            {
                n += 1;
            }
        }
    }
    n
}
