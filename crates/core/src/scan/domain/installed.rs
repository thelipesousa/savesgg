//! Jogos instalados pelas lojas e como achá-los a partir do manifesto.

use std::collections::HashMap;
use std::path::PathBuf;

use super::game::game_id;
use super::manifest::{GameEntry, Store};

/// Um jogo instalado por alguma loja.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledGame {
    pub name: String,
    pub store: Store,
    pub install_dir: PathBuf,
    pub store_game_id: Option<String>,
    pub store_user_id: Option<String>,
    /// Raiz da loja (pasta do Steam, onde fica `userdata`), se houver.
    pub store_root: Option<PathBuf>,
}

fn name_key(s: &str) -> String {
    game_id(s).replace('-', "")
}

pub struct InstalledIndex<'a> {
    by_steam: HashMap<String, &'a InstalledGame>,
    by_gog: HashMap<String, &'a InstalledGame>,
    by_name: HashMap<String, &'a InstalledGame>,
    by_dir: HashMap<String, &'a InstalledGame>,
}

impl<'a> InstalledIndex<'a> {
    pub fn new(installed: &'a [InstalledGame]) -> Self {
        let mut idx = InstalledIndex {
            by_steam: HashMap::new(),
            by_gog: HashMap::new(),
            by_name: HashMap::new(),
            by_dir: HashMap::new(),
        };
        for g in installed {
            if let Some(id) = &g.store_game_id {
                match g.store {
                    Store::Steam => drop(idx.by_steam.insert(id.clone(), g)),
                    Store::Gog => drop(idx.by_gog.insert(id.clone(), g)),
                    _ => {}
                }
            }
            idx.by_name.insert(name_key(&g.name), g);
            if let Some(dir) = g.install_dir.file_name() {
                idx.by_dir.insert(dir.to_string_lossy().to_lowercase(), g);
            }
        }
        idx
    }

    pub fn find(&self, name: &str, e: &GameEntry) -> Option<&'a InstalledGame> {
        e.steam_id
            .and_then(|id| self.by_steam.get(&id.to_string()))
            .or_else(|| e.gog_id.and_then(|id| self.by_gog.get(&id.to_string())))
            .or_else(|| self.by_name.get(&name_key(name)))
            .or_else(|| {
                e.install_dir
                    .iter()
                    .find_map(|d| self.by_dir.get(&d.to_lowercase()))
            })
            .copied()
    }
}
