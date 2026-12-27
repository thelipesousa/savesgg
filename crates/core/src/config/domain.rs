//! O que se configura e quais valores valem. Sem disco.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use crate::scan::ManualGame;

/// Temas da interface (o primeiro é o padrão).
pub const THEMES: [&str; 5] = ["gamer", "pastel", "win11", "cyberpunk", "console"];
/// Quantas versões guardar por jogo: mínimo e máximo aceitos.
pub const KEEP_MIN: usize = 1;
pub const KEEP_MAX: usize = 100;

/// Exibição da lista de jogos (o primeiro é o padrão).
pub const GAME_VIEWS: [&str; 2] = ["lista", "grade"];

/// Valida o número de versões vindo da interface.
pub fn validate_keep(n: usize) -> Result<usize, String> {
    if (KEEP_MIN..=KEEP_MAX).contains(&n) {
        Ok(n)
    } else {
        Err("Escolha entre 1 e 100 versões".into())
    }
}

/// Aceita só valores de uma lista fechada (tema, exibição).
pub fn validate_choice(value: &str, allowed: &[&str]) -> Result<String, String> {
    allowed
        .iter()
        .find(|a| **a == value)
        .map(|a| a.to_string())
        .ok_or_else(|| format!("opção inválida: {value}"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    /// IDs dos destinos do backup automático (plano 2).
    pub auto_destinations: Vec<String>,
    pub custom_folders: Vec<PathBuf>,
    pub keep_versions: usize,
    pub per_game_keep: BTreeMap<String, usize>,
    pub manual_games: Vec<ManualGame>,
    pub ignored_games: Vec<String>,
    /// Possíveis saves (heurística) que o usuário confirmou.
    pub confirmed_games: Vec<String>,
    pub theme: String,
    /// Iniciar com o Windows (minimizado na bandeja).
    pub autostart: bool,
    /// Backup automático pausado pelo usuário.
    pub auto_paused: bool,
    /// "lista" ou "grade" de capas.
    pub game_view: String,
    /// Assistente da primeira execução concluído (ou pulado).
    pub wizard_done: bool,
    /// Contas de nuvem conectadas (sem tokens).
    #[serde(rename = "contas_nuvem")]
    pub cloud_accounts: Vec<crate::cloud::CloudAccount>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: 1,
            auto_destinations: Vec::new(),
            custom_folders: Vec::new(),
            keep_versions: 10,
            per_game_keep: BTreeMap::new(),
            manual_games: Vec::new(),
            ignored_games: Vec::new(),
            confirmed_games: Vec::new(),
            theme: "gamer".into(),
            autostart: true,
            auto_paused: false,
            game_view: GAME_VIEWS[0].into(),
            wizard_done: false,
            cloud_accounts: Vec::new(),
        }
    }
}

impl Config {
    /// Tema salvo, ou o padrão se o valor não for conhecido (config editada à mão).
    pub fn theme_or_default(&self) -> &str {
        THEMES
            .iter()
            .find(|t| **t == self.theme)
            .copied()
            .unwrap_or(THEMES[0])
    }

    /// Exibição salva, ou o padrão se o valor não for conhecido.
    pub fn game_view_or_default(&self) -> &str {
        GAME_VIEWS
            .iter()
            .find(|t| **t == self.game_view)
            .copied()
            .unwrap_or(GAME_VIEWS[0])
    }

    /// Quantas versões manter para um jogo (sempre entre 1 e 100, mesmo com a
    /// configuração editada à mão: 0 apagaria a versão recém-criada).
    pub fn keep_for(&self, game_id: &str) -> usize {
        self.per_game_keep
            .get(game_id)
            .copied()
            .unwrap_or(self.keep_versions)
            .clamp(KEEP_MIN, KEEP_MAX)
    }
}
