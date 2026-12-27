//! O backup automático no disco: destinos e fila de pendentes.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use super::application::BackupStore;
use crate::CoreError;
use crate::backup::{BackupOutcome, backup_game, cleanup_temp};
use crate::destinations::{Destination, DestinationKind};
use crate::paths::PathContext;
use crate::pending::{flush_pending, pending_count, pending_root};
use crate::scan::{DetectedGame, refresh_files};

pub struct DiskBackupStore {
    pub pending_base: PathBuf,
}

/// A pasta do SavesGG dentro do OneDrive/Drive pode ainda não existir.
fn create_synced_folder(d: &Destination) {
    if matches!(d.kind, DestinationKind::SyncedFolder(_)) {
        let _ = std::fs::create_dir_all(&d.root);
    }
}

impl BackupStore for DiskBackupStore {
    fn refresh(&self, game: &DetectedGame) -> DetectedGame {
        refresh_files(game)
    }

    fn prepare(&self, dest: &Destination) {
        cleanup_temp(&dest.root);
        create_synced_folder(dest);
    }

    fn is_present(&self, root: &Path) -> bool {
        root.is_dir()
    }

    fn backup(
        &self,
        game: &DetectedGame,
        ctx: &PathContext,
        root: &Path,
        keep: usize,
        now: DateTime<Utc>,
    ) -> Result<BackupOutcome, CoreError> {
        backup_game(game, ctx, root, keep, now)
    }

    fn enqueue(
        &self,
        game: &DetectedGame,
        ctx: &PathContext,
        destination_id: &str,
        keep: usize,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let queue = pending_root(&self.pending_base, destination_id);
        std::fs::create_dir_all(&queue)?;
        backup_game(game, ctx, &queue, keep, now).map(|_| ())
    }

    fn queued(&self, destination_id: &str) -> usize {
        pending_count(&pending_root(&self.pending_base, destination_id))
    }

    fn flush(&self, dest: &Destination) -> Result<usize, CoreError> {
        create_synced_folder(dest);
        flush_pending(&pending_root(&self.pending_base, &dest.id), &dest.root)
    }
}
