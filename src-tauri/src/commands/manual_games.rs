//! Jogos adicionados à mão.

use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;

use savesgg_core::config::{ManualGame, add_manual, is_name_taken, remove_manual};
use savesgg_core::scan::{DetectedGame, Source, validate_game_name};

use super::scan::run_scan_blocking;
use super::{Res, blocking};
use crate::state::AppState;
use crate::views::GameView;

/// Adiciona um jogo à mão: valida o nome, pede a pasta do save e, opcionalmente, o .exe.
/// `None` se o usuário cancelar a escolha da pasta.
#[tauri::command]
pub async fn add_manual_game(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> Res<Option<Vec<GameView>>> {
    let name = validate_game_name(&name)?;
    let taken = {
        let scan = state
            .last_scan
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let games: Vec<&DetectedGame> = scan
            .as_ref()
            .map(|s| s.result.games.iter().chain(&s.result.over_limit).collect())
            .unwrap_or_default();
        is_name_taken(&name, &state.config().manual_games, &games)
    };
    if taken {
        return Err("Já existe um jogo com esse nome".into());
    }
    let Some(folder) = app
        .dialog()
        .file()
        .set_title("Pasta onde o jogo guarda os saves")
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let save_dir = folder
        .into_path()
        .map_err(|_| "pasta inválida".to_string())?;
    let exe = app
        .dialog()
        .file()
        .set_title("Executável do jogo (opcional)")
        .add_filter("Programa", &["exe"])
        .blocking_pick_file()
        .and_then(|f| f.into_path().ok());
    let mut error = None;
    state.update_config(|c| {
        // `add_manual` confere de novo os outros jogos manuais (corrida entre cliques).
        error = add_manual(
            c,
            ManualGame {
                name,
                save_dir,
                exe,
            },
        )
        .err();
    })?;
    if let Some(e) = error {
        return Err(e);
    }
    let app2 = app.clone();
    blocking(move || run_scan_blocking(&app2.state::<AppState>()))
        .await
        .map(Some)
}

/// Remove um jogo adicionado à mão (os backups dele continuam guardados) e refaz a
/// varredura, para ele sumir da tela e do backup automático.
#[tauri::command]
pub async fn remove_manual_game(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Res<Vec<GameView>> {
    let name = state
        .last_scan
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|s| s.find(&game_id))
        .filter(|g| g.source == Source::Manual)
        .map(|g| g.name.clone());
    let mut was_found = false;
    state.update_config(|c| was_found = remove_manual(c, &game_id, name.as_deref()))?;
    if !was_found {
        return Err("jogo não encontrado".into());
    }
    let app2 = app.clone();
    blocking(move || run_scan_blocking(&app2.state::<AppState>())).await
}
