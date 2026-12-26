//! Criar uma versão, com índice e retenção. Só lê os saves originais.

use std::path::Path;

use chrono::{DateTime, Utc};

use super::ports::{BackupStore, SaveFiles};
use crate::CoreError;
use crate::backup::domain::index::LibraryIndex;
use crate::backup::domain::retention;
use crate::backup::domain::snapshot::{
    FileEntry, SnapshotMeta, SnapshotRef, content_hash, template_for, zip_path_for,
};
use crate::paths::PathContext;
use crate::scan::DetectedGame;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupOutcome {
    Created(SnapshotRef),
    Unchanged,
}

pub fn create(
    game: &DetectedGame,
    ctx: &PathContext,
    store: &dyn BackupStore,
    saves: &dyn SaveFiles,
    keep: usize,
    now: DateTime<Utc>,
) -> Result<BackupOutcome, CoreError> {
    if !store.is_available() {
        return Err(CoreError::DestinationUnavailable(
            store.location().to_path_buf(),
        ));
    }

    // 1. Primeira passada: lê cada arquivo só para calcular o hash (arquivo travado =
    // erro antes de gravar qualquer coisa).
    let mut items: Vec<(FileEntry, &Path)> = Vec::new();
    for path in &game.files {
        let (size, blake3) = saves.fingerprint(path)?;
        let template = template_for(path, ctx, game);
        let entry = FileEntry {
            zip_path: zip_path_for(&template),
            template,
            size,
            blake3,
        };
        items.push((entry, path));
    }
    items.sort_by(|a, b| a.0.template.cmp(&b.0.template));
    let (files, sources): (Vec<FileEntry>, Vec<&Path>) = items.into_iter().unzip();
    let content_hash = content_hash(&files);

    let mut index = store.load_index()?;
    if index.is_latest_content(&game.id, &content_hash) {
        return Ok(BackupOutcome::Unchanged);
    }

    // 2. Nome único para a versão.
    let base = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let mut stem = base.clone();
    let mut n = 2;
    while store.has_zip(&game.id, &stem) || index.has(&game.id, &stem) {
        stem = format!("{base}_{n}");
        n += 1;
    }

    let meta = SnapshotMeta {
        game_id: game.id.clone(),
        game_name: game.name.clone(),
        created: now,
        source_pc: saves.pc_name(),
        total_bytes: files.iter().map(|f| f.size).sum(),
        files,
        content_hash,
        pinned: false,
        store: game.store,
        store_user_id: ctx.store_user_id.clone().filter(|s| s != "*"),
        store_game_id: game.store_game_id.clone(),
        safety: false,
    };

    // 3. A versão inteira vai para o disco antes de entrar no índice.
    store.write_version(&stem, &meta, &sources)?;
    let version = meta.to_ref(stem);
    index.add(&game.id, version.clone());
    store.save_index(&index)?;

    // 4. Retenção, só depois do índice gravado.
    apply_retention(store, &game.id, keep, &mut index)?;
    Ok(BackupOutcome::Created(version))
}

fn apply_retention(
    store: &dyn BackupStore,
    game_id: &str,
    keep: usize,
    index: &mut LibraryIndex,
) -> Result<(), CoreError> {
    let Some(refs) = index.games.get_mut(game_id) else {
        return Ok(());
    };
    let delete = retention::to_delete(refs, keep);
    if delete.is_empty() {
        return Ok(());
    }
    refs.retain(|r| !delete.contains(&r.stem));
    store.save_index(index)?;
    for stem in delete {
        store.delete_version(game_id, &stem);
    }
    Ok(())
}

/// Muda uma versão no índice e no `.json` dela.
fn mark(
    store: &dyn BackupStore,
    game_id: &str,
    stem: &str,
    in_index: impl FnOnce(&mut SnapshotRef),
    in_meta: impl FnOnce(&mut SnapshotMeta),
) -> Result<(), CoreError> {
    let mut index = store.load_index()?;
    let version = index
        .find_mut(game_id, stem)
        .ok_or_else(|| CoreError::Format(format!("versão {game_id}/{stem} não existe")))?;
    in_index(version);
    store.save_index(&index)?;
    let mut meta = store.load_meta(game_id, stem)?;
    in_meta(&mut meta);
    store.save_meta(game_id, stem, &meta)
}

/// Fixa (ou solta) uma versão: fixadas nunca são apagadas pela retenção.
pub fn set_pinned(
    store: &dyn BackupStore,
    game_id: &str,
    stem: &str,
    pinned: bool,
) -> Result<(), CoreError> {
    mark(
        store,
        game_id,
        stem,
        |r| r.pinned = pinned,
        |m| m.pinned = pinned,
    )
}

/// Marca uma versão como de segurança.
pub fn set_safety(store: &dyn BackupStore, game_id: &str, stem: &str) -> Result<(), CoreError> {
    mark(
        store,
        game_id,
        stem,
        |r| r.safety = true,
        |m| m.safety = true,
    )
}
