//! Comandos da interface para as contas de nuvem.

use serde::Serialize;
use tauri::{Manager, State};

use savesgg_core::cloud::{CloudAccount, CloudProvider, FsStaging, sync};
use savesgg_core::destinations::Destination;

use super::{account_for, local_base, oauth, staging_of, storage_for};
use crate::commands::blocking;
use crate::state::AppState;

type Res<T> = Result<T, String>;

#[derive(Debug, Serialize)]
pub struct CloudLoginAvailable {
    pub gdrive: bool,
}

/// Quais logins na nuvem este build tem (os ids do cadastro vêm no build).
#[tauri::command]
pub fn cloud_login_available() -> CloudLoginAvailable {
    CloudLoginAvailable {
        gdrive: oauth::client(CloudProvider::Gdrive).is_some(),
    }
}

/// Baixa a lista de versões da nuvem para a preparação de uma conta.
fn pull_account(state: &AppState, account: &CloudAccount) -> Res<usize> {
    let lock = state.locks.lock(&account.destination_id());
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    let staging = staging_of(account);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let p = storage_for(account).map_err(|e| e.to_string())?;
    sync::pull(&FsStaging::new(&staging), p.as_ref()).map_err(|e| e.to_string())
}

/// Entra numa conta de nuvem pelo navegador. A conta vira destino (também do backup
/// automático) e as versões que já estão lá aparecem para restaurar.
#[tauri::command]
pub async fn cloud_sign_in(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    provider: CloudProvider,
) -> Res<Destination> {
    let account = blocking(move || oauth::sign_in(provider, oauth::open_browser)).await?;
    let id = account.destination_id();
    state.update_config(|c| {
        c.cloud_accounts.retain(|x| x.destination_id() != id);
        c.cloud_accounts.push(account.clone());
        if !c.auto_destinations.contains(&id) {
            c.auto_destinations.push(id.clone());
        }
    })?;
    let app2 = app.clone();
    let account2 = account.clone();
    // A conta já está salva: se a primeira leitura da nuvem falhar (internet caiu),
    // o login vale mesmo assim e a tela Restaurar tenta de novo ao abrir.
    if let Err(e) = blocking(move || pull_account(&app2.state::<AppState>(), &account2)).await {
        log::warn!("nuvem: conta conectada, mas a leitura da nuvem falhou: {e}");
    }
    state.uploader.wake();
    savesgg_core::destinations::cloud_destinations(std::slice::from_ref(&account), &local_base())
        .into_iter()
        .next()
        .ok_or_else(|| "conta conectada, mas não apareceu como destino".to_string())
}

/// Para de esperar o login em andamento (a pessoa desistiu no navegador).
#[tauri::command]
pub fn cancel_cloud_login() {
    oauth::CANCEL_LOGIN.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Sai de uma conta: apaga o login guardado e a pasta local. Os backups na nuvem ficam.
#[tauri::command]
pub async fn cloud_sign_out(state: State<'_, AppState>, destination_id: String) -> Res<()> {
    let account = account_for(&state.config(), &destination_id)
        .ok_or_else(|| "conta não encontrada".to_string())?;
    oauth::sign_out(&destination_id);
    state.update_config(|c| {
        c.cloud_accounts
            .retain(|x| x.destination_id() != destination_id);
        c.auto_destinations.retain(|x| x != &destination_id);
    })?;
    let lock = state.locks.lock(&destination_id);
    let staging = staging_of(&account);
    blocking(move || {
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::fs::remove_dir_all(&staging);
        Ok(())
    })
    .await?;
    state.uploader.wake();
    log::info!("nuvem: conta desconectada");
    Ok(())
}

/// Pede uma passada de envio agora.
#[tauri::command]
pub fn upload_now(state: State<'_, AppState>) {
    state.uploader.wake();
}

/// Baixa da nuvem a lista de versões (antes de restaurar). Devolve quantas chegaram.
#[tauri::command]
pub async fn pull_from_cloud(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    destination_id: String,
) -> Res<usize> {
    let account = account_for(&state.config(), &destination_id)
        .ok_or_else(|| "conta não encontrada".to_string())?;
    blocking(move || pull_account(&app.state::<AppState>(), &account)).await
}
