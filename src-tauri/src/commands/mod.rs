//! Comandos chamados pela interface, um arquivo por assunto. Finos: a lógica fica em
//! `savesgg-core`.

pub mod app;
pub mod backup;
pub mod destinations;
pub mod manual_games;
pub mod restore;
pub mod scan;
pub mod settings;

pub type Res<T> = Result<T, String>;

pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Res<T> + Send + 'static,
) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| "erro interno".to_string())?
}
