//! Conta conectada e onde fica a pasta de preparação dela.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Serviços de nuvem com login dentro do app (o OneDrive entra depois, issue #27).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudProvider {
    Gdrive,
}

impl CloudProvider {
    pub fn key(self) -> &'static str {
        match self {
            CloudProvider::Gdrive => "gdrive",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            CloudProvider::Gdrive => "Google Drive",
        }
    }
}

/// Conta conectada (sem tokens: eles ficam no Gerenciador de Credenciais).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudAccount {
    #[serde(rename = "provedor")]
    pub provider: CloudProvider,
    /// Id da conta no provedor (`sub` do Google).
    pub id: String,
    pub email: String,
    #[serde(rename = "nome")]
    pub name: String,
}

impl CloudAccount {
    /// `nuvem:gdrive:<id>`.
    pub fn destination_id(&self) -> String {
        format!("nuvem:{}:{}", self.provider.key(), self.id)
    }
}

/// Pasta local de preparação de uma conta: `<base>/nuvem/<blake3(id)[..16]>`.
pub fn staging_folder(base: &Path, destination_id: &str) -> PathBuf {
    base.join("nuvem")
        .join(&blake3::hash(destination_id.as_bytes()).to_hex()[..16])
}
