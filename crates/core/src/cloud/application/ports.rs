//! Portas da sincronização.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::cloud::domain::error::CloudError;
use crate::cloud::domain::sync_state::{LocalVersion, SyncState};

/// Item de uma pasta na nuvem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteItem {
    pub name: String,
    pub is_folder: bool,
    pub size: u64,
}

/// Operações de um serviço de nuvem. Os caminhos são relativos à raiz remota do
/// app, com `/`, por exemplo `SavesGG/elden-ring/2026-11-20_21-40-05.zip`.
pub trait CloudStorage: Send + Sync {
    fn list(&self, folder: &str) -> Result<Vec<RemoteItem>, CloudError>;
    fn upload(&self, path: &str, source: &Path) -> Result<(), CloudError>;
    fn download(&self, path: &str, dest: &Path) -> Result<(), CloudError>;
    fn delete(&self, path: &str) -> Result<(), CloudError>;
}

/// Pasta local de preparação de uma conta. Os caminhos são os mesmos da nuvem.
pub trait StagingArea: Sync {
    fn load_state(&self) -> SyncState;
    fn save_state(&self, state: &SyncState) -> Result<(), CloudError>;
    /// Versões que estão aqui. Uma pasta que não dá para ler (permissão, antivírus) é
    /// erro: tratar como "vazia" faria a retenção apagar na nuvem o que só sumiu da vista.
    fn versions(&self) -> Result<Vec<LocalVersion>, CloudError>;
    /// Caminho no PC, para o serviço de nuvem ler o arquivo.
    fn local_path(&self, path: &str) -> PathBuf;
    fn exists(&self, path: &str) -> bool;
    fn is_file(&self, path: &str) -> bool;
    /// blake3 e tamanho do arquivo.
    fn hash(&self, path: &str) -> Result<(String, u64), CloudError>;
    fn remove(&self, path: &str) -> Result<(), CloudError>;
    /// Recebe um arquivo inteiro ou nada: nunca fica pela metade.
    fn receive(
        &self,
        path: &str,
        download: &dyn Fn(&Path) -> Result<(), CloudError>,
    ) -> Result<(), CloudError>;
    /// Põe no índice local as versões cujo `.json` está aqui mas o `.zip` só na nuvem.
    fn add_to_index(&self) -> Result<(), CloudError>;
    /// Data de uma versão, lida do `.json` dela.
    fn created_at(&self, game: &str, stem: &str) -> Option<DateTime<Utc>>;
}
