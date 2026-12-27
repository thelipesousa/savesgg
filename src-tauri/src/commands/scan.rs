//! Varredura do PC e a lista de jogos da tela.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::Serialize;
use tauri::{Manager, State};

use savesgg_core::backup::LibraryIndex;
use savesgg_core::config::Config;
use savesgg_core::destinations::{
    Destination, DestinationKind, counts_as_off_pc, list_destinations,
};
use savesgg_core::paths::PathContext;
use savesgg_core::protection::{BackupHistory, Priority, assess, sort_for_display};
use savesgg_core::scan::{
    DetectedGame, ScanData, ScanOptions, ScanResult, find_emulator_roots, scan as core_scan,
};
use savesgg_core::stores::detect_all;
use savesgg_core::sync_folders::{SyncRoot, detect_sync_roots};

use super::{Res, blocking};
use crate::manifest_source;
use crate::state::{AppState, current_ctx};
use crate::views::{GameView, game_view};

/// Junta o histórico de todos os destinos disponíveis.
struct MultiHistory(Vec<LibraryIndex>);

impl BackupHistory for MultiHistory {
    fn last_backup(&self, game_id: &str) -> Option<DateTime<Utc>> {
        self.0.iter().filter_map(|i| i.last_backup(game_id)).max()
    }
}

fn history(dests: &[Destination]) -> MultiHistory {
    MultiHistory(
        dests
            .iter()
            .filter(|d| d.available && d.has_backup && counts_as_off_pc(d))
            .filter_map(|d| match d.kind {
                // Na nuvem só conta a versão que já subiu.
                DestinationKind::Cloud(_) => Some(crate::cloud::uploaded_index(&d.root)),
                _ => LibraryIndex::load(&d.root).ok(),
            })
            .collect(),
    )
}

fn drive_roots() -> Vec<PathBuf> {
    (b'C'..=b'Z')
        .map(|l| PathBuf::from(format!("{}:\\", l as char)))
        .filter(|p| p.is_dir())
        .collect()
}

/// Varre o PC (bloqueante): carrega o manifesto se preciso, guarda o resultado no
/// estado e devolve os jogos já ordenados por prioridade. Usada pelo comando e pelo motor.
pub fn run_scan_blocking(state: &AppState) -> Res<Vec<GameView>> {
    let _one_at_a_time = state.scan_lock.lock().unwrap_or_else(|e| e.into_inner());
    let cached = state
        .manifest
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let manifest = match cached {
        Some(m) => m,
        None => {
            let m = Arc::new(manifest_source::load(
                &state.manifest_cache,
                &state.manifest_bundled,
            )?);
            // A atualização em segundo plano pode ter guardado uma lista mais nova.
            state
                .manifest
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert(m)
                .clone()
        }
    };
    let cfg = state.config();
    let installed = detect_all();
    let ctx = current_ctx(&installed);
    let opts = ScanOptions {
        extra_roots: find_emulator_roots(&drive_roots()),
        manual: cfg.manual_games.clone(),
        confirmed: cfg.confirmed_games.clone(),
    };
    let started = std::time::Instant::now();
    let result = core_scan(&ctx, &manifest, &installed, &opts);
    log::info!(
        "varredura: {} jogos ({} acima do limite) em {} ms",
        result.games.len(),
        result.over_limit.len(),
        started.elapsed().as_millis()
    );
    // De novo: o usuário pode ter descartado ou confirmado um jogo durante a busca.
    let cfg = state.config();
    let dests = list_destinations(&cfg);
    let (views, risk_ids) = make_views(
        &result,
        &ctx,
        &cfg,
        &history(&dests),
        &detect_sync_roots(),
        Utc::now(),
    );
    let at_risk = risk_ids.len();
    *state.at_risk_ids.lock().unwrap_or_else(|e| e.into_inner()) = risk_ids;
    *state.last_scan.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Arc::new(ScanData { result, ctx }));
    state
        .scan_gen
        .fetch_add(1, std::sync::atomic::Ordering::Release);
    state
        .auto_status
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .at_risk = at_risk;
    Ok(views)
}

/// Monta a lista da tela a partir de uma varredura, com a configuração (jogos
/// descartados/confirmados) e o histórico de backups de agora. Devolve também os
/// jogos sem cópia fora do PC.
pub fn make_views(
    result: &ScanResult,
    ctx: &PathContext,
    cfg: &Config,
    hist: &dyn BackupHistory,
    sync: &[SyncRoot],
    now: DateTime<Utc>,
) -> (Vec<GameView>, BTreeSet<String>) {
    let visible = |g: &&DetectedGame| !cfg.ignored_games.contains(&g.id);
    let mut pairs: Vec<_> = result
        .games
        .iter()
        .filter(visible)
        .map(|g| (g.clone(), assess(g, sync, hist, now)))
        .collect();
    sort_for_display(&mut pairs);
    let mut views: Vec<GameView> = pairs
        .iter()
        .map(|(g, a)| {
            game_view(
                g,
                a,
                ctx,
                hist.last_backup(&g.id),
                false,
                cfg.confirmed_games.contains(&g.id),
            )
        })
        .collect();
    for g in result.over_limit.iter().filter(visible) {
        let a = assess(g, sync, hist, now);
        views.push(game_view(
            g,
            &a,
            ctx,
            hist.last_backup(&g.id),
            true,
            cfg.confirmed_games.contains(&g.id),
        ));
    }
    let risk = views
        .iter()
        .filter(|v| !v.large && v.priority == Priority::High)
        .map(|v| v.id.clone())
        .collect();
    (views, risk)
}

/// Lista da última varredura (a do motor ao abrir o app), sem escanear o disco de novo,
/// mas recalculada com a configuração e os backups de agora (descartes, backups feitos).
#[tauri::command]
pub async fn cached_scan(app: tauri::AppHandle) -> Res<Option<Vec<GameView>>> {
    blocking(move || {
        let state = app.state::<AppState>();
        let Some(data) = state
            .last_scan
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        else {
            return Ok(None);
        };
        let cfg = state.config();
        let dests = list_destinations(&cfg);
        let (views, _) = make_views(
            &data.result,
            &data.ctx,
            &cfg,
            &history(&dests),
            &detect_sync_roots(),
            Utc::now(),
        );
        Ok(Some(views))
    })
    .await
}

/// Varre o PC e devolve os jogos já ordenados por prioridade.
#[tauri::command]
pub async fn scan(app: tauri::AppHandle) -> Res<Vec<GameView>> {
    blocking(move || run_scan_blocking(&app.state::<AppState>())).await
}

#[derive(Debug, Serialize)]
pub struct IgnoredView {
    pub id: String,
    pub name: String,
}

/// Possíveis saves descartados, com o nome da última varredura (ou o id).
#[tauri::command]
pub fn ignored_games(state: State<'_, AppState>) -> Res<Vec<IgnoredView>> {
    let ids = state.config().ignored_games;
    let scan = state
        .last_scan
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    Ok(ids
        .into_iter()
        .map(|id| IgnoredView {
            name: scan
                .as_ref()
                .and_then(|s| s.find(&id))
                .map(|g| g.name.clone())
                .unwrap_or_else(|| id.clone()),
            id,
        })
        .collect())
}

/// Confirma (mantém) ou descarta um possível save da heurística.
#[tauri::command]
pub async fn confirm_heuristic(state: State<'_, AppState>, game_id: String, keep: bool) -> Res<()> {
    state.update_config(|c| {
        if keep {
            if !c.confirmed_games.contains(&game_id) {
                c.confirmed_games.push(game_id.clone());
            }
            c.ignored_games.retain(|g| g != &game_id);
        } else if !c.ignored_games.contains(&game_id) {
            c.ignored_games.push(game_id.clone());
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeHistory(Option<DateTime<Utc>>);
    impl BackupHistory for FakeHistory {
        fn last_backup(&self, id: &str) -> Option<DateTime<Utc>> {
            if id == "a" { self.0 } else { None }
        }
    }

    fn game(id: &str) -> savesgg_core::scan::DetectedGame {
        savesgg_core::scan::DetectedGame {
            id: id.into(),
            name: id.into(),
            store: savesgg_core::manifest::Store::NoStore,
            save_roots: vec![],
            files: vec![],
            total_bytes: 0,
            cloud: Default::default(),
            source: savesgg_core::scan::Source::Manifest,
            exe_hint: None,
            base: None,
            root: None,
            store_game_id: None,
            patterns: vec![],
            steam_app_id: None,
            last_modified: None,
        }
    }

    #[test]
    fn list_reflects_the_current_config_and_backups() {
        let result = savesgg_core::scan::ScanResult {
            games: vec![game("a"), game("b"), game("descartado")],
            over_limit: vec![],
        };
        let cfg = savesgg_core::config::Config {
            ignored_games: vec!["descartado".into()],
            ..Default::default()
        };
        let ctx = savesgg_core::paths::PathContext::from_system();
        let now = Utc::now();
        let (views, at_risk) = make_views(&result, &ctx, &cfg, &FakeHistory(Some(now)), &[], now);
        let ids: Vec<_> = views.iter().map(|v| v.id.as_str()).collect();
        assert!(!ids.contains(&"descartado"), "{ids:?}");
        let a = views.iter().find(|v| v.id == "a").unwrap();
        assert!(a.last_backup.is_some());
        assert_eq!(a.priority, savesgg_core::protection::Priority::Low);
        assert!(!at_risk.contains("a") && at_risk.contains("b"));
    }
}
