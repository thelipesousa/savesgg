//! Manifesto de locais de save do Ludusavi (dados da PCGamingWiki, licença MIT).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// De onde o jogo veio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Store {
    Steam,
    Epic,
    Gog,
    Xbox,
    #[serde(rename = "emulador")]
    Emulator,
    #[serde(rename = "sem_loja")]
    NoStore,
}

impl Store {
    /// Nome usado no campo `store` do manifesto.
    fn manifest_name(self) -> Option<&'static str> {
        match self {
            Store::Steam => Some("steam"),
            Store::Epic => Some("epic"),
            Store::Gog => Some("gog"),
            Store::Xbox => Some("microsoft"),
            Store::Emulator | Store::NoStore => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub games: BTreeMap<String, GameEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct GameEntry {
    pub files: BTreeMap<String, FileRule>,
    pub install_dir: Vec<String>,
    pub steam_id: Option<u32>,
    pub gog_id: Option<u64>,
    pub cloud: CloudFlags,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct FileRule {
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub when: Vec<When>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct When {
    pub os: Option<String>,
    pub store: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudFlags {
    #[serde(default)]
    pub steam: bool,
    #[serde(default)]
    pub epic: bool,
    #[serde(default)]
    pub gog: bool,
    #[serde(default)]
    pub origin: bool,
    #[serde(default)]
    pub uplay: bool,
}

impl GameEntry {
    /// Padrões de save (tag `save`) válidos no Windows para a loja informada.
    /// Com `None` (loja desconhecida: jogo sem loja ou versão não oficial), aceita
    /// as regras de qualquer loja.
    pub fn save_paths_for(&self, store: Option<Store>) -> Vec<&str> {
        let store_name = store.and_then(Store::manifest_name);
        self.files
            .iter()
            .filter(|(_, rule)| rule.tags.iter().any(|t| t == "save"))
            .filter(|(_, rule)| {
                rule.when.is_empty()
                    || rule.when.iter().any(|w| {
                        let os_ok = w.os.as_deref().is_none_or(|o| o == "windows");
                        let store_ok = match (w.store.as_deref(), store) {
                            (None, _) | (_, None) => true,
                            (Some(s), Some(_)) => Some(s) == store_name,
                        };
                        os_ok && store_ok
                    })
            })
            .map(|(path, _)| path.as_str())
            .collect()
    }
}
