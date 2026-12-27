mod auto;
mod cloud;
mod commands;
mod drives;
mod gta6;
#[cfg(test)]
mod json_compat;
mod manifest_source;
mod state;
mod tray;
mod views;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Log em %LOCALAPPDATA%\com.savesgg.app\logs (no portable, dados\logs),
        // 1 MB por arquivo, guarda 5. Nunca registra conteúdo de saves nem tokens.
        .plugin(
            tauri_plugin_log::Builder::new()
                .targets([
                    tauri_plugin_log::Target::new(match portable_logs_folder() {
                        Some(path) => tauri_plugin_log::TargetKind::Folder {
                            path,
                            file_name: Some("savesgg".into()),
                        },
                        None => tauri_plugin_log::TargetKind::LogDir {
                            file_name: Some("savesgg".into()),
                        },
                    }),
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
                ])
                .timezone_strategy(tauri_plugin_log::TimezoneStrategy::UseLocal)
                .max_file_size(1_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5))
                .level(if cfg!(debug_assertions) {
                    log::LevelFilter::Debug
                } else {
                    log::LevelFilter::Info
                })
                .build(),
        )
        // Uma instância só: abrir de novo traz a janela que já existe.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimizado"]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        // Atualização assinada (chave pública em tauri.conf.json) e reinício depois dela.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .on_window_event(|window, event| {
            // Fechar a janela só esconde: o app segue protegendo na bandeja.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(|app| {
            let mut bundled = Vec::new();
            if let Ok(dir) = app.path().resource_dir() {
                bundled.push(dir.join("resources").join("manifest.yaml"));
            }
            #[cfg(debug_assertions)]
            bundled.push(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("resources/manifest.yaml"),
            );
            log::info!(
                "SavesGG {} iniciando{}",
                env!("CARGO_PKG_VERSION"),
                if savesgg_core::app_folders::AppFolders::current().portable {
                    " (portable)"
                } else {
                    ""
                }
            );
            app.manage(state::AppState::new(bundled));
            app.manage(gta6::Gta6State::new(
                savesgg_core::app_folders::AppFolders::current()
                    .local
                    .join("gta6"),
            ));
            sync_autostart(app.handle());
            tray::build(app.handle())?;
            if !std::env::args().any(|a| a == "--minimizado") {
                tray::show_main(app.handle());
            }
            auto::spawn(app.handle().clone());
            cloud::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::scan::scan,
            commands::destinations::list_destinations_cmd,
            commands::destinations::add_custom_folder,
            commands::destinations::pick_folder,
            commands::backup::backup_now,
            commands::restore::list_snapshots,
            commands::restore::plan_restore,
            commands::restore::apply_restore,
            commands::scan::confirm_heuristic,
            commands::app::app_version,
            commands::app::is_portable,
            commands::app::open_download_page,
            commands::backup::copy_all_to,
            commands::settings::get_settings,
            commands::destinations::set_auto_destinations,
            commands::settings::set_autostart,
            commands::settings::set_paused,
            commands::settings::auto_status,
            commands::settings::set_theme,
            commands::settings::set_game_view,
            commands::settings::complete_wizard,
            commands::scan::cached_scan,
            commands::restore::restore_many,
            commands::destinations::open_backup_folder,
            commands::restore::set_pinned_cmd,
            commands::settings::set_keep_versions,
            commands::settings::set_game_keep,
            commands::manual_games::add_manual_game,
            commands::manual_games::remove_manual_game,
            commands::scan::ignored_games,
            commands::app::open_logs_folder,
            cloud::commands::cloud_login_available,
            cloud::commands::cloud_sign_in,
            cloud::commands::cloud_sign_out,
            cloud::commands::cancel_cloud_login,
            cloud::commands::upload_now,
            cloud::commands::pull_from_cloud,
            gta6::gta6_status,
            gta6::gta6_pick_source,
            gta6::gta6_inspect,
            gta6::gta6_pick_keys,
            gta6::gta6_forget_keys,
            gta6::gta6_pick_target_folder,
            gta6::gta6_convert,
            gta6::gta6_export_preview,
            gta6::gta6_export,
            gta6::gta6_undo_preview,
            gta6::gta6_undo,
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o SavesGG");
}

/// Chamado quando o estado do backup automático muda (a bandeja se atualiza aqui).
pub(crate) fn on_status_changed(app: &tauri::AppHandle, status: &auto::AutoStatusView) {
    tray::update(app, status);
}

/// Pasta de logs no modo portable (`dados\logs`); `None` no app instalado.
pub(crate) fn portable_logs_folder() -> Option<std::path::PathBuf> {
    let p = savesgg_core::app_folders::AppFolders::current();
    p.portable.then(|| p.local.join("logs"))
}

/// Liga/desliga o início com o Windows conforme a configuração. Só no app instalado:
/// em desenvolvimento registraria o executável de teste no Windows. No portable não
/// mexe em nada: a letra do pendrive muda de um PC para outro, e o registro com o mesmo
/// nome pode ser do SavesGG instalado neste PC (desligá-lo estragaria o instalado).
pub(crate) fn sync_autostart(app: &tauri::AppHandle) {
    if cfg!(debug_assertions) || savesgg_core::app_folders::AppFolders::current().portable {
        return;
    }
    use tauri_plugin_autostart::ManagerExt;
    let want = app.state::<state::AppState>().config().autostart;
    let m = app.autolaunch();
    let r = match (want, m.is_enabled().unwrap_or(false)) {
        (true, false) => m.enable(),
        (false, true) => m.disable(),
        _ => Ok(()),
    };
    if let Err(e) = r {
        log::warn!("início com o Windows: {e}");
    }
}

/// Avisa o usuário (notificação do Windows).
pub(crate) fn notify_user(app: &tauri::AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        log::warn!("notificação ({title}): {e}");
    }
}
