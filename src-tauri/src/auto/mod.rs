//! Backup automático no app: estado mostrado na tela e na bandeja, e "copiar agora".

mod engine;
mod system;

use chrono::Utc;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use savesgg_core::automatic::{AutoOutcome, all_backup_ids, execute_due};
use savesgg_core::destinations::list_destinations;

use crate::state::AppState;

pub use engine::spawn;

/// Estado mostrado na interface e na bandeja.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AutoStatusView {
    pub paused: bool,
    pub running: Vec<String>,
    pub waiting: usize,
    pub pending: usize,
    pub last_backup: Option<String>,
    pub at_risk: usize,
    pub copying: bool,
    /// Primeira busca de jogos em andamento (ao abrir o app).
    pub scanning: bool,
    pub last_error: Option<String>,
    /// Envio de cada conta de nuvem.
    pub cloud: Vec<crate::cloud::CloudStatus>,
}

/// Atualiza o estado compartilhado e avisa a interface (e a bandeja) se mudou.
pub fn publish(app: &AppHandle, f: impl FnOnce(&mut AutoStatusView)) {
    let state = app.state::<AppState>();
    let snapshot = {
        let mut s = state.auto_status.lock().unwrap_or_else(|e| e.into_inner());
        let before = s.clone();
        f(&mut s);
        if *s == before {
            return;
        }
        s.clone()
    };
    let _ = app.emit("auto-status", &snapshot);
    crate::on_status_changed(app, &snapshot);
}

/// "Fazer backup agora" da bandeja: todos os jogos para os destinos automáticos.
pub fn backup_all_now(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(scan) = state
        .last_scan
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    else {
        crate::notify_user(
            app,
            "SavesGG",
            "Ainda escaneando o PC; tente de novo em instantes.",
        );
        return;
    };
    let cfg = state.config();
    if cfg.auto_destinations.is_empty() {
        crate::notify_user(
            app,
            "SavesGG",
            "Escolha os destinos do backup automático em Configurações.",
        );
        return;
    }
    publish(app, |s| s.copying = true);
    let ids = all_backup_ids(&scan, &cfg);
    let dests = list_destinations(&cfg);
    let out = execute_due(
        &ids,
        &scan,
        &cfg,
        &dests,
        &state.pending_base,
        &state.locks,
        Utc::now(),
    );
    let errors = out
        .iter()
        .filter(|o| matches!(o, AutoOutcome::Failed { .. }))
        .count();
    if errors > 0 {
        crate::notify_user(
            app,
            "Backup não concluído",
            &format!("{errors} jogo(s) não puderam ser copiados agora."),
        );
    }
    publish(app, |s| {
        s.copying = false;
        s.last_backup = Some(Utc::now().to_rfc3339());
    });
}
