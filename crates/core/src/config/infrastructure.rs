//! O arquivo `config.json`.

use std::path::{Path, PathBuf};

use super::Config;
use crate::CoreError;
use crate::backup_write_atomic;

impl Config {
    /// Caminho padrão: `%APPDATA%\SavesGG\config.json` (ou `dados\config.json` no portable).
    pub fn default_path() -> PathBuf {
        crate::app_folders::AppFolders::current()
            .config
            .join("config.json")
    }

    /// Lê a configuração. Arquivo ausente = padrão; corrompido = padrão, guardando o
    /// original como `config.json.corrompido` para não perder nada.
    pub fn load_or_default(path: &Path) -> Config {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Config::default();
        };
        // Ignora o BOM que o Bloco de Notas e o PowerShell 5.1 colocam no início.
        match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
            Ok(c) => c,
            Err(_) => {
                let mut bad = path.as_os_str().to_os_string();
                bad.push(".corrompido");
                let _ = std::fs::rename(path, PathBuf::from(bad));
                Config::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(|e| CoreError::Format(e.to_string()))?;
        backup_write_atomic(path, &json)
    }
}
