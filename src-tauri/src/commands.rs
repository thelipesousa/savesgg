//! Comandos chamados pela interface. Finos: a lógica fica em `savesgg-core`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::Serialize;
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use savesgg_core::backup::{BackupOutcome, LibraryIndex, backup_game, load_meta};
use savesgg_core::cloud::FsStaging;
use savesgg_core::destinations::{
    Destination, DestinationKind, counts_as_off_pc, list_destinations,
};
use savesgg_core::protection::{BackupHistory, assess, sort_for_display};
use savesgg_core::restore::{
    BatchResult, RestorePlan, RestoreReport, apply_restore as core_apply,
    plan_restore as core_plan, resolve_overrides, restore_latest, vars_for,
};
use savesgg_core::scan::{ScanOptions, find_emulator_roots, scan as core_scan};
use savesgg_core::stores::detect_all;
use savesgg_core::sync_folders::detect_sync_roots;

use crate::manifest_source;
use crate::state::{AppState, ScanData, current_ctx};
use crate::views::{GameView, game_view};

type Res<T> = Result<T, String>;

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

pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Res<T> + Send + 'static,
) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| "erro interno".to_string())?
}

/// Varre o PC (bloqueante): carrega o manifesto se preciso, guarda o resultado no
/// estado e devolve os jogos já ordenados por prioridade. Usada pelo comando e pelo motor.
pub fn run_scan_blocking(state: &AppState) -> Res<Vec<GameView>> {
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
            *state.manifest.lock().unwrap_or_else(|e| e.into_inner()) = Some(m.clone());
            m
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
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
    result: &savesgg_core::scan::ScanResult,
    ctx: &savesgg_core::paths::PathContext,
    cfg: &savesgg_core::config::Config,
    hist: &dyn BackupHistory,
    sync: &[savesgg_core::sync_folders::SyncRoot],
    now: DateTime<Utc>,
) -> (Vec<GameView>, std::collections::BTreeSet<String>) {
    let visible = |g: &&savesgg_core::scan::DetectedGame| !cfg.ignored_games.contains(&g.id);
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
        .filter(|v| !v.large && v.priority == savesgg_core::protection::Priority::High)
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

/// Nomes dos processos abertos agora (para saber se o app da nuvem está rodando).
pub(crate) fn process_names() -> Vec<String> {
    let Ok(mut sys) = sysinfo::System::new() else {
        return Vec::new();
    };
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes()
        .values()
        .map(|p| p.name().to_string_lossy().into_owned())
        .collect()
}

#[tauri::command]
pub async fn list_destinations_cmd(state: State<'_, AppState>) -> Res<Vec<Destination>> {
    let cfg = state.config();
    blocking(move || {
        let mut d = list_destinations(&cfg);
        savesgg_core::destinations::mark_running_clients(&mut d, &process_names());
        Ok(d)
    })
    .await
}

/// Abre o seletor de pasta e adiciona a pasta como destino.
#[tauri::command]
pub async fn add_custom_folder(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Res<Option<Destination>> {
    let Some(picked) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|_| "pasta inválida".to_string())?;
    state.update_config(|c| {
        if !c.custom_folders.contains(&path) {
            c.custom_folders.push(path.clone());
        }
    })?;
    let cfg = state.config();
    Ok(list_destinations(&cfg).into_iter().find(|d| d.root == path))
}

/// Destino configurado/detectado com esta raiz (para usar o mesmo id e a mesma trava).
fn destination_with_root(dests: &[Destination], root: &std::path::Path) -> Option<Destination> {
    let target = savesgg_core::paths::norm(root).to_lowercase();
    dests
        .iter()
        .find(|d| savesgg_core::paths::norm(&d.root).to_lowercase() == target)
        .cloned()
}

/// Abre o seletor e usa a pasta como origem de restauração só nesta sessão.
#[tauri::command]
pub async fn open_backup_folder(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Res<Option<Destination>> {
    let Some(picked) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let picked = picked
        .into_path()
        .map_err(|_| "pasta inválida".to_string())?;
    let root = blocking(move || Ok(savesgg_core::destinations::resolve_backup_folder(&picked)))
        .await?
        .ok_or_else(|| "Nenhum backup do SavesGG nesta pasta".to_string())?;
    // Já é um destino conhecido: devolve ele, para a restauração e o motor automático
    // usarem a mesma trava (senão os dois poderiam gravar o índice ao mesmo tempo).
    let cfg = state.config();
    let root_dir = root.clone();
    if let Some(d) =
        blocking(move || Ok(destination_with_root(&list_destinations(&cfg), &root_dir))).await?
    {
        return Ok(Some(d));
    }
    {
        let mut opened = state
            .opened_folders
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !opened.contains(&root) {
            opened.push(root.clone());
        }
    }
    Ok(Some(Destination {
        id: opened_folder_id(&root),
        label: "Pasta escolhida".into(),
        kind: savesgg_core::destinations::DestinationKind::LocalFolder,
        root,
        available: true,
        free_bytes: None,
        has_backup: true,
        client_running: None,
    }))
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

/// Seletor de pasta genérico (restauração de itens não resolvidos).
#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle) -> Res<Option<String>> {
    Ok(app
        .dialog()
        .file()
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned()))
}

#[derive(Debug, Serialize)]
pub struct BackupResultView {
    pub game_id: String,
    pub destination_id: String,
    /// "criado" | "sem_mudanca" | "erro"
    pub status: &'static str,
    pub message: Option<String>,
}

fn find_destinations(cfg: &savesgg_core::config::Config, ids: &[String]) -> Vec<Destination> {
    list_destinations(cfg)
        .into_iter()
        .filter(|d| ids.contains(&d.id))
        .collect()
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
                status: "erro",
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
                Ok(BackupOutcome::Created(_)) => ("criado", None),
                Ok(BackupOutcome::Unchanged) => ("sem_mudanca", None),
                Err(e) => ("erro", Some(e.to_string())),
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

/// Jogos que entram em "copiar tudo": sem os ignorados e sem possíveis saves ou
/// grandes demais que o usuário ainda não confirmou.
pub fn all_backup_ids(data: &ScanData, cfg: &savesgg_core::config::Config) -> Vec<String> {
    data.result
        .games
        .iter()
        .chain(&data.result.over_limit)
        .filter(|g| !cfg.ignored_games.contains(&g.id))
        .filter(|g| {
            let large = data.result.over_limit.iter().any(|o| o.id == g.id);
            let needs_confirmation = g.source == savesgg_core::scan::Source::Heuristic || large;
            !needs_confirmation || cfg.confirmed_games.contains(&g.id)
        })
        .map(|g| g.id.clone())
        .collect()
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
fn ensure_version_exists(root: &std::path::Path, game_id: &str, stem: &str) -> Res<()> {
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

/// Quantas versões guardar por jogo (padrão de todos).
#[tauri::command]
pub fn set_keep_versions(state: State<'_, AppState>, n: usize) -> Res<()> {
    let n = savesgg_core::config::validate_keep(n)?;
    state.update_config(|c| c.keep_versions = n)
}

/// Quantas versões guardar de um jogo; `None` volta ao padrão.
#[tauri::command]
pub fn set_game_keep(state: State<'_, AppState>, game_id: String, n: Option<usize>) -> Res<()> {
    let n = n.map(savesgg_core::config::validate_keep).transpose()?;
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

/// Id de uma pasta aberta na tela Restaurar.
pub fn opened_folder_id(root: &std::path::Path) -> String {
    format!("aberta:{}", savesgg_core::paths::norm(root).to_lowercase())
}

fn destination_root(state: &AppState, destination_id: &str) -> Res<PathBuf> {
    if destination_id.starts_with("aberta:") {
        return state
            .opened_folders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|p| opened_folder_id(p) == destination_id && p.is_dir())
            .cloned()
            .ok_or_else(|| "pasta indisponível".to_string());
    }
    let cfg = state.config();
    find_destinations(&cfg, &[destination_id.to_string()])
        .into_iter()
        .find(|d| d.available)
        .map(|d| d.root)
        .ok_or_else(|| "destino indisponível".to_string())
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

/// Acrescenta um jogo manual, recusando nome que gera o mesmo id de outro.
fn add_manual(
    c: &mut savesgg_core::config::Config,
    m: savesgg_core::config::ManualGame,
) -> Res<()> {
    let id = savesgg_core::scan::game_id(&m.name);
    if c.manual_games
        .iter()
        .any(|g| savesgg_core::scan::game_id(&g.name) == id)
    {
        return Err("Já existe um jogo com esse nome".into());
    }
    c.manual_games.push(m);
    Ok(())
}

/// O nome gera o id de um jogo manual ou de um jogo já detectado na varredura?
/// (Ids iguais seriam trocados por `dedupe_ids` e o jogo detectado perderia o histórico.)
fn is_name_taken(
    name: &str,
    manual_games: &[savesgg_core::config::ManualGame],
    scanned: &[&savesgg_core::scan::DetectedGame],
) -> bool {
    let id = savesgg_core::scan::game_id(name);
    manual_games
        .iter()
        .any(|g| savesgg_core::scan::game_id(&g.name) == id)
        || scanned
            .iter()
            .any(|g| g.id == id || savesgg_core::scan::game_id(&g.name) == id)
}

/// Tira um jogo manual da configuração (os backups continuam). Procura pelo nome que
/// a varredura mostrou (o id pode ter sido trocado por `dedupe_ids`); sem ele, pelo id.
fn remove_manual(
    c: &mut savesgg_core::config::Config,
    game_id: &str,
    scanned_name: Option<&str>,
) -> bool {
    let before = c.manual_games.len();
    c.manual_games.retain(|g| match scanned_name {
        Some(name) => g.name != name,
        None => savesgg_core::scan::game_id(&g.name) != game_id,
    });
    c.manual_games.len() != before
}

/// Adiciona um jogo à mão: valida o nome, pede a pasta do save e, opcionalmente, o .exe.
/// `None` se o usuário cancelar a escolha da pasta.
#[tauri::command]
pub async fn add_manual_game(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> Res<Option<Vec<GameView>>> {
    let name = savesgg_core::scan::validate_game_name(&name)?;
    let taken = {
        let scan = state
            .last_scan
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let games: Vec<&savesgg_core::scan::DetectedGame> = scan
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
            savesgg_core::config::ManualGame {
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
        .filter(|g| g.source == savesgg_core::scan::Source::Manual)
        .map(|g| g.name.clone());
    let mut was_found = false;
    state.update_config(|c| was_found = remove_manual(c, &game_id, name.as_deref()))?;
    if !was_found {
        return Err("jogo não encontrado".into());
    }
    let app2 = app.clone();
    blocking(move || run_scan_blocking(&app2.state::<AppState>())).await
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

#[tauri::command]
pub fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Página de downloads (fixa: nada vem da tela).
pub const DOWNLOAD_PAGE: &str = "https://github.com/thelipesousa/savesgg/releases/latest";

/// Rodando do pendrive (pasta `dados` ao lado do exe).
#[tauri::command]
pub fn is_portable() -> bool {
    savesgg_core::app_folders::AppFolders::current().portable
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

/// Aceita só valores de uma lista fechada (tema, exibição).
pub fn validate_choice(value: &str, allowed: &[&str]) -> Res<String> {
    allowed
        .iter()
        .find(|a| **a == value)
        .map(|a| a.to_string())
        .ok_or_else(|| format!("opção inválida: {value}"))
}

#[tauri::command]
pub fn set_theme(state: State<'_, AppState>, theme: String) -> Res<()> {
    let t = validate_choice(&theme, &savesgg_core::config::THEMES)?;
    state.update_config(|c| c.theme = t)
}

#[tauri::command]
pub fn set_game_view(state: State<'_, AppState>, view: String) -> Res<()> {
    let v = validate_choice(&view, &savesgg_core::config::GAME_VIEWS)?;
    state.update_config(|c| c.game_view = v)
}

#[tauri::command]
pub fn complete_wizard(state: State<'_, AppState>) -> Res<()> {
    state.update_config(|c| c.wizard_done = true)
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
        portable: savesgg_core::app_folders::AppFolders::current().portable,
    }
}

/// Destinos do backup automático. Só aceita ids de destinos que o app conhece
/// (ou que já estavam escolhidos, como um pendrive desplugado agora).
#[tauri::command]
pub async fn set_auto_destinations(app: tauri::AppHandle, ids: Vec<String>) -> Res<()> {
    blocking(move || {
        let state = app.state::<AppState>();
        let cfg = state.config();
        let known = list_destinations(&cfg);
        let ids: Vec<String> = ids
            .into_iter()
            .filter(|id| known.iter().any(|d| &d.id == id) || cfg.auto_destinations.contains(id))
            .collect();
        state.update_config(|c| c.auto_destinations = ids)
    })
    .await
}

#[tauri::command]
pub fn set_autostart(app: tauri::AppHandle, enabled: bool) -> Res<()> {
    if savesgg_core::app_folders::AppFolders::current().portable {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn manual(name: &str) -> savesgg_core::config::ManualGame {
        savesgg_core::config::ManualGame {
            name: name.into(),
            save_dir: "D:/Jogos/X".into(),
            exe: None,
        }
    }

    #[test]
    fn add_manual_refuses_a_repeated_name() {
        let mut c = savesgg_core::config::Config::default();
        add_manual(&mut c, manual("Meu Jogo")).unwrap();
        assert!(add_manual(&mut c, manual("meu jogo!")).is_err());
        assert_eq!(c.manual_games.len(), 1);
    }

    #[test]
    fn remove_manual_drops_it_from_the_config() {
        let mut c = savesgg_core::config::Config::default();
        add_manual(&mut c, manual("Meu Jogo")).unwrap();
        add_manual(&mut c, manual("Outro")).unwrap();
        assert!(remove_manual(&mut c, "meu-jogo", None));
        assert_eq!(c.manual_games.len(), 1);
        assert_eq!(c.manual_games[0].name, "Outro");
        assert!(!remove_manual(&mut c, "meu-jogo", None));
    }

    #[test]
    fn remove_manual_uses_the_scanned_name_when_the_id_changed() {
        // dedupe_ids pode trocar o id ("hades" vira "hades-1a2b"); o nome continua o mesmo.
        let mut c = savesgg_core::config::Config::default();
        add_manual(&mut c, manual("Hades")).unwrap();
        assert!(remove_manual(&mut c, "hades-1a2b", Some("Hades")));
        assert!(c.manual_games.is_empty());
    }

    #[test]
    fn name_of_a_detected_game_is_taken() {
        let c = savesgg_core::config::Config::default();
        let mut detected = game("hades");
        detected.name = "Hades".into();
        assert!(is_name_taken("hades", &c.manual_games, &[&detected]));
        assert!(!is_name_taken("Celeste", &c.manual_games, &[&detected]));
    }

    #[test]
    fn opened_folder_that_is_a_destination_uses_its_id() {
        let dests = savesgg_core::destinations::build_destinations(
            &[],
            &[],
            &[PathBuf::from("D:/Backups")],
        );
        let matching = destination_with_root(&dests, std::path::Path::new("d:/BACKUPS/")).unwrap();
        assert_eq!(matching.id, dests[0].id);
        assert!(destination_with_root(&dests, std::path::Path::new("E:/Outra")).is_none());
    }

    #[test]
    fn pinning_a_missing_version_fails() {
        let t = tempfile::tempdir().unwrap();
        let idx = LibraryIndex::default();
        idx.save_atomic(t.path()).unwrap();
        assert!(ensure_version_exists(t.path(), "hades", "2026-11-20_10-00-00").is_err());
    }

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

    #[test]
    fn validates_theme_and_game_view() {
        use savesgg_core::config::{GAME_VIEWS, THEMES};
        assert!(validate_choice("pastel", &THEMES).is_ok());
        assert!(validate_choice("azul", &THEMES).is_err());
        assert!(validate_choice("grade", &GAME_VIEWS).is_ok());
        assert!(validate_choice("", &GAME_VIEWS).is_err());
    }
}
