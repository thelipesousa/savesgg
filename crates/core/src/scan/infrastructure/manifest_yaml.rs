//! Leitura do YAML do manifesto.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::CoreError;
use crate::scan::domain::manifest::{CloudFlags, FileRule, GameEntry, Manifest};

#[derive(Deserialize)]
struct RawId<T> {
    id: Option<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEntry {
    #[serde(default)]
    files: BTreeMap<String, FileRule>,
    #[serde(default)]
    install_dir: BTreeMap<String, serde_yaml::Value>,
    steam: Option<RawId<u32>>,
    gog: Option<RawId<u64>>,
    #[serde(default)]
    cloud: CloudFlags,
}

/// Lê o YAML do manifesto. Campos desconhecidos são ignorados.
pub fn parse(yaml: &str) -> Result<Manifest, CoreError> {
    let raw: BTreeMap<String, RawEntry> =
        serde_yaml::from_str(yaml).map_err(|e| CoreError::Format(e.to_string()))?;
    let games = raw
        .into_iter()
        .map(|(name, r)| {
            let entry = GameEntry {
                files: r.files,
                install_dir: r.install_dir.into_keys().collect(),
                steam_id: r.steam.and_then(|s| s.id),
                gog_id: r.gog.and_then(|g| g.id),
                cloud: r.cloud,
            };
            (name, entry)
        })
        .collect();
    Ok(Manifest { games })
}
