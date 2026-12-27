//! Busca de jogos no PC: manifesto, lojas, emuladores, jogos manuais e sugestões.
//!
//! `domain` diz o que é um jogo e o que o protege, `application` faz a busca por uma porta
//! para o disco e `infrastructure` lê o disco, o registro e o YAML.

pub mod application;
pub mod domain;
pub mod infrastructure;
#[cfg(test)]
mod tests;

pub use domain::game::{
    DetectedGame, MAX_BYTES_PER_GAME, ManualGame, ScanOptions, ScanResult, Source, game_id,
    validate_game_name,
};
pub use domain::scan_data::ScanData;
use infrastructure::disk::DirCache;
pub use infrastructure::disk::find_emulator_roots;

use crate::manifest::Manifest;
use crate::paths::PathContext;
use crate::stores::InstalledGame;

pub fn scan(
    ctx: &PathContext,
    manifest: &Manifest,
    installed: &[InstalledGame],
    opts: &ScanOptions,
) -> ScanResult {
    scan_with_limit(ctx, manifest, installed, opts, MAX_BYTES_PER_GAME)
}

fn scan_with_limit(
    ctx: &PathContext,
    manifest: &Manifest,
    installed: &[InstalledGame],
    opts: &ScanOptions,
    limit: u64,
) -> ScanResult {
    let mut disk = DirCache::default();
    application::search::search(&mut disk, ctx, manifest, installed, opts, limit)
}

/// Refaz a lista de arquivos de um jogo a partir dos padrões que o acharam
/// (saves criados ou apagados depois da varredura). Sem padrões, devolve igual.
pub fn refresh_files(g: &DetectedGame) -> DetectedGame {
    application::search::refresh(&mut DirCache::default(), g)
}
