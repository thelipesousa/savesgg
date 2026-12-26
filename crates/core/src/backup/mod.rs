//! Motor de backup: uma versão = um zip + um JSON legível, com índice atômico.
//!
//! Camadas: `domain` (versão, índice, retenção e plano de restauração), `application`
//! (criar, restaurar e enviar a fila, por portas) e `infrastructure` (disco). Este
//! arquivo, `restore` e `pending` juntam as peças: recebem a pasta do destino.
//!
//! Alguns nomes continuam em português porque já estão gravados nos backups: o
//! `biblioteca.json` e o campo `seguranca` (ver `tests/backup_compat.rs`).

pub mod application;
pub mod domain;
pub mod infrastructure;
pub mod pending;
pub mod restore;
#[cfg(test)]
mod tests;

use std::path::Path;

use chrono::{DateTime, Utc};

pub use application::create::BackupOutcome;
use application::create::{self, create};
use application::ports::BackupStore;
pub use domain::index::{LibraryIndex, latest_restorable};
pub use domain::snapshot::{FileEntry, SnapshotMeta, SnapshotRef};
pub(crate) use infrastructure::atomic::write_atomic;
use infrastructure::fs_store::{APP_FOLDER, FailPoint, FsBackupStore};
pub use infrastructure::fs_store::{backup_root, cleanup_temp, snapshot_paths};
use infrastructure::save_files::FsSaveFiles;

use crate::CoreError;
use crate::paths::PathContext;
use crate::scan::DetectedGame;

/// Nome da pasta do app dentro de um destino (`SavesGG`).
pub fn library_folder_name() -> &'static str {
    APP_FOLDER
}

/// Faz backup de um jogo para `dest_root`. Só lê os originais.
pub fn backup_game(
    game: &DetectedGame,
    ctx: &PathContext,
    dest_root: &Path,
    keep: usize,
    now: DateTime<Utc>,
) -> Result<BackupOutcome, CoreError> {
    backup_game_inner(game, ctx, dest_root, keep, now, FailPoint::Never)
}

fn backup_game_inner(
    game: &DetectedGame,
    ctx: &PathContext,
    dest_root: &Path,
    keep: usize,
    now: DateTime<Utc>,
    fail: FailPoint,
) -> Result<BackupOutcome, CoreError> {
    let store = FsBackupStore::failing(dest_root, fail);
    create(game, ctx, &store, &FsSaveFiles, keep, now)
}

/// Lê os metadados de uma versão.
pub fn load_meta(dest_root: &Path, game_id: &str, stem: &str) -> Result<SnapshotMeta, CoreError> {
    FsBackupStore::new(dest_root).load_meta(game_id, stem)
}

/// Fixa (ou solta) uma versão: fixadas nunca são apagadas pela retenção.
pub fn set_pinned(
    dest_root: &Path,
    game_id: &str,
    stem: &str,
    pinned: bool,
) -> Result<(), CoreError> {
    create::set_pinned(&FsBackupStore::new(dest_root), game_id, stem, pinned)
}

/// Marca uma versão como de segurança (no índice e no `.json`).
pub fn set_safety(dest_root: &Path, game_id: &str, stem: &str) -> Result<(), CoreError> {
    create::set_safety(&FsBackupStore::new(dest_root), game_id, stem)
}
