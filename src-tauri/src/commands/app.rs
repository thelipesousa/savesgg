//! Versão, modo portable, página de downloads e logs.

use tauri::Manager;

use savesgg_core::app_folders::AppFolders;

use super::Res;

#[tauri::command]
pub fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Página de downloads (fixa: nada vem da tela).
pub const DOWNLOAD_PAGE: &str = "https://github.com/thelipesousa/savesgg/releases/latest";

/// Rodando do pendrive (pasta `dados` ao lado do exe).
#[tauri::command]
pub fn is_portable() -> bool {
    AppFolders::current().portable
}

/// Abre a página de downloads no navegador (atualização da versão portable).
#[tauri::command]
pub fn open_download_page() -> Res<()> {
    std::process::Command::new("explorer")
        .arg(DOWNLOAD_PAGE)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Abre o Explorer na pasta de logs do app.
#[tauri::command]
pub fn open_logs_folder(app: tauri::AppHandle) -> Res<()> {
    let dir = match crate::portable_logs_folder() {
        Some(d) => d,
        None => app
            .path()
            .app_log_dir()
            .map_err(|_| "pasta de logs indisponível".to_string())?,
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
