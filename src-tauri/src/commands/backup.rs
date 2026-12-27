//! Backup manual: jogos escolhidos ou todos, para os destinos escolhidos.

use chrono::Utc;
use serde::Serialize;
use tauri::Manager;

use savesgg_core::automatic::all_backup_ids;
use savesgg_core::backup::{BackupOutcome, backup_game};
use savesgg_core::destinations::DestinationKind;

use super::destinations::find_destinations;
use super::{Res, blocking};
use crate::state::AppState;

#[derive(Debug, Serialize)]
pub struct BackupResultView {
    pub game_id: String,
    pub destination_id: String,
    /// "created" | "unchanged" | "error"
    pub status: &'static str,
    pub message: Option<String>,
}

/// Backup manual de vários jogos para vários destinos, com a trava de cada destino.
pub fn backup_blocking(
    state: &AppState,
    game_ids: &[String],
    destination_ids: &[String],
) -> Res<Vec<BackupResultView>> {
    let data = state
        .last_scan
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or("faça uma varredura primeiro")?;
    let cfg = state.config();
    let dests = find_destinations(&cfg, destination_ids);
    let mut out = Vec::new();
    for d in &dests {
        if matches!(d.kind, DestinationKind::SyncedFolder(_))
            && d.available
            && let Err(e) = std::fs::create_dir_all(&d.root)
        {
            out.push(BackupResultView {
                game_id: String::new(),
                destination_id: d.id.clone(),
                status: "error",
                message: Some(e.to_string()),
            });
            continue;
        }
        for id in game_ids {
            let Some(g) = data.find(id) else { continue };
            // Trava por jogo, não pelo destino inteiro: copiar 30 GB não pode parar
            // o motor automático por minutos.
            let lock = state.locks.lock(&d.id);
            let _g = lock.lock().unwrap_or_else(|e| e.into_inner());
            let g = savesgg_core::scan::refresh_files(g);
            let r = backup_game(&g, &data.ctx, &d.root, cfg.keep_for(id), Utc::now());
            let (status, message) = match r {
                Ok(BackupOutcome::Created(_)) => ("created", None),
                Ok(BackupOutcome::Unchanged) => ("unchanged", None),
                Err(e) => ("error", Some(e.to_string())),
            };
            out.push(BackupResultView {
                game_id: id.clone(),
                destination_id: d.id.clone(),
                status,
                message,
            });
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn backup_now(
    app: tauri::AppHandle,
    game_ids: Vec<String>,
    destination_ids: Vec<String>,
) -> Res<Vec<BackupResultView>> {
    let app2 = app.clone();
    let r =
        blocking(move || backup_blocking(&app2.state::<AppState>(), &game_ids, &destination_ids))
            .await;
    app.state::<AppState>().uploader.wake();
    r
}

/// Copia todos os jogos para um destino (aviso de pendrive/HD e menu da bandeja).
pub fn copy_all_blocking(state: &AppState, destination_id: &str) -> Vec<BackupResultView> {
    let Some(data) = state
        .last_scan
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    else {
        return Vec::new();
    };
    let ids = all_backup_ids(&data, &state.config());
    backup_blocking(state, &ids, &[destination_id.to_string()]).unwrap_or_default()
}

/// Copia todos os jogos para um destino (aviso de disco plugado).
#[tauri::command]
pub async fn copy_all_to(
    app: tauri::AppHandle,
    destination_id: String,
) -> Res<Vec<BackupResultView>> {
    let app2 = app.clone();
    let r = blocking(move || {
        Ok(copy_all_blocking(
            &app2.state::<AppState>(),
            &destination_id,
        ))
    })
    .await;
    app.state::<AppState>().uploader.wake();
    r
}
