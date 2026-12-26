//! Índice de jogos e versões de um destino.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::snapshot::SnapshotRef;
use crate::protection::BackupHistory;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryIndex {
    pub version: u32,
    pub games: BTreeMap<String, Vec<SnapshotRef>>,
}

impl Default for LibraryIndex {
    fn default() -> Self {
        LibraryIndex {
            version: 1,
            games: BTreeMap::new(),
        }
    }
}

impl LibraryIndex {
    pub fn versions(&self, game_id: &str) -> &[SnapshotRef] {
        self.games.get(game_id).map_or(&[], Vec::as_slice)
    }

    pub fn find_mut(&mut self, game_id: &str, stem: &str) -> Option<&mut SnapshotRef> {
        self.games
            .get_mut(game_id)?
            .iter_mut()
            .find(|r| r.stem == stem)
    }

    pub fn has(&self, game_id: &str, stem: &str) -> bool {
        self.versions(game_id).iter().any(|r| r.stem == stem)
    }

    /// Acrescenta uma versão, da mais antiga para a mais nova.
    pub fn add(&mut self, game_id: &str, version: SnapshotRef) {
        let refs = self.games.entry(game_id.to_string()).or_default();
        refs.push(version);
        refs.sort_by_key(|r| r.created);
    }

    /// A versão mais recente tem este conteúdo?
    pub fn is_latest_content(&self, game_id: &str, content_hash: &str) -> bool {
        self.versions(game_id)
            .iter()
            .max_by_key(|r| r.created)
            .is_some_and(|r| r.content_hash == content_hash)
    }
}

impl BackupHistory for LibraryIndex {
    fn last_backup(&self, game_id: &str) -> Option<DateTime<Utc>> {
        self.games.get(game_id)?.iter().map(|r| r.created).max()
    }
}

/// A versão mais recente que não é de segurança.
pub fn latest_restorable(refs: &[SnapshotRef]) -> Option<&SnapshotRef> {
    refs.iter().filter(|r| !r.safety).max_by_key(|r| r.created)
}
