//! Um jogo encontrado e o identificador dele.

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::manifest::{CloudFlags, Store};

/// Acima disso o jogo vai para "Grandes demais — confirmar".
pub const MAX_BYTES_PER_GAME: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[serde(rename = "manifesto")]
    Manifest,
    #[serde(rename = "emulador")]
    Emulator,
    /// Mostrado como "Possível save — confirmar".
    #[serde(rename = "heuristica")]
    Heuristic,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DetectedGame {
    pub id: String,
    pub name: String,
    pub store: Store,
    pub save_roots: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
    pub total_bytes: u64,
    pub cloud: CloudFlags,
    pub source: Source,
    pub exe_hint: Option<PathBuf>,
    /// Pasta de instalação (`<base>`), quando o jogo veio de uma loja.
    pub base: Option<PathBuf>,
    /// Raiz da loja (`<root>`).
    pub root: Option<PathBuf>,
    pub store_game_id: Option<String>,
    /// Padrões (já expandidos) que acharam os arquivos: refeitos antes de cada backup
    /// automático, porque jogos criam saves novos e apagam os antigos.
    pub patterns: Vec<String>,
    /// AppID da Steam (capa do jogo), do manifesto ou da loja.
    pub steam_app_id: Option<u32>,
    /// Data de modificação do arquivo de save mais novo (≈ último jogado).
    pub last_modified: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualGame {
    pub name: String,
    pub save_dir: PathBuf,
    pub exe: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    /// Pastas de emuladores portáteis (onde o executável foi achado).
    pub extra_roots: Vec<PathBuf>,
    pub manual: Vec<ManualGame>,
    /// Sugestões que a pessoa já confirmou: continuam valendo se a regra ficar mais rígida.
    pub confirmed: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    pub games: Vec<DetectedGame>,
    pub over_limit: Vec<DetectedGame>,
}

/// Valida o nome de um jogo adicionado à mão: 1 a 80 caracteres (sem espaços nas
/// pontas) e sem caracteres de controle. (`game_id` nunca fica vazio.)
pub fn validate_game_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    let n = name.chars().count();
    if n == 0 {
        return Err("Digite o nome do jogo".into());
    }
    if n > 80 {
        return Err("O nome pode ter até 80 caracteres".into());
    }
    if name.chars().any(char::is_control) {
        return Err("O nome não pode ter quebras de linha".into());
    }
    Ok(name.to_string())
}

/// Identificador estável: minúsculas, sem acentos, palavras separadas por hífen.
pub fn game_id(name: &str) -> String {
    let mut out = String::new();
    for c in name.nfd().filter(|c| c.is_ascii()) {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c == '\'' {
            continue;
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let slug = out.trim_matches('-').to_string();
    if slug.is_empty() {
        // Nomes sem letras latinas (cirílico, japonês, símbolos): id pelo hash do nome.
        format!("jogo-{}", short_hash(name))
    } else {
        slug
    }
}

fn short_hash(s: &str) -> String {
    blake3::hash(s.as_bytes()).to_hex()[..8].to_string()
}

/// Id de um jogo cujo id comum já é de outro.
pub fn repeated_id(id: &str, name: &str) -> String {
    format!("{id}-{}", short_hash(name))
}

/// Garante ids únicos: repetidos ganham o hash do nome original.
pub fn dedupe_ids(games: &mut [DetectedGame]) {
    let mut count: HashMap<String, usize> = HashMap::new();
    for g in games.iter() {
        *count.entry(g.id.clone()).or_default() += 1;
    }
    for g in games.iter_mut() {
        if count[&g.id] > 1 {
            g.id = repeated_id(&g.id, &g.name);
        }
    }
}
