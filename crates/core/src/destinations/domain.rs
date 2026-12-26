//! O que é um destino de backup e o que ele protege.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Subpasta criada dentro das pastas sincronizadas.
pub const CLOUD_FOLDER: &str = "SavesGG Backups";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "tipo", content = "provedor", rename_all = "snake_case")]
pub enum DestinationKind {
    #[serde(rename = "pasta_sincronizada")]
    SyncedFolder(SyncProvider),
    #[serde(rename = "disco_removivel")]
    RemovableDrive,
    #[serde(rename = "pasta_local")]
    LocalFolder,
    /// Conta de nuvem conectada pelo app; a `root` é a pasta local de preparação.
    #[serde(rename = "nuvem")]
    Cloud(crate::cloud::CloudProvider),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Destination {
    /// Estável entre execuções (discos usam o número de série do volume, não a letra).
    pub id: String,
    pub label: String,
    pub kind: DestinationKind,
    pub root: PathBuf,
    pub available: bool,
    pub free_bytes: Option<u64>,
    pub has_backup: bool,
    /// Só pastas sincronizadas: o app da nuvem está aberto (sem ele nada sobe).
    #[serde(rename = "cliente_ativo")]
    pub client_running: Option<bool>,
}

/// Um disco externo plugado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveInfo {
    pub root: PathBuf,
    pub label: String,
    pub serial: u32,
    pub free_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncProvider {
    OneDrive,
    GoogleDrive,
    Dropbox,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRoot {
    pub provider: SyncProvider,
    pub path: PathBuf,
}

/// Nome do processo do app oficial de cada nuvem.
fn client_process(p: SyncProvider) -> &'static str {
    match p {
        SyncProvider::OneDrive => "onedrive.exe",
        SyncProvider::GoogleDrive => "googledrivefs.exe",
        SyncProvider::Dropbox => "dropbox.exe",
    }
}

/// O app da nuvem está entre os processos abertos (sem diferenciar maiúsculas)?
pub fn is_client_running(provider: SyncProvider, processes: &[String]) -> bool {
    let target = client_process(provider);
    processes.iter().any(|p| p.eq_ignore_ascii_case(target))
}

/// Preenche `client_running` das pastas sincronizadas a partir dos processos abertos.
pub fn mark_running_clients(dests: &mut [Destination], processes: &[String]) {
    for d in dests {
        if let DestinationKind::SyncedFolder(p) = d.kind {
            d.client_running = Some(is_client_running(p, processes));
        }
    }
}

/// Conta como "cópia fora do PC" para a prioridade? Pasta local (mesmo que em outra
/// partição) não protege contra formatação ou disco queimado.
pub fn counts_as_off_pc(d: &Destination) -> bool {
    !matches!(d.kind, DestinationKind::LocalFolder)
}

/// Destinos do backup automático, separados entre os que estão disponíveis agora e
/// os que estão fora (desplugados ou que sumiram) — esses recebem backup na fila.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoTargets {
    pub available: Vec<Destination>,
    pub unavailable: Vec<String>,
}

pub fn auto_targets(cfg: &crate::config::Config, all: &[Destination]) -> AutoTargets {
    let mut t = AutoTargets {
        available: Vec::new(),
        unavailable: Vec::new(),
    };
    for id in &cfg.auto_destinations {
        match all.iter().find(|d| &d.id == id && d.available) {
            Some(d) => t.available.push(d.clone()),
            None => t.unavailable.push(id.clone()),
        }
    }
    t
}
