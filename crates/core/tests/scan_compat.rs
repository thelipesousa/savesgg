//! O que a busca de jogos grava ou manda para a interface. O id do jogo é o nome da pasta
//! dele nos backups: se mudasse, o app trataria o mesmo jogo como outro.

use std::fs;
use std::path::{Path, PathBuf};

use savesgg_core::config::Config;
use savesgg_core::manifest::{Store, parse};
use savesgg_core::paths::PathContext;
use savesgg_core::protection::Priority;
use savesgg_core::scan::{DetectedGame, ScanOptions, Source, game_id, scan};
use serde_json::{Value, json};

#[test]
fn game_ids_do_not_change() {
    for (name, id) in [
        ("Baldur's Gate 3", "baldurs-gate-3"),
        ("Pokémon Emerald", "pokemon-emerald"),
        ("  ELDEN RING: Nightreign ", "elden-ring-nightreign"),
        ("星のカービィ", "jogo-4b9c7cb0"),
    ] {
        assert_eq!(game_id(name), id);
    }
}

#[test]
fn store_and_source_names_do_not_change() {
    for name in ["steam", "epic", "gog", "xbox", "emulador", "sem_loja"] {
        let store: Store = serde_json::from_value(json!(name)).unwrap();
        assert_eq!(serde_json::to_value(store).unwrap(), json!(name));
    }
    for name in ["manifesto", "emulador", "heuristica", "manual"] {
        let source: Source = serde_json::from_value(json!(name)).unwrap();
        assert_eq!(serde_json::to_value(source).unwrap(), json!(name));
    }
    let priorities = [Priority::Alta, Priority::Media, Priority::Baixa];
    assert_eq!(
        serde_json::to_value(priorities).unwrap(),
        json!(["alta", "media", "baixa"])
    );
}

#[test]
fn games_added_by_hand_survive_loading_and_saving_the_config() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("config.json");
    let games = json!([{ "name": "Meu Jogo", "save_dir": "D:/saves", "exe": null }]);
    fs::write(&path, json!({ "manual_games": games }).to_string()).unwrap();
    Config::load_or_default(&path).save(&path).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["manual_games"], games);
}

fn touch(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"x").unwrap();
}

#[test]
fn every_kind_of_game_is_found_with_the_same_id_store_and_source() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().join("Users/Ana");
    let ctx = PathContext {
        app_data: home.join("AppData/Roaming"),
        local_app_data: home.join("AppData/Local"),
        local_app_data_low: home.join("AppData/LocalLow"),
        documents: home.join("Documents"),
        public: t.path().join("Users/Public"),
        program_data: t.path().join("ProgramData"),
        os_user_name: "Ana".into(),
        store_user_id: None,
        home,
    };
    touch(&ctx.home.join("Saved Games/Hades II/Profile1.sav"));
    touch(&ctx.documents.join("PCSX2/memcards/Mcd001.ps2"));
    touch(&ctx.documents.join("My Games/JogoIndie/slot1.sav"));
    touch(&t.path().join("Meu/saves/a.sav"));
    let wgs = ctx
        .local_app_data
        .join("Packages/Forza_1/SystemAppData/wgs");
    touch(&wgs.join("x"));
    let options = ScanOptions {
        manual: serde_json::from_value(json!([
            { "name": "Meu", "save_dir": t.path().join("Meu/saves"), "exe": null }
        ]))
        .unwrap(),
        ..Default::default()
    };
    let installed = savesgg_core::stores::xbox_from_packages(&ctx.local_app_data.join("Packages"));
    let manifest = parse(include_str!("fixtures/manifest-mini.yaml")).unwrap();
    let found = scan(&ctx, &manifest, &installed, &options);
    let rows: Vec<Value> = found
        .games
        .iter()
        .map(|g| json!([g.id, g.store, g.source, g.files.len()]))
        .collect();
    assert_eq!(
        rows,
        [
            json!(["forza", "xbox", "heuristica", 1]),
            json!(["hades-ii", "sem_loja", "manifesto", 1]),
            json!(["jogoindie", "sem_loja", "heuristica", 1]),
            json!(["meu", "sem_loja", "manual", 1]),
            json!(["pcsx2", "emulador", "emulador", 1]),
        ]
    );
}

/// Grava em `SCAN_OUT` o que a busca acha neste PC, para comparar duas versões do código.
#[test]
#[ignore = "usa os jogos deste PC (SAVESGG_MANIFEST e SCAN_OUT)"]
fn dumps_the_games_of_this_pc() {
    let path = |name: &str| PathBuf::from(std::env::var_os(name).expect(name));
    let manifest = parse(&fs::read_to_string(path("SAVESGG_MANIFEST")).unwrap()).unwrap();
    let installed = savesgg_core::stores::detect_all();
    let found = scan(
        &PathContext::from_system(),
        &manifest,
        &installed,
        &ScanOptions::default(),
    );
    let all: Vec<&DetectedGame> = found.games.iter().chain(&found.over_limit).collect();
    fs::write(path("SCAN_OUT"), serde_json::to_vec_pretty(&all).unwrap()).unwrap();
    eprintln!("{} jogos, {} instalados", all.len(), installed.len());
}
