//! Restauração: devolve cada save ao lugar certo, no PC atual.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use super::create::{BackupOutcome, create, set_pinned, set_safety};
use super::ports::{BackupStore, SaveFiles};
use crate::CoreError;
use crate::backup::domain::index::latest_restorable;
use crate::backup::domain::restore_plan::{
    BatchResult, RestoreItem, RestorePlan, RestoreReport, check_template, check_zip_path,
    unsafe_path, vars_for,
};
use crate::backup::domain::snapshot::SnapshotRef;
use crate::paths::{GameVars, PathContext, expand};
use crate::scan::{DetectedGame, Source};
use crate::stores::InstalledGame;

/// Monta o plano: para onde vai cada arquivo e o que já existe lá.
pub fn plan(
    store: &dyn BackupStore,
    saves: &dyn SaveFiles,
    game_id: &str,
    stem: &str,
    ctx: &PathContext,
    vars: &GameVars,
) -> Result<RestorePlan, CoreError> {
    let meta = store.load_meta(game_id, stem)?;
    let mut c = ctx.clone();
    if c.store_user_id.is_none() {
        c.store_user_id = meta.store_user_id.clone();
    }
    let mut items = Vec::new();
    for f in &meta.files {
        check_zip_path(&f.zip_path)?;
        check_template(&f.template)?;
        let target = expand(&f.template, &c, vars)
            .filter(|s| !s.contains(['*', '?']))
            .map(PathBuf::from)
            .filter(|p| saves.drive_exists(p))
            // Caminho absoluto (fora das pastas conhecidas): só vale se a pasta já existe
            // aqui; senão é uma pasta fantasma que o jogo não lê, e o usuário escolhe.
            .filter(|p| f.template.starts_with('<') || p.parent().is_some_and(|d| saves.is_dir(d)));
        let exists = target.as_deref().is_some_and(|p| saves.is_file(p));
        items.push(RestoreItem {
            zip_path: f.zip_path.clone(),
            template: f.template.clone(),
            existing_modified: if exists {
                target.as_deref().and_then(|p| saves.modified(p))
            } else {
                None
            },
            exists,
            target,
        });
    }
    Ok(RestorePlan {
        game_id: game_id.to_string(),
        game_name: meta.game_name,
        stem: stem.to_string(),
        unresolved: items.iter().filter(|i| i.target.is_none()).count(),
        conflicts: items.iter().filter(|i| i.exists).count(),
        items,
    })
}

/// Valida as pastas escolhidas pelo usuário para itens sem destino (zip_path → pasta) e
/// devolve zip_path → arquivo final. Recusa pasta relativa/inexistente e dois arquivos
/// indo para o mesmo lugar; ignora override de item que já tem destino.
pub fn resolve_overrides(
    saves: &dyn SaveFiles,
    plan: &RestorePlan,
    folders: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, PathBuf>, CoreError> {
    let mut out = BTreeMap::new();
    for item in plan.items.iter().filter(|i| i.target.is_none()) {
        let Some(folder) = folders.get(&item.zip_path) else {
            continue;
        };
        let dir = PathBuf::from(folder);
        if !dir.is_absolute() || !saves.is_dir(&dir) {
            return Err(unsafe_path(folder));
        }
        let name = Path::new(&item.zip_path)
            .file_name()
            .ok_or_else(|| unsafe_path(&item.zip_path))?;
        out.insert(item.zip_path.clone(), dir.join(name));
    }
    let mut all_targets: Vec<String> = plan
        .items
        .iter()
        .filter_map(|i| i.target.as_ref())
        .chain(out.values())
        .map(|p| crate::paths::norm(p).to_lowercase())
        .collect();
    let n = all_targets.len();
    all_targets.sort();
    all_targets.dedup();
    if all_targets.len() != n {
        return Err(CoreError::Format(
            "dois arquivos iriam para o mesmo lugar; escolha pastas diferentes".into(),
        ));
    }
    Ok(out)
}

/// Executa o plano. `overrides` (zip_path → arquivo final) resolve itens sem destino.
/// Antes de sobrescrever, guarda os saves atuais como uma versão fixada.
pub fn apply(
    plan: &RestorePlan,
    store: &dyn BackupStore,
    saves: &dyn SaveFiles,
    ctx: &PathContext,
    overrides: &BTreeMap<String, PathBuf>,
    now: DateTime<Utc>,
) -> Result<RestoreReport, CoreError> {
    let meta = store.load_meta(&plan.game_id, &plan.stem)?;
    let mut version = store.open_version(&plan.game_id, &plan.stem)?;

    // 1. Lê e confere tudo antes de escrever qualquer coisa.
    let mut writes: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    for item in &plan.items {
        check_zip_path(&item.zip_path)?;
        let Some(target) = overrides.get(&item.zip_path).or(item.target.as_ref()) else {
            continue;
        };
        let expected = meta
            .files
            .iter()
            .find(|f| f.zip_path == item.zip_path)
            .ok_or_else(|| unsafe_path(&item.zip_path))?;
        let bytes = version.read(&item.zip_path)?;
        if blake3::hash(&bytes).to_hex().as_str() != expected.blake3 {
            return Err(CoreError::Format(format!(
                "conteúdo de {} não confere com o backup",
                item.zip_path
            )));
        }
        writes.push((target.clone(), bytes));
    }

    // 2. Todo destino existente precisa aceitar escrita (jogo aberto costuma deixar
    //    ler mas não escrever): melhor falhar antes do que restaurar pela metade.
    for (target, _) in &writes {
        if saves.is_file(target) {
            saves.check_writable(target)?;
        }
    }

    // 3. Backup de segurança do que vai ser sobrescrito.
    let existing: Vec<PathBuf> = writes
        .iter()
        .map(|(t, _)| t.clone())
        .filter(|t| saves.is_file(t))
        .collect();
    let mut safety_snapshot = None;
    if !existing.is_empty() {
        let game = DetectedGame {
            id: plan.game_id.clone(),
            name: meta.game_name.clone(),
            store: meta.store,
            save_roots: existing
                .iter()
                .filter_map(|p| p.parent().map(Path::to_path_buf))
                .collect(),
            total_bytes: 0,
            files: existing,
            cloud: Default::default(),
            source: Source::Manifesto,
            exe_hint: None,
            base: None,
            root: None,
            store_game_id: None,
            patterns: Vec::new(),
            steam_app_id: None,
            last_modified: None,
        };
        // `Unchanged`: o que está no PC já é igual à versão mais recente guardada, então
        // não há o que proteger e nenhuma versão normal é marcada como de segurança.
        if let BackupOutcome::Created(r) = create(&game, ctx, store, saves, usize::MAX, now)? {
            set_pinned(store, &plan.game_id, &r.stem, true)?;
            set_safety(store, &plan.game_id, &r.stem)?;
            safety_snapshot = Some(SnapshotRef {
                pinned: true,
                safety: true,
                ..r
            });
        }
    }

    // 4. Escreve. Se algo falhar no meio, diz qual versão guarda o estado anterior.
    for (i, (target, bytes)) in writes.iter().enumerate() {
        if let Err(e) = saves.write(target, bytes) {
            if i == 0 {
                return Err(e);
            }
            let safety = safety_snapshot
                .as_ref()
                .map_or("nenhuma".to_string(), |s| s.stem.clone());
            return Err(CoreError::Format(format!(
                "restauração parcial ({i} de {} arquivos); a versão de segurança é {safety}: {e}",
                writes.len()
            )));
        }
    }
    Ok(RestoreReport {
        restored: writes.len(),
        safety_snapshot,
    })
}

/// Restaura a versão mais recente (que não seja de segurança) de um jogo, só se todos os
/// arquivos tiverem destino resolvido. Erros viram `Error`, para o lote seguir.
pub fn restore_latest(
    store: &dyn BackupStore,
    saves: &dyn SaveFiles,
    game_id: &str,
    ctx: &PathContext,
    installed: &[InstalledGame],
    now: DateTime<Utc>,
) -> BatchResult {
    let error = |e: CoreError| BatchResult::Error {
        message: e.to_string(),
    };
    let idx = match store.load_index() {
        Ok(i) => i,
        Err(e) => return error(e),
    };
    let Some(refs) = idx.games.get(game_id).filter(|v| !v.is_empty()) else {
        return BatchResult::Error {
            message: "jogo não encontrado neste backup".into(),
        };
    };
    let Some(r) = latest_restorable(refs) else {
        return BatchResult::Error {
            message: "só há versões de segurança deste jogo".into(),
        };
    };
    let meta = match store.load_meta(game_id, &r.stem) {
        Ok(m) => m,
        Err(e) => return error(e),
    };
    let restore_plan = match plan(
        store,
        saves,
        game_id,
        &r.stem,
        ctx,
        &vars_for(&meta, installed),
    ) {
        Ok(p) => p,
        Err(e) => return error(e),
    };
    if restore_plan.unresolved > 0 {
        return BatchResult::NeedsFolder {
            missing: restore_plan.unresolved,
        };
    }
    match apply(&restore_plan, store, saves, ctx, &BTreeMap::new(), now) {
        Ok(rep) => BatchResult::Restored {
            files: rep.restored,
            safety: rep.safety_snapshot.map(|s| s.stem),
        },
        Err(e) => error(e),
    }
}
