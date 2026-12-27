//! Contas de nuvem no app: provedor de cada conta, enviador em segundo plano e status.

pub mod commands;
mod oauth;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use savesgg_core::backup::{LibraryIndex, SnapshotRef};
use savesgg_core::cloud::domain::sync_state::SyncSummary;
use savesgg_core::cloud::infrastructure::gdrive::GoogleDrive;
use savesgg_core::cloud::infrastructure::http::UreqHttp;
use savesgg_core::cloud::sync::{latest_uploaded, pending, sync_with_lock};
use savesgg_core::cloud::{
    CloudAccount, CloudError, CloudProvider, CloudStorage, FsStaging, staging_folder,
};
use savesgg_core::config::Config;

use crate::state::AppState;
use oauth::KeyringToken;

/// Intervalo entre passadas quando há algo esperando envio.
const INTERVAL: Duration = Duration::from_secs(10 * 60);
/// Espera depois de uma falha de rede ou da nuvem: 30 s, 2 min, 10 min.
const RETRY_WAITS: [Duration; 3] = [
    Duration::from_secs(30),
    Duration::from_secs(120),
    Duration::from_secs(600),
];

/// Estado de envio de uma conta, mostrado em Configurações e usado pela bandeja.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CloudStatus {
    pub destination_id: String,
    pub pending: usize,
    pub uploading: bool,
    pub error: Option<String>,
    pub needs_login: bool,
}

/// Atualiza o status de uma conta com o resultado de uma passada.
pub fn apply_result(st: &mut CloudStatus, r: &Result<SyncSummary, CloudError>) {
    st.uploading = false;
    match r {
        Ok(summary) => {
            st.pending = summary.pending;
            st.error = None;
            st.needs_login = false;
        }
        Err(CloudError::Login) => {
            st.needs_login = true;
            st.error = Some(CloudError::Login.to_string());
        }
        Err(e) => st.error = Some(e.to_string()),
    }
}

/// `%LOCALAPPDATA%\SavesGG` (ou `dados` no portable).
pub fn local_base() -> PathBuf {
    savesgg_core::app_folders::AppFolders::current()
        .local
        .clone()
}

pub fn staging_of(account: &CloudAccount) -> PathBuf {
    staging_folder(&local_base(), &account.destination_id())
}

/// Conta dona de um destino `nuvem:*`.
pub fn account_for(cfg: &Config, destination_id: &str) -> Option<CloudAccount> {
    cfg.cloud_accounts
        .iter()
        .find(|c| c.destination_id() == destination_id)
        .cloned()
}

/// Provedor de verdade de uma conta (falha se o login não está neste build).
pub fn storage_for(account: &CloudAccount) -> Result<Box<dyn CloudStorage>, CloudError> {
    let client = oauth::client(account.provider)
        .ok_or_else(|| CloudError::Local("Login na nuvem indisponível nesta versão".into()))?;
    match account.provider {
        CloudProvider::Gdrive => Ok(Box::new(GoogleDrive::new(
            UreqHttp::default(),
            KeyringToken::new(account.destination_id(), client),
            staging_of(account).join("ids.json"),
        ))),
    }
}

/// Índice só com a versão mais recente já enviada de cada jogo (para a proteção:
/// versão que ainda não subiu não conta como cópia fora do PC).
pub fn uploaded_index(staging: &std::path::Path) -> LibraryIndex {
    let mut idx = LibraryIndex::default();
    for (game, when) in latest_uploaded(&FsStaging::new(staging)) {
        idx.games.insert(
            game,
            vec![SnapshotRef {
                stem: String::new(),
                created: when,
                pinned: false,
                content_hash: String::new(),
                total_bytes: 0,
                safety: false,
            }],
        );
    }
    idx
}

/// Acorda o enviador (depois de um backup, do "Enviar agora" ou ao entrar numa conta).
#[derive(Default)]
pub struct Uploader {
    tx: Mutex<Option<mpsc::Sender<()>>>,
}

impl Uploader {
    pub fn wake(&self) {
        if let Some(tx) = self.tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(());
        }
    }
}

fn publish(app: &AppHandle, st: CloudStatus) {
    crate::auto::publish(app, |s| {
        match s
            .cloud
            .iter_mut()
            .find(|x| x.destination_id == st.destination_id)
        {
            Some(x) => *x = st,
            None => s.cloud.push(st),
        }
    });
}

/// Inicia o enviador em segundo plano.
pub fn start(app: AppHandle) {
    let (tx, rx) = mpsc::channel::<()>();
    *app.state::<AppState>()
        .uploader
        .tx
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(tx);
    let _ = std::thread::Builder::new()
        .name("savesgg-nuvem".into())
        .spawn(move || {
            let mut retries: HashMap<String, (usize, Instant)> = HashMap::new();
            // Primeira passada logo ao abrir.
            let mut run_now = true;
            loop {
                if !run_now {
                    let wait = retries
                        .values()
                        .map(|(_, until)| until.saturating_duration_since(Instant::now()))
                        .min()
                        .unwrap_or(INTERVAL)
                        .min(INTERVAL);
                    match rx.recv_timeout(wait) {
                        Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                    while rx.try_recv().is_ok() {}
                }
                run_now = false;
                let state = app.state::<AppState>();
                let cfg = state.config();
                let active: Vec<String> = cfg
                    .cloud_accounts
                    .iter()
                    .map(|c| c.destination_id())
                    .collect();
                crate::auto::publish(&app, |s| {
                    s.cloud.retain(|x| active.contains(&x.destination_id))
                });
                for account in &cfg.cloud_accounts {
                    let id = account.destination_id();
                    let staging = FsStaging::new(staging_of(account));
                    let n = pending(&staging);
                    let mut st = state
                        .auto_status
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .cloud
                        .iter()
                        .find(|x| x.destination_id == id)
                        .cloned()
                        .unwrap_or(CloudStatus {
                            destination_id: id.clone(),
                            ..Default::default()
                        });
                    st.pending = n;
                    if n == 0 && st.error.is_none() {
                        publish(&app, st);
                        continue;
                    }
                    st.uploading = true;
                    publish(&app, st.clone());
                    let lock = state.locks.lock(&id);
                    // A trava do destino só vale nos passos locais: o envio roda sem
                    // ela, para o backup local não ficar esperando a internet.
                    let r = storage_for(account)
                        .and_then(|p| sync_with_lock(&staging, p.as_ref(), &lock));
                    match &r {
                        Ok(summary) => {
                            log::info!(
                                "nuvem: {} enviados, {} apagados, {} pendentes",
                                summary.uploaded,
                                summary.deleted,
                                summary.pending
                            );
                            retries.remove(&id);
                        }
                        Err(CloudError::Login) => {
                            log::warn!("nuvem: a conta precisa entrar de novo");
                            retries.remove(&id);
                        }
                        Err(e) => {
                            log::warn!("nuvem: falha no envio: {e}");
                            let t = retries.get(&id).map_or(0, |(t, _)| *t);
                            let wait = RETRY_WAITS[t.min(RETRY_WAITS.len() - 1)];
                            retries.insert(id.clone(), (t + 1, Instant::now() + wait));
                        }
                    }
                    apply_result(&mut st, &r);
                    st.pending = pending(&staging);
                    publish(&app, st);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_marks_needs_login() {
        let mut st = CloudStatus {
            destination_id: "nuvem:gdrive:abc".into(),
            pending: 3,
            uploading: true,
            ..Default::default()
        };
        apply_result(&mut st, &Err(CloudError::Login));
        assert!(st.needs_login);
        assert!(!st.uploading);
        assert_eq!(st.error.as_deref(), Some("entre de novo na conta"));
        apply_result(
            &mut st,
            &Ok(SyncSummary {
                uploaded: 3,
                deleted: 0,
                pending: 0,
            }),
        );
        assert!(!st.needs_login);
        assert_eq!(st.error, None);
        assert_eq!(st.pending, 0);
    }

    #[test]
    fn uploaded_index_counts_only_versions_in_the_cloud() {
        use savesgg_core::protection::BackupHistory;
        let t = tempfile::tempdir().unwrap();
        let staging = t.path().join("prep");
        let game = staging.join("SavesGG/hades");
        std::fs::create_dir_all(&game).unwrap();
        let stem = "2026-11-20_21-40-05";
        let meta = serde_json::json!({
            "game_id": "hades", "game_name": "Hades", "created": "2026-11-20T21:40:05Z",
            "source_pc": "PC", "files": [], "total_bytes": 0, "content_hash": "h",
            "pinned": false, "store": "sem_loja", "store_user_id": null
        });
        std::fs::write(game.join(format!("{stem}.json")), meta.to_string()).unwrap();
        assert_eq!(uploaded_index(&staging).last_backup("hades"), None);
        let state = serde_json::json!({ "arquivos": {
            format!("SavesGG/hades/{stem}.zip"): { "blake3": "a", "tamanho": 1 },
            format!("SavesGG/hades/{stem}.json"): { "blake3": "b", "tamanho": 1 }
        }});
        std::fs::write(staging.join("estado.json"), state.to_string()).unwrap();
        assert!(uploaded_index(&staging).last_backup("hades").is_some());
    }
}
