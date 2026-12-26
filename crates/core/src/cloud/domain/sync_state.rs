//! O que já está na nuvem e o que a retenção pode apagar de lá.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::names::{is_valid_game, parse_remote_file};

pub const APP_FOLDER: &str = "SavesGG";
pub const INDEX_PATH: &str = "SavesGG/biblioteca.json";

/// O que está na nuvem, pelo último envio, download ou listagem.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncState {
    #[serde(rename = "arquivos")]
    pub files: BTreeMap<String, RemoteFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFile {
    /// blake3 do conteúdo; vazio quando só foi visto na listagem (zip ainda não baixado).
    pub blake3: String,
    #[serde(rename = "tamanho")]
    pub size: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncSummary {
    pub uploaded: usize,
    pub deleted: usize,
    pub pending: usize,
}

/// Uma versão que está neste PC. O `.zip` sai daqui depois de enviado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalVersion {
    pub game: String,
    pub stem: String,
    pub has_zip: bool,
}

/// `SavesGG/<jogo>/<versão>.<ext>`: o mesmo caminho na nuvem e na preparação.
pub fn remote_path(game: &str, stem: &str, ext: &str) -> String {
    format!("{APP_FOLDER}/{game}/{stem}.{ext}")
}

/// `SavesGG/<jogo>/<stem>.<ext>` → (jogo, stem), só para nomes válidos.
fn version_from_path(path: &str) -> Option<(String, String)> {
    let (game, file) = path
        .strip_prefix(APP_FOLDER)?
        .strip_prefix('/')?
        .split_once('/')?;
    if !is_valid_game(game) {
        return None;
    }
    let (stem, _) = parse_remote_file(file)?;
    Some((game.to_string(), stem))
}

impl SyncState {
    fn has(&self, game: &str, stem: &str, ext: &str) -> bool {
        self.files.contains_key(&remote_path(game, stem, ext))
    }

    /// O arquivo está na nuvem com este conteúdo?
    pub fn matches(&self, path: &str, hash: &str) -> bool {
        self.files.get(path).is_some_and(|f| f.blake3 == hash)
    }

    /// A versão inteira (zip e json) está na nuvem?
    pub fn has_version(&self, game: &str, stem: &str) -> bool {
        self.has(game, stem, "zip") && self.has(game, stem, "json")
    }

    /// Retenção: o que apagar na nuvem. Só versões que já estiveram inteiras aqui (o
    /// .json está no estado), que não existem mais aqui, e de jogos que ainda têm alguma
    /// versão aqui (um jogo inteiro sumido é perda local, não retenção: a nuvem é o backup).
    pub fn to_delete(&self, here: &[LocalVersion]) -> Vec<String> {
        let alive: BTreeSet<(&str, &str)> = here
            .iter()
            .map(|v| (v.game.as_str(), v.stem.as_str()))
            .collect();
        let games: BTreeSet<&str> = here.iter().map(|v| v.game.as_str()).collect();
        self.files
            .keys()
            .filter(|path| {
                version_from_path(path).is_some_and(|(game, stem)| {
                    games.contains(game.as_str())
                        && !alive.contains(&(game.as_str(), stem.as_str()))
                        && self.has(&game, &stem, "json")
                })
            })
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "2026-01-01_00-00-00";
    const NEW: &str = "2026-02-01_00-00-00";

    fn state(paths: &[String]) -> SyncState {
        SyncState {
            files: paths
                .iter()
                .map(|p| {
                    let file = RemoteFile {
                        blake3: "h".into(),
                        size: 1,
                    };
                    (p.clone(), file)
                })
                .collect(),
        }
    }

    fn here(game: &str, stem: &str) -> LocalVersion {
        LocalVersion {
            game: game.into(),
            stem: stem.into(),
            has_zip: false,
        }
    }

    #[test]
    fn retention_deletes_only_versions_that_left_this_pc() {
        let s = state(&[
            remote_path("hades", OLD, "zip"),
            remote_path("hades", OLD, "json"),
            remote_path("hades", NEW, "zip"),
            remote_path("hades", NEW, "json"),
            INDEX_PATH.into(),
        ]);
        assert_eq!(
            s.to_delete(&[here("hades", NEW)]),
            [
                remote_path("hades", OLD, "json"),
                remote_path("hades", OLD, "zip")
            ]
        );
    }

    #[test]
    fn retention_keeps_orphan_zips_and_games_missing_here() {
        let s = state(&[
            remote_path("hades", OLD, "zip"),
            remote_path("celeste", OLD, "zip"),
            remote_path("celeste", OLD, "json"),
        ]);
        assert!(s.to_delete(&[here("hades", NEW)]).is_empty());
        assert!(s.to_delete(&[]).is_empty());
    }
}
