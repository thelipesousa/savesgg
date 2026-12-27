//! Motor do SavesGG: varredura, prioridade, backup e restauração de saves.

pub mod app_folders;
pub mod automatic;
pub mod backup;
pub mod cloud;
pub mod config;
pub mod destinations;
pub mod manifest;
pub mod paths;
pub mod scan;
pub mod watch;

pub(crate) use backup::write_atomic as backup_write_atomic;
pub use backup::{pending, restore};
pub use destinations::infrastructure::{legacy, sync_folders};
pub use scan::domain::{emulators, protection};
pub use scan::infrastructure::stores;

/// Erros do motor.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("erro de arquivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("formato inválido: {0}")]
    Format(String),
    #[error("arquivo em uso por outro programa (o jogo está aberto?): {0}")]
    FileLocked(std::path::PathBuf),
    #[error("o jogo está gravando este arquivo agora; tente de novo com o jogo fechado: {0}")]
    FileChanged(std::path::PathBuf),
    #[error("destino indisponível: {0}")]
    DestinationUnavailable(std::path::PathBuf),
    #[error("caminho inseguro no backup: {0}")]
    UnsafePath(String),
}

/// Versão do motor.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_nao_vazia() {
        assert!(!version().is_empty());
    }
}
