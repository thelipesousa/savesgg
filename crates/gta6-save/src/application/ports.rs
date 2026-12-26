//! Portas: o que os casos de uso precisam do mundo de fora.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::domain::{SaveError, SealKeys};

pub type Res<T> = Result<T, SaveError>;

/// Um arquivo lido do zip ou da pasta do usuário. `name` usa `/` e é relativo à origem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawFile {
    pub name: String,
    pub data: Vec<u8>,
}

/// De onde vêm os saves do PS5.
pub trait SaveSource {
    fn read(&self, path: &Path) -> Res<Vec<RawFile>>;
}

/// Onde ficam as chaves que o usuário trouxe.
pub trait KeyStore {
    fn load(&self) -> Option<SealKeys>;
    fn save(&self, keys: &SealKeys) -> Res<()>;
    fn clear(&self) -> Res<()>;
}

/// Programas abertos agora.
pub trait ProcessProbe {
    /// O primeiro destes programas que está aberto, se houver.
    fn running(&self, exes: &[&str]) -> Option<String>;
}

/// Arquivos de uma versão de um save no PC (`0`, `1`, `manifest`...).
pub type VersionFiles = BTreeMap<String, Vec<u8>>;

/// Um save que já está no PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    /// Nome sem o sufixo (`SARC0000`, `Player`).
    pub name: String,
    /// A versão completa de maior número, a que o jogo abre.
    pub version: u64,
    pub files: VersionFiles,
}

/// Pasta de saves de um programa do PC.
pub trait SlotStore {
    /// Todos os saves; erro se algum não segue o formato conhecido.
    fn containers(&self) -> Res<Vec<Container>>;
    /// Todos os arquivos, para a cópia de segurança. Caminhos relativos com `/`.
    fn all_files(&self) -> Res<Vec<RawFile>>;
    /// Grava uma versão nova acima das que existem e devolve o número dela.
    fn install(&self, name: &str, files: &VersionFiles) -> Res<u64>;
    /// Remove uma versão que acabou de ser gravada (volta atrás numa falha).
    fn remove_version(&self, name: &str, version: u64) -> Res<()>;
    /// Remove o save inteiro (só no Desfazer, depois da cópia de segurança).
    fn remove(&self, name: &str) -> Res<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Vodka,
    Victory,
}

/// Um save trocado por uma conversão.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordSlot {
    pub name: String,
    /// Já existia um save neste espaço antes.
    pub existed: bool,
    /// SHA-256 (hex) do save convertido, para saber se o usuário jogou depois.
    pub converted_hash: String,
}

/// O que é preciso para desfazer uma conversão.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub target: Target,
    pub folder: PathBuf,
    pub slots: Vec<RecordSlot>,
    pub undone: bool,
}

/// Cópias de segurança e registros das conversões.
pub trait SafetyStore {
    /// Guarda os arquivos num zip e confere que ele abre igual.
    fn backup(&self, id: &str, files: &[RawFile]) -> Res<()>;
    fn has_backup(&self, id: &str) -> bool;
    fn read_backup(&self, id: &str) -> Res<Vec<RawFile>>;
    fn write_record(&self, record: &Record) -> Res<()>;
    fn discard_record(&self, id: &str) -> Res<()>;
    /// Mais nova primeiro.
    fn records(&self) -> Vec<Record>;
}
