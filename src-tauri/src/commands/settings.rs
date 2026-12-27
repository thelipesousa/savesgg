//! Configurações e estado do backup automático.

use serde::Serialize;
use tauri::{Manager, State};

use savesgg_core::app_folders::AppFolders;
use savesgg_core::config::{GAME_VIEWS, THEMES, validate_choice, validate_keep};

use super::Res;
use crate::state::AppState;

#[derive(Debug, Serialize)]
pub struct SettingsView {
    pub auto_destinations: Vec<String>,
    pub autostart: bool,
    pub auto_paused: bool,
    pub keep_versions: usize,
    pub theme: String,
    pub game_view: String,
    pub wizard_done: bool,
    /// Rodando do pendrive: a tela esconde "Iniciar com o Windows".
    #[serde(rename = "portatil")]
    pub portable: bool,
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> SettingsView {
    let c = state.config();
    SettingsView {
        auto_destinations: c.auto_destinations.clone(),
        autostart: c.autostart,
        auto_paused: c.auto_paused,
        keep_versions: c.keep_versions,
        theme: c.theme_or_default().to_string(),
        game_view: c.game_view_or_default().to_string(),
        wizard_done: c.wizard_done,
        portable: AppFolders::current().portable,
    }
}

#[tauri::command]
pub fn set_theme(state: State<'_, AppState>, theme: String) -> Res<()> {
    let t = validate_choice(&theme, &THEMES)?;
    state.update_config(|c| c.theme = t)
}

#[tauri::command]
pub fn set_game_view(state: State<'_, AppState>, view: String) -> Res<()> {
    let v = validate_choice(&view, &GAME_VIEWS)?;
    state.update_config(|c| c.game_view = v)
}

#[tauri::command]
pub fn complete_wizard(state: State<'_, AppState>) -> Res<()> {
    state.update_config(|c| c.wizard_done = true)
}

/// Quantas versões guardar por jogo (padrão de todos).
#[tauri::command]
pub fn set_keep_versions(state: State<'_, AppState>, n: usize) -> Res<()> {
    let n = validate_keep(n)?;
    state.update_config(|c| c.keep_versions = n)
}

/// Quantas versões guardar de um jogo; `None` volta ao padrão.
#[tauri::command]
pub fn set_game_keep(state: State<'_, AppState>, game_id: String, n: Option<usize>) -> Res<()> {
    let n = n.map(validate_keep).transpose()?;
    if game_id.is_empty() || game_id.len() > 200 {
        return Err("jogo inválido".into());
    }
    state.update_config(|c| match n {
        Some(n) => {
            c.per_game_keep.insert(game_id.clone(), n);
        }
        None => {
            c.per_game_keep.remove(&game_id);
        }
    })
}

#[tauri::command]
pub fn set_autostart(app: tauri::AppHandle, enabled: bool) -> Res<()> {
    if AppFolders::current().portable {
        return Err("A versão portable não inicia com o Windows".into());
    }
    app.state::<AppState>()
        .update_config(|c| c.autostart = enabled)?;
    crate::sync_autostart(&app);
    Ok(())
}

#[tauri::command]
pub fn set_paused(app: tauri::AppHandle, paused: bool) -> Res<()> {
    app.state::<AppState>()
        .update_config(|c| c.auto_paused = paused)?;
    crate::auto::publish(&app, |s| s.paused = paused);
    Ok(())
}

#[tauri::command]
pub fn auto_status(state: State<'_, AppState>) -> crate::auto::AutoStatusView {
    state
        .auto_status
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}
