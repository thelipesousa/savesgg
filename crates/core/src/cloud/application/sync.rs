//! Enviador: sincroniza a pasta local de preparação de uma conta com a nuvem.
//!
//! Uma passada: envia o que mudou (o `.zip` antes do `.json` de cada versão e o
//! índice por último), apaga o `.zip` local quando a versão inteira está na nuvem,
//! e apaga na nuvem as versões que a retenção apagou aqui. Só apaga o que está no
//! estado (o que o app enviou ou baixou), nunca outros arquivos.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard};

use chrono::{DateTime, Utc};

use super::ports::{CloudStorage, StagingArea};
use crate::cloud::domain::error::CloudError;
use crate::cloud::domain::names::{is_valid_game, is_valid_version, parse_remote_file};
use crate::cloud::domain::sync_state::{
    APP_FOLDER, INDEX_PATH, RemoteFile, SyncState, SyncSummary, remote_path,
};

fn acquire(lock: &Mutex<()>) -> MutexGuard<'_, ()> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

/// Muda o estado relendo do disco sob a trava (outro passo pode ter gravado nele
/// enquanto o envio rodava sem a trava, como `ensure_zip` numa restauração).
fn update_state(
    staging: &dyn StagingArea,
    lock: &Mutex<()>,
    f: impl FnOnce(&mut SyncState),
) -> Result<SyncState, CloudError> {
    let _g = acquire(lock);
    let mut state = staging.load_state();
    f(&mut state);
    staging.save_state(&state)?;
    Ok(state)
}

/// Envia `path` se o conteúdo for diferente do que está no estado.
/// O hash e a gravação do estado são feitos com a trava; o envio, sem ela.
fn upload_if_changed(
    staging: &dyn StagingArea,
    storage: &dyn CloudStorage,
    lock: &Mutex<()>,
    state: &mut SyncState,
    path: &str,
) -> Result<bool, CloudError> {
    let (hash, size) = {
        let _g = acquire(lock);
        if !staging.is_file(path) {
            return Ok(false); // a retenção apagou enquanto isso
        }
        staging.hash(path)?
    };
    if state.matches(path, &hash) {
        return Ok(false);
    }
    storage.upload(path, &staging.local_path(path))?;
    *state = update_state(staging, lock, |s| {
        s.files
            .insert(path.to_string(), RemoteFile { blake3: hash, size });
    })?;
    Ok(true)
}

/// Uma passada de sincronização. `lock` é a trava do destino: só os passos locais
/// (ler, calcular hash, gravar o estado, apagar o zip) a seguram; o envio e os
/// apagamentos na nuvem rodam sem ela, para o backup local não esperar a internet.
pub fn sync_with_lock(
    staging: &dyn StagingArea,
    storage: &dyn CloudStorage,
    lock: &Mutex<()>,
) -> Result<SyncSummary, CloudError> {
    let (mut state, versions) = {
        let _g = acquire(lock);
        (staging.load_state(), staging.versions()?)
    };
    let mut summary = SyncSummary::default();
    let mut upload = |path: &str, state: &mut SyncState| -> Result<(), CloudError> {
        summary.uploaded += usize::from(upload_if_changed(staging, storage, lock, state, path)?);
        Ok(())
    };

    for v in &versions {
        let zip = remote_path(&v.game, &v.stem, "zip");
        let json = remote_path(&v.game, &v.stem, "json");
        if v.has_zip {
            upload(&zip, &mut state)?;
        }
        upload(&json, &mut state)?;
        // Versão inteira na nuvem: o zip local pode sair (o índice e o .json ficam).
        if v.has_zip {
            let _g = acquire(lock);
            if staging.is_file(&zip) && state.files.contains_key(&json) {
                let (hash, _) = staging.hash(&zip)?;
                if state.matches(&zip, &hash) {
                    staging.remove(&zip)?;
                }
            }
        }
    }
    upload(INDEX_PATH, &mut state)?;

    let to_delete = {
        let _g = acquire(lock);
        let here = staging.versions()?;
        staging.load_state().to_delete(&here)
    };
    for path in to_delete {
        storage.delete(&path)?;
        update_state(staging, lock, |s| {
            s.files.remove(&path);
        })?;
        summary.deleted += 1;
    }

    summary.pending = {
        let _g = acquire(lock);
        pending(staging)
    };
    Ok(summary)
}

/// Baixa para a preparação os `.json` das versões que estão na nuvem e ainda não
/// estão aqui (de outro PC ou de antes de formatar), e registra no estado tudo o que
/// viu. Nomes fora do padrão são ignorados. Devolve quantos `.json` baixou.
pub fn pull(staging: &dyn StagingArea, storage: &dyn CloudStorage) -> Result<usize, CloudError> {
    let mut state = staging.load_state();
    let mut downloaded = 0;
    for folder in storage.list(APP_FOLDER)? {
        if !folder.is_folder || !is_valid_game(&folder.name) {
            continue;
        }
        let game = folder.name;
        let items = storage.list(&format!("{APP_FOLDER}/{game}"))?;
        // Versões com .json na nuvem: um .zip sem o .json é envio pela metade de
        // outro PC e não entra no estado (senão a retenção daqui o apagaria).
        let with_json: BTreeSet<String> = items
            .iter()
            .filter(|i| !i.is_folder)
            .filter_map(|i| parse_remote_file(&i.name))
            .filter(|(_, ext)| *ext == "json")
            .map(|(stem, _)| stem)
            .collect();
        for item in items {
            if item.is_folder {
                continue;
            }
            let Some((stem, ext)) = parse_remote_file(&item.name) else {
                continue;
            };
            if ext == "zip" && !with_json.contains(&stem) {
                continue;
            }
            let path = remote_path(&game, &stem, ext);
            if ext == "json" {
                if !staging.exists(&path) {
                    staging.receive(&path, &|to| storage.download(&path, to))?;
                    downloaded += 1;
                    let (blake3, size) = staging.hash(&path)?;
                    state.files.insert(path, RemoteFile { blake3, size });
                }
            } else {
                state.files.entry(path).or_insert(RemoteFile {
                    blake3: String::new(),
                    size: item.size,
                });
            }
        }
    }
    staging.save_state(&state)?;
    // Sempre: também recupera um índice local perdido (as versões só-na-nuvem não
    // têm zip ao lado, e o índice comum não as acharia sozinho).
    staging.add_to_index()?;
    Ok(downloaded)
}

/// Baixa o `.zip` de uma versão para a preparação, se ainda não estiver aqui
/// (antes de restaurar de um destino de nuvem).
pub fn ensure_zip(
    staging: &dyn StagingArea,
    storage: &dyn CloudStorage,
    game: &str,
    stem: &str,
) -> Result<(), CloudError> {
    if !is_valid_game(game) || !is_valid_version(stem) {
        return Err(CloudError::Local("nome de versão inválido".into()));
    }
    let path = remote_path(game, stem, "zip");
    if staging.is_file(&path) {
        return Ok(());
    }
    staging.receive(&path, &|to| storage.download(&path, to))?;
    // Registra o conteúdo real, para o enviador não mandar de volta.
    let (blake3, size) = staging.hash(&path)?;
    let mut state = staging.load_state();
    state.files.insert(path, RemoteFile { blake3, size });
    staging.save_state(&state)
}

/// Data da versão mais recente de cada jogo que já está inteira na nuvem (zip e json
/// no estado). Versão que ainda não subiu não protege o jogo.
pub fn latest_uploaded(staging: &dyn StagingArea) -> BTreeMap<String, DateTime<Utc>> {
    let state = staging.load_state();
    let mut out: BTreeMap<String, DateTime<Utc>> = BTreeMap::new();
    for v in staging.versions().unwrap_or_default() {
        if !state.has_version(&v.game, &v.stem) {
            continue;
        }
        let Some(created) = staging.created_at(&v.game, &v.stem) else {
            continue;
        };
        out.entry(v.game)
            .and_modify(|d| *d = (*d).max(created))
            .or_insert(created);
    }
    out
}

/// Arquivos locais que ainda não estão na nuvem do jeito que estão aqui.
pub fn pending(staging: &dyn StagingArea) -> usize {
    let state = staging.load_state();
    let differs = |path: &str| {
        staging
            .hash(path)
            .is_ok_and(|(hash, _)| !state.matches(path, &hash))
    };
    let mut n = 0;
    for v in staging.versions().unwrap_or_default() {
        if v.has_zip {
            n += usize::from(differs(&remote_path(&v.game, &v.stem, "zip")));
        }
        n += usize::from(differs(&remote_path(&v.game, &v.stem, "json")));
    }
    if staging.is_file(INDEX_PATH) {
        n += usize::from(differs(INDEX_PATH));
    }
    n
}
