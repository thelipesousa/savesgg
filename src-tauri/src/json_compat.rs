//! O JSON que as telas leem (espelhado em `src/lib/types.ts`) e a configuração gravada.
//! Os nomes em português que restam já estão gravados no PC das pessoas: não mudam.

use serde_json::{json, to_value};

use savesgg_core::config::Config;
use savesgg_core::manifest::Store;
use savesgg_core::protection::Priority;
use savesgg_core::restore::BatchResult;
use savesgg_core::scan::Source;

use crate::auto::AutoStatusView;
use crate::commands::backup::BackupResultView;
use crate::commands::restore::{BatchItemView, GameSnapshotsView, RestoreProgress, SnapshotView};
use crate::commands::settings::SettingsView;
use crate::views::GameView;

#[test]
fn game_list() {
    let view = GameView {
        id: "hades".into(),
        name: "Hades".into(),
        store: Store::NoStore,
        source: Source::Heuristic,
        priority: Priority::High,
        protections: vec![],
        files: 1,
        total_bytes: 2,
        last_backup: None,
        save_roots: vec![],
        large: true,
        confirmed: false,
        cover_url: None,
        last_played: None,
    };
    assert_eq!(
        to_value(view).unwrap(),
        json!({
            "id": "hades", "name": "Hades", "store": "sem_loja", "source": "heuristic",
            "priority": "high", "protections": [], "files": 1, "total_bytes": 2,
            "last_backup": null, "save_roots": [], "large": true, "confirmed": false,
            "cover_url": null, "last_played": null
        })
    );
}

#[test]
fn restore_screen() {
    let game = GameSnapshotsView {
        game_id: "hades".into(),
        game_name: "Hades".into(),
        snapshots: vec![SnapshotView {
            stem: "s".into(),
            created: "c".into(),
            pinned: true,
            total_bytes: 1,
            safety: true,
        }],
        keep: None,
    };
    assert_eq!(
        to_value(game).unwrap(),
        json!({
            "game_id": "hades", "game_name": "Hades", "keep": null,
            "snapshots": [{
                "stem": "s", "created": "c", "pinned": true, "total_bytes": 1, "safety": true
            }]
        })
    );
    let item = BatchItemView {
        game_id: "hades".into(),
        game_name: "Hades".into(),
        result: BatchResult::NeedsFolder { missing: 1 },
    };
    assert_eq!(
        to_value(item).unwrap(),
        json!({
            "game_id": "hades", "game_name": "Hades",
            "result": { "type": "needs_folder", "missing": 1 }
        })
    );
    let progress = RestoreProgress {
        done: 1,
        total: 2,
        game: "Hades".into(),
    };
    assert_eq!(
        to_value(progress).unwrap(),
        json!({ "done": 1, "total": 2, "game": "Hades" })
    );
}

#[test]
fn backup_result_and_automatic_status() {
    let result = BackupResultView {
        game_id: "hades".into(),
        destination_id: "d".into(),
        status: "created",
        message: None,
    };
    assert_eq!(
        to_value(result).unwrap(),
        json!({ "game_id": "hades", "destination_id": "d", "status": "created", "message": null })
    );
    assert_eq!(
        to_value(AutoStatusView::default()).unwrap(),
        json!({
            "paused": false, "running": [], "waiting": 0, "pending": 0, "last_backup": null,
            "at_risk": 0, "copying": false, "scanning": false, "last_error": null, "cloud": []
        })
    );
}

#[test]
fn settings_and_the_config_file() {
    let settings = SettingsView {
        auto_destinations: vec![],
        autostart: true,
        auto_paused: false,
        keep_versions: 10,
        theme: "gamer".into(),
        game_view: "lista".into(),
        wizard_done: false,
        portable: true,
    };
    assert_eq!(
        to_value(settings).unwrap(),
        json!({
            "auto_destinations": [], "autostart": true, "auto_paused": false,
            "keep_versions": 10, "theme": "gamer", "game_view": "lista",
            "wizard_done": false, "portable": true
        })
    );
    assert_eq!(
        to_value(Config::default()).unwrap(),
        json!({
            "version": 1, "auto_destinations": [], "custom_folders": [], "keep_versions": 10,
            "per_game_keep": {}, "manual_games": [], "ignored_games": [], "confirmed_games": [],
            "theme": "gamer", "autostart": true, "auto_paused": false, "game_view": "lista",
            "wizard_done": false, "contas_nuvem": []
        })
    );
}
