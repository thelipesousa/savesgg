//! De onde vem o manifesto: cópia baixada (atualizada semanalmente) ou a embutida no instalador.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use savesgg_core::manifest::{Manifest, parse};

pub const URL: &str =
    "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";
const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);

/// A cópia baixada precisa ser atualizada?
pub fn needs_refresh(modified: Option<SystemTime>, now: SystemTime) -> bool {
    match modified {
        None => true,
        Some(m) => now.duration_since(m).map(|d| d > WEEK).unwrap_or(false),
    }
}

fn download() -> Result<String, String> {
    ureq::get(URL)
        .config()
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        .limit(100 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| e.to_string())
}

/// Guarda o conteúdo baixado, só se for um manifesto válido.
fn store(body: &str, to: &Path) -> Result<Manifest, String> {
    let manifest = parse(body).map_err(|e| e.to_string())?;
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = to.with_extension("yaml.tmp");
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, to).map_err(|e| e.to_string())?;
    Ok(manifest)
}

/// Baixa o manifesto de novo se a cópia tiver mais de uma semana (ou não existir).
/// `None` quando não precisa ou não deu; a cópia antiga continua valendo.
pub fn refresh(cache: &Path) -> Option<Manifest> {
    refresh_with(cache, download)
}

fn refresh_with(
    cache: &Path,
    download: impl FnOnce() -> Result<String, String>,
) -> Option<Manifest> {
    let modified = cache.metadata().and_then(|m| m.modified()).ok();
    if !needs_refresh(modified, SystemTime::now()) {
        return None;
    }
    download()
        .and_then(|body| store(&body, cache))
        .inspect_err(|e| log::warn!("lista de jogos não atualizada: {e}"))
        .ok()
}

/// Carrega o manifesto do disco: a cópia baixada ou a embutida. Nunca espera a internet,
/// para os jogos aparecerem logo ao abrir (ver `refresh`).
pub fn load(cache: &Path, bundled: &[PathBuf]) -> Result<Manifest, String> {
    let candidates = std::iter::once(cache.to_path_buf()).chain(bundled.iter().cloned());
    for path in candidates {
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(m) = parse(&text)
        {
            return Ok(m);
        }
    }
    Err("manifesto de saves indisponível".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_copy_needs_download() {
        assert!(needs_refresh(None, SystemTime::now()));
    }

    #[test]
    fn copy_3_days_old_is_fine() {
        let now = SystemTime::now();
        assert!(!needs_refresh(
            Some(now - Duration::from_secs(3 * 86400)),
            now
        ));
    }

    #[test]
    fn copy_8_days_old_is_refreshed() {
        let now = SystemTime::now();
        assert!(needs_refresh(
            Some(now - Duration::from_secs(8 * 86400)),
            now
        ));
    }

    #[test]
    fn uses_the_bundled_one_without_cache() {
        let t = tempfile::tempdir().unwrap();
        let bundled = t.path().join("manifest.yaml");
        std::fs::write(
            &bundled,
            "Jogo:\n  files:\n    \"<base>/s.sav\":\n      tags: [save]\n",
        )
        .unwrap();
        let cache = t.path().join("cache.yaml");
        std::fs::write(&cache, "isso: [quebrado").unwrap();
        let m = load(&cache, &[bundled]).unwrap();
        assert!(m.games.contains_key("Jogo"));
    }

    const NEW: &str = "Novo:\n  files:\n    \"<base>/s.sav\":\n      tags: [save]\n";

    #[test]
    fn refresh_saves_and_returns_the_downloaded_list() {
        let t = tempfile::tempdir().unwrap();
        let cache = t.path().join("nova/manifest.yaml");
        let m = refresh_with(&cache, || Ok(NEW.into())).unwrap();
        assert!(m.games.contains_key("Novo"));
        assert_eq!(std::fs::read_to_string(&cache).unwrap(), NEW);
    }

    #[test]
    fn refresh_does_not_download_when_the_copy_is_recent() {
        let t = tempfile::tempdir().unwrap();
        let cache = t.path().join("manifest.yaml");
        std::fs::write(&cache, NEW).unwrap();
        assert!(refresh_with(&cache, || panic!("não deveria baixar")).is_none());
    }

    #[test]
    fn failed_or_invalid_download_keeps_the_old_copy() {
        let t = tempfile::tempdir().unwrap();
        let cache = t.path().join("manifest.yaml");
        std::fs::write(&cache, NEW).unwrap();
        let old = SystemTime::now() - Duration::from_secs(8 * 86400);
        let file = std::fs::File::options().write(true).open(&cache).unwrap();
        file.set_modified(old).unwrap();
        drop(file);
        assert!(refresh_with(&cache, || Err("sem internet".into())).is_none());
        assert!(refresh_with(&cache, || Ok("isso: [quebrado".into())).is_none());
        assert_eq!(std::fs::read_to_string(&cache).unwrap(), NEW);
    }
}
