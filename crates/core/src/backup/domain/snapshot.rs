//! Uma versão: os metadados (o `.json` ao lado do `.zip`) e como cada arquivo é nomeado.

use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::manifest::Store;
use crate::paths::{GameVars, PathContext, contract_with, steam_id64};
use crate::scan::DetectedGame;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Caminho original com marcadores (`<winAppData>/...`).
    pub template: String,
    /// Caminho dentro do zip.
    pub zip_path: String,
    pub size: u64,
    pub blake3: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotMeta {
    pub game_id: String,
    pub game_name: String,
    pub created: DateTime<Utc>,
    pub source_pc: String,
    pub files: Vec<FileEntry>,
    pub total_bytes: u64,
    pub content_hash: String,
    pub pinned: bool,
    pub store: Store,
    pub store_user_id: Option<String>,
    /// ID do jogo na loja (para achar a pasta de instalação no PC novo).
    #[serde(default)]
    pub store_game_id: Option<String>,
    /// Versão de segurança criada antes de uma restauração.
    #[serde(default, rename = "seguranca")]
    pub safety: bool,
}

/// Caminho legível dentro do zip: `<winAppData>/X/a.sav` → `winAppData/X/a.sav`.
pub fn zip_path_for(template: &str) -> String {
    template
        .chars()
        .filter(|c| !matches!(c, '<' | '>'))
        .map(|c| if c == ':' { '_' } else { c })
        .collect::<String>()
        .trim_start_matches('/')
        .to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotRef {
    /// Nome dos arquivos da versão, ex. `2026-11-20_21-40-05`.
    pub stem: String,
    pub created: DateTime<Utc>,
    pub pinned: bool,
    pub content_hash: String,
    #[serde(default)]
    pub total_bytes: u64,
    /// Cópia do que estava no PC antes de uma restauração (nunca é "a mais recente").
    #[serde(default, rename = "seguranca")]
    pub safety: bool,
}

impl SnapshotMeta {
    /// Como esta versão aparece no índice.
    pub fn to_ref(&self, stem: impl Into<String>) -> SnapshotRef {
        SnapshotRef {
            stem: stem.into(),
            created: self.created,
            pinned: self.pinned,
            content_hash: self.content_hash.clone(),
            total_bytes: self.total_bytes,
            safety: self.safety,
        }
    }
}

/// Template com marcadores (`<base>`, `<root>`, pastas do usuário). A pasta com o ID
/// da conta da loja vira `<storeUserId>` (ou `<storeUserId64>` quando é o SteamID64).
pub fn template_for(path: &Path, ctx: &PathContext, game: &DetectedGame) -> String {
    let vars = GameVars {
        base: game.base.clone(),
        root: game.root.clone(),
        ..Default::default()
    };
    let t = contract_with(path, ctx, &vars);
    let Some(id3) = ctx
        .store_user_id
        .as_deref()
        .filter(|s| !s.is_empty() && *s != "*")
    else {
        return t;
    };
    let id64 = steam_id64(id3);
    t.split('/')
        .map(|seg| {
            if seg == id3 {
                "<storeUserId>"
            } else if Some(seg) == id64.as_deref() {
                "<storeUserId64>"
            } else {
                seg
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Hash do conjunto de arquivos: diz se o save mudou desde a última versão.
pub fn content_hash(files: &[FileEntry]) -> String {
    let mut h = blake3::Hasher::new();
    for f in files {
        h.update(f.template.as_bytes());
        h.update(f.blake3.as_bytes());
    }
    h.finalize().to_hex().to_string()
}
