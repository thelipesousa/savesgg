//! Pasta de preparação no disco: `<base>/SavesGG/...` e o `estado.json` ao lado.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::backup::{LibraryIndex, SnapshotRef, backup_root, load_meta};
use crate::cloud::application::ports::StagingArea;
use crate::cloud::domain::error::CloudError;
use crate::cloud::domain::names::{is_valid_game, parse_remote_file};
use crate::cloud::domain::sync_state::{INDEX_PATH, LocalVersion, SyncState};

/// Estado da sincronização, guardado na preparação (fora da pasta `SavesGG`).
pub const STATE_FILE: &str = "estado.json";

pub struct FsStaging {
    root: PathBuf,
}

impl FsStaging {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        FsStaging { root: root.into() }
    }
}

fn local(e: impl std::fmt::Display) -> CloudError {
    CloudError::Local(e.to_string())
}

/// Pasta que não existe é vazia; pasta que não dá para ler é erro.
fn read_dir(dir: &Path) -> Result<Vec<fs::DirEntry>, CloudError> {
    match fs::read_dir(dir) {
        Ok(entries) => Ok(entries.flatten().collect()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(local(e)),
    }
}

impl StagingArea for FsStaging {
    fn load_state(&self) -> SyncState {
        fs::read_to_string(self.root.join(STATE_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn save_state(&self, state: &SyncState) -> Result<(), CloudError> {
        let json = serde_json::to_vec_pretty(state).map_err(local)?;
        fs::create_dir_all(&self.root).map_err(local)?;
        crate::backup_write_atomic(&self.root.join(STATE_FILE), &json).map_err(local)
    }

    fn versions(&self) -> Result<Vec<LocalVersion>, CloudError> {
        let mut out = Vec::new();
        for folder in read_dir(&backup_root(&self.root))? {
            let game = folder.file_name().to_string_lossy().into_owned();
            if !folder.path().is_dir() || !is_valid_game(&game) {
                continue;
            }
            for file in read_dir(&folder.path())? {
                let name = file.file_name().to_string_lossy().into_owned();
                if let Some((stem, "json")) = parse_remote_file(&name) {
                    out.push(LocalVersion {
                        game: game.clone(),
                        stem,
                        has_zip: file.path().with_extension("zip").is_file(),
                    });
                }
            }
        }
        out.sort_by(|a, b| (&a.game, &a.stem).cmp(&(&b.game, &b.stem)));
        Ok(out)
    }

    fn local_path(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    fn exists(&self, path: &str) -> bool {
        self.local_path(path).exists()
    }

    fn is_file(&self, path: &str) -> bool {
        self.local_path(path).is_file()
    }

    /// Lê aos pedaços: um zip grande não vai para a memória.
    fn hash(&self, path: &str) -> Result<(String, u64), CloudError> {
        let mut f = fs::File::open(self.local_path(path)).map_err(local)?;
        let mut h = blake3::Hasher::new();
        let n = std::io::copy(&mut f, &mut h).map_err(local)?;
        Ok((h.finalize().to_hex().to_string(), n))
    }

    fn remove(&self, path: &str) -> Result<(), CloudError> {
        fs::remove_file(self.local_path(path)).map_err(local)
    }

    /// Baixa para `<destino>.tmp` e renomeia.
    fn receive(
        &self,
        path: &str,
        download: &dyn Fn(&Path) -> Result<(), CloudError>,
    ) -> Result<(), CloudError> {
        let dest = self.local_path(path);
        if let Some(d) = dest.parent() {
            fs::create_dir_all(d).map_err(local)?;
        }
        let mut tmp = dest.as_os_str().to_os_string();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        if let Err(e) = download(&tmp) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        fs::rename(&tmp, dest).map_err(local)
    }

    /// O índice comum só junta versões com o `.zip` ao lado.
    fn add_to_index(&self) -> Result<(), CloudError> {
        let versions = self.versions()?;
        if versions.is_empty() {
            return Ok(());
        }
        let mut idx = LibraryIndex::load(&self.root).map_err(local)?;
        let mut changed = !self.is_file(INDEX_PATH);
        for v in versions {
            let refs = idx.games.entry(v.game.clone()).or_default();
            if refs.iter().any(|r| r.stem == v.stem) {
                continue;
            }
            changed = true;
            let Ok(meta) = load_meta(&self.root, &v.game, &v.stem) else {
                continue;
            };
            refs.push(SnapshotRef {
                stem: v.stem,
                created: meta.created,
                pinned: meta.pinned,
                content_hash: meta.content_hash,
                total_bytes: meta.total_bytes,
                seguranca: meta.seguranca,
            });
            refs.sort_by_key(|r| r.created);
        }
        if !changed {
            return Ok(());
        }
        idx.save_atomic(&self.root).map_err(local)
    }

    fn created_at(&self, game: &str, stem: &str) -> Option<DateTime<Utc>> {
        Some(load_meta(&self.root, game, stem).ok()?.created)
    }
}
