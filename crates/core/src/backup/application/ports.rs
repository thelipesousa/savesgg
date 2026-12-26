//! Portas: o destino dos backups e os saves deste PC.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::CoreError;
use crate::backup::domain::index::LibraryIndex;
use crate::backup::domain::snapshot::SnapshotMeta;

/// Uma versão guardada: jogo e nome dos arquivos.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct VersionId {
    pub game_id: String,
    pub stem: String,
}

/// Onde os backups ficam (pendrive, HD, pasta sincronizada, fila de pendentes).
pub trait BackupStore {
    fn location(&self) -> &Path;
    fn is_available(&self) -> bool;

    /// O índice, completado com as versões que estão no destino mas não nele.
    fn load_index(&self) -> Result<LibraryIndex, CoreError>;
    fn save_index(&self, index: &LibraryIndex) -> Result<(), CoreError>;
    /// Índice montado só pelo que está no destino.
    fn rebuild_index(&self) -> LibraryIndex;

    fn load_meta(&self, game_id: &str, stem: &str) -> Result<SnapshotMeta, CoreError>;
    fn save_meta(&self, game_id: &str, stem: &str, meta: &SnapshotMeta) -> Result<(), CoreError>;

    /// Já existe um zip com este nome?
    fn has_zip(&self, game_id: &str, stem: &str) -> bool;
    /// Grava a versão inteira ou nada. `sources` na ordem de `meta.files`; se um arquivo
    /// mudou desde que o hash foi calculado, é erro.
    fn write_version(
        &self,
        stem: &str,
        meta: &SnapshotMeta,
        sources: &[&Path],
    ) -> Result<(), CoreError>;
    fn delete_version(&self, game_id: &str, stem: &str);
    fn open_version(&self, game_id: &str, stem: &str) -> Result<Box<dyn VersionReader>, CoreError>;

    /// Versões completas (`.zip` com `.json`).
    fn complete_versions(&self) -> Vec<VersionId>;
    fn has_version(&self, version: &VersionId) -> bool;
    /// Caminhos do zip e do json de uma versão.
    fn version_files(&self, version: &VersionId) -> (PathBuf, PathBuf);
    /// Traz uma versão de outro destino: o zip e depois o json.
    fn import(&self, version: &VersionId, zip: &Path, json: &Path) -> Result<(), CoreError>;
    /// Apaga a pasta de backups inteira (só na fila, quando esvazia).
    fn clear(&self);
}

/// Uma versão aberta para leitura.
pub trait VersionReader {
    fn read(&mut self, zip_path: &str) -> Result<Vec<u8>, CoreError>;
}

/// Os arquivos de save deste PC.
pub trait SaveFiles {
    /// Tamanho e BLAKE3. Arquivo preso por outro programa é erro.
    fn fingerprint(&self, path: &Path) -> Result<(u64, String), CoreError>;
    fn is_file(&self, path: &Path) -> bool;
    fn is_dir(&self, path: &Path) -> bool;
    /// A unidade do caminho existe neste PC?
    fn drive_exists(&self, path: &Path) -> bool;
    fn modified(&self, path: &Path) -> Option<DateTime<Utc>>;
    fn check_writable(&self, path: &Path) -> Result<(), CoreError>;
    /// Cria a pasta se faltar e troca o arquivo de uma vez.
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), CoreError>;
    /// Nome deste PC, guardado em cada versão.
    fn pc_name(&self) -> String;
}
