//! O resultado de uma varredura com os caminhos do usuário daquele momento.

use super::game::{DetectedGame, ScanResult};
use crate::paths::PathContext;

/// Resultado da última varredura.
pub struct ScanData {
    pub result: ScanResult,
    pub ctx: PathContext,
}

impl ScanData {
    /// Todos os jogos, inclusive os grandes demais.
    pub fn games(&self) -> impl Iterator<Item = &DetectedGame> {
        self.result.games.iter().chain(&self.result.over_limit)
    }

    pub fn find(&self, id: &str) -> Option<&DetectedGame> {
        self.games().find(|g| g.id == id)
    }
}
