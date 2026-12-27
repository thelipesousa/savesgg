//! Destinos: listar, escolher pastas e achar a raiz de um destino.

use std::path::{Path, PathBuf};

use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;

use savesgg_core::config::Config;
use savesgg_core::destinations::{Destination, DestinationKind, list_destinations};

use super::{Res, blocking};
use crate::state::AppState;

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

/// Destino configurado/detectado com esta raiz (para usar o mesmo id e a mesma trava).
fn destination_with_root(dests: &[Destination], root: &Path) -> Option<Destination> {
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
        kind: DestinationKind::LocalFolder,
        root,
        available: true,
        free_bytes: None,
        has_backup: true,
        client_running: None,
    }))
}

/// Id de uma pasta aberta na tela Restaurar.
pub fn opened_folder_id(root: &Path) -> String {
    format!("aberta:{}", savesgg_core::paths::norm(root).to_lowercase())
}

pub(super) fn find_destinations(cfg: &Config, ids: &[String]) -> Vec<Destination> {
    list_destinations(cfg)
        .into_iter()
        .filter(|d| ids.contains(&d.id))
        .collect()
}

pub(super) fn destination_root(state: &AppState, destination_id: &str) -> Res<PathBuf> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opened_folder_that_is_a_destination_uses_its_id() {
        let dests = savesgg_core::destinations::build_destinations(
            &[],
            &[],
            &[PathBuf::from("D:/Backups")],
        );
        let matching = destination_with_root(&dests, Path::new("d:/BACKUPS/")).unwrap();
        assert_eq!(matching.id, dests[0].id);
        assert!(destination_with_root(&dests, Path::new("E:/Outra")).is_none());
    }
}
