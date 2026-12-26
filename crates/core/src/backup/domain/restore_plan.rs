//! Plano de restauração: para onde vai cada arquivo, e o que nunca é aceito.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::snapshot::{SnapshotMeta, SnapshotRef};
use crate::CoreError;
use crate::paths::GameVars;
use crate::stores::InstalledGame;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestoreItem {
    pub zip_path: String,
    pub template: String,
    /// `None` = não deu para resolver neste PC (o usuário escolhe a pasta).
    pub target: Option<PathBuf>,
    pub exists: bool,
    pub existing_modified: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestorePlan {
    pub game_id: String,
    pub game_name: String,
    pub stem: String,
    pub items: Vec<RestoreItem>,
    pub unresolved: usize,
    pub conflicts: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestoreReport {
    pub restored: usize,
    pub safety_snapshot: Option<SnapshotRef>,
}

pub fn unsafe_path(s: &str) -> CoreError {
    CoreError::UnsafePath(s.to_string())
}

/// Caminho dentro do zip: relativo, sem `..`, sem unidade.
pub fn check_zip_path(p: &str) -> Result<(), CoreError> {
    let bad = p.is_empty()
        || p.starts_with('/')
        || p.starts_with('\\')
        || p.contains(':')
        || p.split(['/', '\\']).any(|seg| seg == "..");
    if bad { Err(unsafe_path(p)) } else { Ok(()) }
}

/// Template sem `..` (não pode escapar da pasta do marcador).
pub fn check_template(t: &str) -> Result<(), CoreError> {
    if t.split(['/', '\\']).any(|seg| seg == "..") {
        Err(unsafe_path(t))
    } else {
        Ok(())
    }
}

/// `<base>`/`<root>` do jogo no PC atual: o mesmo jogo (loja + ID) instalado aqui.
/// Sem correspondência, os arquivos de `<base>`/`<root>` ficam como não resolvidos.
pub fn vars_for(meta: &SnapshotMeta, installed: &[InstalledGame]) -> GameVars {
    let Some(id) = meta.store_game_id.as_deref() else {
        return GameVars::default();
    };
    installed
        .iter()
        .find(|i| i.store == meta.store && i.store_game_id.as_deref() == Some(id))
        .map(|i| GameVars {
            base: Some(i.install_dir.clone()),
            root: i.store_root.clone(),
            game: Some(i.name.clone()),
            store_game_id: Some(id.to_string()),
        })
        .unwrap_or_default()
}

/// Resultado da restauração de um jogo dentro de um lote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum BatchResult {
    /// `safety`: versão criada com o que estava no PC antes (se havia algo).
    #[serde(rename = "restaurado")]
    Restored {
        #[serde(rename = "arquivos")]
        files: usize,
        #[serde(rename = "seguranca")]
        safety: Option<String>,
    },
    /// Algum arquivo não tem destino neste PC; o usuário escolhe a pasta pelo fluxo de um jogo.
    #[serde(rename = "precisa_de_pasta")]
    NeedsFolder {
        #[serde(rename = "faltando")]
        missing: usize,
    },
    #[serde(rename = "erro")]
    Error {
        #[serde(rename = "mensagem")]
        message: String,
    },
}
