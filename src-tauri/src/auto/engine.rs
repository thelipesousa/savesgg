//! A thread do backup automático: vigia processos e pastas, decide quando copiar e
//! manda para os destinos automáticos (ou para a fila de pendentes).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use chrono::Utc;
use notify::Watcher;
use tauri::{AppHandle, Emitter, Manager};

use savesgg_core::automatic::{
    AutoOutcome, clear_protected, execute_due, flush_all, needs_dest_refresh, total_pending,
};
use savesgg_core::destinations::{Destination, list_destinations};
use savesgg_core::watch::{ProcessTracker, Scheduler, WatchEvent, games_for_path, watch_roots};

use super::publish;
use super::system::{background_priority, normal_priority, processes, try_watch};
use crate::state::AppState;

/// Busca os jogos e manda a lista para a tela.
fn scan_and_publish(app: &AppHandle) {
    match crate::commands::scan::run_scan_blocking(&app.state::<AppState>()) {
        Ok(views) => {
            let _ = app.emit("scan-finished", &views);
        }
        Err(e) => publish(app, |s| s.last_error = Some(e)),
    }
}

/// Atualiza a lista de jogos conhecidos em segundo plano e, se veio uma nova, busca de novo.
fn refresh_manifest(app: AppHandle) {
    let started = std::thread::Builder::new()
        .name("savesgg-lista".into())
        .spawn(move || {
            let state = app.state::<AppState>();
            background_priority();
            let fresh = crate::manifest_source::refresh(&state.manifest_cache);
            normal_priority();
            if let Some(m) = fresh {
                *state.manifest.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(m));
                scan_and_publish(&app);
            }
        });
    if let Err(e) = started {
        log::warn!("lista de jogos: {e}");
    }
}

/// Inicia o motor numa thread própria. A primeira busca roda em prioridade normal, porque
/// a pessoa está olhando a tela; o resto, em prioridade baixa.
pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("savesgg-automatico".into())
        .spawn(move || {
            let state = app.state::<AppState>();
            publish(&app, |s| s.scanning = true);
            scan_and_publish(&app);
            publish(&app, |s| s.scanning = false);
            background_priority();
            refresh_manifest(app.clone());
            let (tx, rx) = std::sync::mpsc::channel();
            let mut watcher = notify::recommended_watcher(move |r| {
                let _ = tx.send(r);
            })
            .ok();
            // Sem acesso aos processos, o vigia de pastas segue cobrindo os jogos.
            let mut sys = sysinfo::System::new().ok();
            let mut scheduler = Scheduler::new();
            let mut tracker = ProcessTracker::new(&[]);
            let mut watched: Vec<PathBuf> = Vec::new();
            let mut seen_gen = u64::MAX;
            let start = Instant::now();
            let mut last_flush = 0u64;
            // Lista de destinos em cache: refeita só quando precisa (ver needs_dest_refresh).
            let mut dests: Vec<Destination> = Vec::new();
            let mut last_mask: Option<u32> = None;
            let mut last_dest_refresh = 0u64;
            let mut last_dest_cfg: Option<(Vec<String>, Vec<PathBuf>)> = None;
            loop {
                let now_s = start.elapsed().as_secs();
                // A geração vem antes: se uma busca terminar entre as duas linhas, a próxima
                // volta ainda a vê como nova.
                let gen_now = state.scan_gen.load(Ordering::Acquire);
                let scan = state.last_scan.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if let Some(scan) = &scan
                    && gen_now != seen_gen
                {
                    seen_gen = gen_now;
                    let games: Vec<_> =
                        scan.games().cloned().collect();
                    // Lembra quem estava aberto: se fechou durante a varredura, ainda conta.
                    tracker = ProcessTracker::with_running(&games, tracker.running());
                    if let Some(w) = watcher.as_mut() {
                        for r in &watched {
                            let _ = w.unwatch(r);
                        }
                        watched = watch_roots(&games);
                        for (p, e) in try_watch(w, &watched) {
                            log::warn!("vigia: não deu para vigiar {}: {e}", p.display());
                        }
                    }
                }
                let cfg = state.config();
                let mask = savesgg_core::destinations::drive_mask();
                // As contas de nuvem também mudam a lista de destinos.
                let mut folders_and_accounts = cfg.custom_folders.clone();
                folders_and_accounts.extend(cfg.cloud_accounts.iter().map(|c| PathBuf::from(c.destination_id())));
                let dest_cfg = (cfg.auto_destinations.clone(), folders_and_accounts);
                let cfg_changed = last_dest_cfg.as_ref() != Some(&dest_cfg);
                if needs_dest_refresh(last_mask, mask, last_dest_refresh, now_s, cfg_changed) {
                    dests = list_destinations(&cfg);
                    last_mask = Some(mask);
                    last_dest_refresh = now_s;
                    last_dest_cfg = Some(dest_cfg);
                    // Discos externos: avisa quando um entra ou sai.
                    crate::drives::poll(&app, &dests);
                }
                let procs = sys.as_mut().map(processes).unwrap_or_default();
                for ev in tracker.update(&procs) {
                    scheduler.on_event(ev, now_s);
                }
                if let Some(scan) = &scan {
                    let games: Vec<_> =
                        scan.games().cloned().collect();
                    for ev in rx.try_iter().flatten() {
                        if ev.kind.is_access() {
                            continue;
                        }
                        for p in &ev.paths {
                            for id in games_for_path(p, &games) {
                                scheduler.on_event(WatchEvent::FolderChanged(id), now_s);
                            }
                        }
                    }
                }
                if !cfg.auto_paused
                    && let Some(scan) = &scan
                {
                    let due = scheduler.due(now_s);
                    if !due.is_empty() {
                        publish(&app, |s| s.copying = true);
                        let out = execute_due(&due, scan, &cfg, &dests, &state.pending_base, &state.locks, Utc::now());
                        for o in &out {
                            log::info!("backup automático: {o:?}");
                        }
                        state.uploader.wake();
                        let copied = out.iter().any(|o| matches!(o, AutoOutcome::Copied { .. }));
                        let mut err = None;
                        for o in &out {
                            match o {
                                AutoOutcome::Copied { game_id, .. } | AutoOutcome::Unchanged { game_id, .. } => {
                                    scheduler.succeeded(game_id);
                                }
                                AutoOutcome::Failed { game_id, message, retry } => {
                                    // Arquivo em uso logo depois de fechar: tenta de novo em
                                    // 30 s, 2 min e 10 min; só avisa quando desistir.
                                    if !(*retry && scheduler.retry(game_id, now_s)) {
                                        let name = scan.find(game_id).map_or(game_id.as_str(), |g| g.name.as_str());
                                        err = Some(format!("{name}: {message}"));
                                    }
                                }
                                AutoOutcome::Queued { .. } => {}
                            }
                        }
                        if let Some(e) = &err {
                            crate::notify_user(&app, "Backup automático não concluído", e);
                        }
                        let at_risk = {
                            let mut ids = state.at_risk_ids.lock().unwrap_or_else(|e| e.into_inner());
                            clear_protected(&mut ids, &out, &dests);
                            ids.len()
                        };
                        publish(&app, |s| {
                            s.copying = false;
                            s.at_risk = at_risk;
                            if copied {
                                s.last_backup = Some(Utc::now().to_rfc3339());
                            }
                            if err.is_some() {
                                s.last_error = err;
                            }
                        });
                    }
                    if now_s >= last_flush + 60 {
                        last_flush = now_s;
                        let n = flush_all(&cfg, &dests, &state.pending_base, &state.locks);
                        if n > 0 {
                            crate::notify_user(&app, "Backups enviados", &format!("{n} backup(s) que estavam esperando foram copiados para o destino."));
                        }
                    }
                }
                let running: Vec<String> = scheduler
                    .running()
                    .into_iter()
                    .map(|id| scan.as_ref().and_then(|s| s.find(&id)).map_or(id, |g| g.name.clone()))
                    .collect();
                let pending = total_pending(&cfg, &state.pending_base);
                publish(&app, |s| {
                    s.paused = cfg.auto_paused;
                    s.running = running;
                    s.waiting = scheduler.pending_count();
                    s.pending = pending;
                });
                std::thread::sleep(Duration::from_secs(5));
            }
        })
        .expect("não foi possível iniciar o motor automático");
}
