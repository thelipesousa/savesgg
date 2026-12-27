//! Versões guardadas e restauração.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::Utc;
use serde::Serialize;
use tauri::{Emitter, State};

use savesgg_core::backup::{LibraryIndex, load_meta};
use savesgg_core::cloud::FsStaging;
use savesgg_core::restore::{
    BatchResult, RestorePlan, RestoreReport, apply_restore as core_apply,
    plan_restore as core_plan, resolve_overrides, restore_latest, vars_for,
};
use savesgg_core::stores::detect_all;

use super::destinations::destination_root;
use super::{Res, blocking};
use crate::state::{AppState, current_ctx};

#[derive(Debug, Serialize)]
pub struct SnapshotView {
    pub stem: String,
    pub created: String,
    pub pinned: bool,
    pub total_bytes: u64,
    #[serde(rename = "seguranca")]
    pub safety: bool,
}

#[derive(Debug, Serialize)]
pub struct GameSnapshotsView {
    pub game_id: String,
    pub game_name: String,
    pub snapshots: Vec<SnapshotView>,
    /// Quantas versões guardar deste jogo, se diferente do padrão.
    pub keep: Option<usize>,
}

/// Confere se a versão existe no índice do destino (não confia na interface).
fn ensure_version_exists(root: &Path, game_id: &str, stem: &str) -> Res<()> {
    let idx = LibraryIndex::load(root).map_err(|e| e.to_string())?;
    idx.games
        .get(game_id)
        .is_some_and(|v| v.iter().any(|r| r.stem == stem))
        .then_some(())
        .ok_or_else(|| "versão não encontrada neste backup".to_string())
}

/// Fixa ou solta uma versão (fixadas nunca são apagadas).
#[tauri::command]
pub async fn set_pinned_cmd(
    state: State<'_, AppState>,
    destination_id: String,
    game_id: String,
    stem: String,
    pinned: bool,
) -> Res<()> {
    let root = destination_root(&state, &destination_id)?;
    let lock = state.locks.lock(&destination_id);
    blocking(move || {
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        ensure_version_exists(&root, &game_id, &stem)?;
        savesgg_core::backup::set_pinned(&root, &game_id, &stem, pinned).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn list_snapshots(
    state: State<'_, AppState>,
    destination_id: String,
) -> Res<Vec<GameSnapshotsView>> {
    let root = destination_root(&state, &destination_id)?;
    let per_game = state.config().per_game_keep;
    blocking(move || {
        let idx = LibraryIndex::load(&root).map_err(|e| e.to_string())?;
        let mut out: Vec<GameSnapshotsView> = idx
            .games
            .iter()
            .filter(|(_, refs)| !refs.is_empty())
            .map(|(id, refs)| {
                let latest = refs.iter().max_by_key(|r| r.created);
                let game_name = latest
                    .and_then(|r| load_meta(&root, id, &r.stem).ok())
                    .map(|m| m.game_name)
                    .unwrap_or_else(|| id.clone());
                let mut snapshots: Vec<SnapshotView> = refs
                    .iter()
                    .map(|r| SnapshotView {
                        stem: r.stem.clone(),
                        created: r.created.to_rfc3339(),
                        pinned: r.pinned,
                        total_bytes: r.total_bytes,
                        safety: r.safety,
                    })
                    .collect();
                snapshots.sort_by(|a, b| b.created.cmp(&a.created));
                GameSnapshotsView {
                    game_id: id.clone(),
                    game_name,
                    snapshots,
                    keep: per_game.get(id).copied(),
                }
            })
            .collect();
        out.sort_by_key(|g| g.game_name.to_lowercase());
        Ok(out)
    })
    .await
}

#[tauri::command]
pub async fn plan_restore(
    state: State<'_, AppState>,
    destination_id: String,
    game_id: String,
    stem: String,
) -> Res<RestorePlan> {
    let root = destination_root(&state, &destination_id)?;
    blocking(move || {
        let installed = detect_all();
        let ctx = current_ctx(&installed);
        let meta = load_meta(&root, &game_id, &stem).map_err(|e| e.to_string())?;
        core_plan(&root, &game_id, &stem, &ctx, &vars_for(&meta, &installed))
            .map_err(|e| e.to_string())
    })
    .await
}

/// Executa a restauração. O plano é refeito aqui (não confia no que veio da interface).
#[tauri::command]
pub async fn apply_restore(
    state: State<'_, AppState>,
    destination_id: String,
    game_id: String,
    stem: String,
    overrides: BTreeMap<String, String>,
) -> Res<RestoreReport> {
    let root = destination_root(&state, &destination_id)?;
    let lock = state.locks.lock(&destination_id);
    let account = crate::cloud::account_for(&state.config(), &destination_id);
    blocking(move || {
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = &account {
            let p = crate::cloud::storage_for(c).map_err(|e| e.to_string())?;
            savesgg_core::cloud::sync::ensure_zip(
                &FsStaging::new(&root),
                p.as_ref(),
                &game_id,
                &stem,
            )
            .map_err(|e| e.to_string())?;
        }
        let installed = detect_all();
        let ctx = current_ctx(&installed);
        let meta = load_meta(&root, &game_id, &stem).map_err(|e| e.to_string())?;
        let plan = core_plan(&root, &game_id, &stem, &ctx, &vars_for(&meta, &installed))
            .map_err(|e| e.to_string())?;
        let overrides = resolve_overrides(&plan, &overrides).map_err(|e| e.to_string())?;
        let r = core_apply(&plan, &root, &ctx, &overrides, Utc::now());
        match &r {
            Ok(rep) => log::info!(
                "restauração: {game_id} ({stem}) → {} arquivos",
                rep.restored
            ),
            Err(e) => log::error!("restauração: {game_id} ({stem}) falhou: {e}"),
        }
        r.map_err(|e| e.to_string())
    })
    .await
}

#[derive(Debug, Serialize)]
pub struct BatchItemView {
    pub game_id: String,
    pub game_name: String,
    #[serde(rename = "resultado")]
    pub result: BatchResult,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreProgress {
    #[serde(rename = "feitos")]
    pub done: usize,
    pub total: usize,
    #[serde(rename = "jogo")]
    pub game: String,
}

/// Restaura a versão mais recente de vários jogos. Um erro num jogo não para os outros.
#[tauri::command]
pub async fn restore_many(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    destination_id: String,
    game_ids: Vec<String>,
) -> Res<Vec<BatchItemView>> {
    let root = destination_root(&state, &destination_id)?;
    let lock = state.locks.lock(&destination_id);
    let account = crate::cloud::account_for(&state.config(), &destination_id);
    blocking(move || {
        let storage = match &account {
            Some(c) => Some(crate::cloud::storage_for(c).map_err(|e| e.to_string())?),
            None => None,
        };
        // Detecção e leitura do índice fora da trava; a trava é pega jogo a jogo, para o
        // motor automático e o "Fixar" não ficarem parados durante o lote inteiro.
        let idx = LibraryIndex::load(&root).map_err(|e| e.to_string())?;
        let installed = detect_all();
        let ctx = current_ctx(&installed);
        let total = game_ids.len();
        let mut out = Vec::with_capacity(total);
        for (done, id) in game_ids.into_iter().enumerate() {
            let game_name = idx
                .games
                .get(&id)
                .and_then(|refs| refs.iter().max_by_key(|r| r.created))
                .and_then(|r| load_meta(&root, &id, &r.stem).ok())
                .map(|m| m.game_name)
                .unwrap_or_else(|| id.clone());
            let _ = app.emit(
                "restauracao-progresso",
                RestoreProgress {
                    done,
                    total,
                    game: game_name.clone(),
                },
            );
            let result = if idx.games.contains_key(&id) {
                let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                // Conta de nuvem: baixa o zip da versão que vai ser restaurada.
                let version = idx
                    .games
                    .get(&id)
                    .and_then(|v| savesgg_core::backup::latest_restorable(v));
                let downloaded = match (&storage, version) {
                    (Some(p), Some(r)) => savesgg_core::cloud::sync::ensure_zip(
                        &FsStaging::new(&root),
                        p.as_ref(),
                        &id,
                        &r.stem,
                    )
                    .map_err(|e| e.to_string()),
                    _ => Ok(()),
                };
                match downloaded {
                    Ok(()) => restore_latest(&root, &id, &ctx, &installed, Utc::now()),
                    Err(message) => BatchResult::Error { message },
                }
            } else {
                BatchResult::Error {
                    message: "jogo não encontrado neste backup".into(),
                }
            };
            log::info!("restauração em lote: {id} → {result:?}");
            out.push(BatchItemView {
                game_id: id,
                game_name,
                result,
            });
        }
        Ok(out)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinning_a_missing_version_fails() {
        let t = tempfile::tempdir().unwrap();
        let idx = LibraryIndex::default();
        idx.save_atomic(t.path()).unwrap();
        assert!(ensure_version_exists(t.path(), "hades", "2026-11-20_10-00-00").is_err());
    }
}
