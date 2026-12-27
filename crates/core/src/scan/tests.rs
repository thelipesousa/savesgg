//! A busca de ponta a ponta, em pastas de verdade.

use super::*;
use crate::manifest::{Store, parse};
use crate::paths::PathContext;
use crate::stores::InstalledGame;
use chrono::{DateTime, Utc};
use std::fs;
use std::path::Path;

fn ctx(root: &Path) -> PathContext {
    let home = root.join("Users/Joao");
    PathContext {
        app_data: home.join("AppData/Roaming"),
        local_app_data: home.join("AppData/Local"),
        local_app_data_low: home.join("AppData/LocalLow"),
        documents: home.join("Documents"),
        public: root.join("Users/Public"),
        program_data: root.join("ProgramData"),
        os_user_name: "Joao".into(),
        store_user_id: None,
        home,
    }
}

fn touch(p: &Path, bytes: usize) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, vec![b'x'; bytes]).unwrap();
}

fn manifest() -> crate::manifest::Manifest {
    parse(include_str!("../../tests/fixtures/manifest-mini.yaml")).unwrap()
}

fn elden_installed(root: &Path) -> InstalledGame {
    InstalledGame {
        name: "ELDEN RING".into(),
        store: Store::Steam,
        install_dir: root.join("Steam/steamapps/common/ELDEN RING"),
        store_game_id: Some("1245620".into()),
        store_user_id: Some("64734272".into()),
        store_root: Some(root.join("Steam")),
    }
}

#[test]
fn finds_a_game_from_the_manifest() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(
        &c.app_data.join("EldenRing/76561198025000000/ER0000.sl2"),
        10,
    );
    let r = scan(
        &c,
        &manifest(),
        &[elden_installed(t.path())],
        &ScanOptions::default(),
    );
    let er: Vec<_> = r.games.iter().filter(|g| g.name == "Elden Ring").collect();
    assert_eq!(er.len(), 1, "{:?}", r.games);
    assert_eq!(er[0].source, Source::Manifest);
    assert_eq!(er[0].store, Store::Steam);
    assert_eq!(er[0].files.len(), 1);
    assert_eq!(er[0].total_bytes, 10);
    assert!(er[0].cloud.steam);
}

#[test]
fn steam_userdata_comes_from_the_root() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    let steam = t.path().join("Steam");
    touch(&steam.join("userdata/64734272/1086940/remote/save.lsv"), 4);
    let inst = InstalledGame {
        name: "Jogo U".into(),
        store: Store::Steam,
        install_dir: steam.join("steamapps/common/JogoU"),
        store_game_id: Some("1086940".into()),
        store_user_id: Some("64734272".into()),
        store_root: Some(steam.clone()),
    };
    let m = parse("Jogo U:\n  files:\n    \"<root>/userdata/<storeUserId>/1086940/remote\":\n      tags: [save]\n  steam:\n    id: 1086940\n").unwrap();
    let r = scan(&c, &m, &[inst], &ScanOptions::default());
    let g = r.games.iter().find(|g| g.name == "Jogo U").expect("Jogo U");
    assert_eq!(g.files.len(), 1);
    assert_eq!(g.root.as_deref(), Some(steam.as_path()));
    assert_eq!(g.store_game_id.as_deref(), Some("1086940"));
}

#[test]
fn refresh_finds_new_saves_and_drops_deleted_ones() {
    // Jogos que criam saves numerados e apagam autosaves antigos.
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(&c.home.join("Saved Games/Hades II/Profile1.sav"), 5);
    touch(&c.home.join("Saved Games/Hades II/Profile2.sav"), 5);
    let r = scan(&c, &manifest(), &[], &ScanOptions::default());
    let g = r
        .games
        .iter()
        .find(|g| g.name == "Hades II")
        .unwrap()
        .clone();
    assert_eq!(g.files.len(), 2);
    fs::remove_file(c.home.join("Saved Games/Hades II/Profile1.sav")).unwrap();
    touch(&c.home.join("Saved Games/Hades II/Profile3.sav"), 7);
    let fresh = refresh_files(&g);
    let names: Vec<_> = fresh
        .files
        .iter()
        .map(|f| f.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["Profile2.sav", "Profile3.sav"]);
    assert_eq!(fresh.total_bytes, 12);
}

#[test]
fn refresh_lists_the_folder_of_a_manual_game() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    let dir = t.path().join("Jogos/Meu/saves");
    touch(&dir.join("a.sav"), 1);
    let opts = ScanOptions {
        manual: vec![ManualGame {
            name: "Meu".into(),
            save_dir: dir.clone(),
            exe: None,
        }],
        ..Default::default()
    };
    let g = scan(&c, &manifest(), &[], &opts)
        .games
        .into_iter()
        .find(|g| g.id == "meu")
        .unwrap();
    touch(&dir.join("sub/b.sav"), 1);
    assert_eq!(refresh_files(&g).files.len(), 2);
}

#[test]
fn manifest_game_without_store_is_found() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(&c.home.join("Saved Games/Hades II/Profile1.sav"), 5);
    let r = scan(&c, &manifest(), &[], &ScanOptions::default());
    let h = r
        .games
        .iter()
        .find(|g| g.name == "Hades II")
        .expect("Hades II");
    assert_eq!(h.store, Store::NoStore);
    assert_eq!(h.files.len(), 1);
}

#[test]
fn app_id_comes_from_the_manifest() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(&c.home.join("Saved Games/Hades II/Profile1.sav"), 5);
    let r = scan(&c, &manifest(), &[], &ScanOptions::default());
    let h = r.games.iter().find(|g| g.name == "Hades II").unwrap();
    assert_eq!(h.steam_app_id, Some(1145350));
}

#[test]
fn game_without_folder_is_not_listed() {
    let t = tempfile::tempdir().unwrap();
    let r = scan(&ctx(t.path()), &manifest(), &[], &ScanOptions::default());
    assert!(!r.games.iter().any(|g| g.name == "Celeste"));
}

#[test]
fn finds_pcsx2() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(&c.documents.join("PCSX2/memcards/Mcd001.ps2"), 8);
    let r = scan(&c, &manifest(), &[], &ScanOptions::default());
    let g = r.games.iter().find(|g| g.id == "pcsx2").expect("pcsx2");
    assert_eq!(g.store, Store::Emulator);
    assert_eq!(g.source, Source::Emulator);
    assert_eq!(g.files.len(), 1);
}

#[test]
fn portable_emulator_comes_from_extra_roots() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    let mgba = t.path().join("Emuladores/mGBA");
    touch(&mgba.join("mGBA.exe"), 1);
    touch(&mgba.join("Pokemon Emerald.sav"), 128);
    let found = find_emulator_roots(&[t.path().join("Emuladores")]);
    assert_eq!(found, vec![mgba.clone()]);
    let opts = ScanOptions {
        extra_roots: found,
        ..Default::default()
    };
    let r = scan(&c, &manifest(), &[], &opts);
    let g = r.games.iter().find(|g| g.id == "mgba").expect("mgba");
    assert_eq!(g.files, vec![mgba.join("Pokemon Emerald.sav")]);
}

#[test]
fn unknown_folder_with_a_save_is_suggested() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(&c.documents.join("My Games/JogoIndie/slot1.sav"), 3);
    touch(&c.app_data.join("Microsoft/Algo/save.dat"), 3);
    let r = scan(&c, &manifest(), &[], &ScanOptions::default());
    let g = r
        .games
        .iter()
        .find(|g| g.name == "JogoIndie")
        .expect("JogoIndie");
    assert_eq!(g.source, Source::Heuristic);
    assert!(
        !r.games
            .iter()
            .any(|g| g.name == "Microsoft" || g.name == "Algo")
    );
}

/// Programa feito com navegador embutido (Electron): estas pastas aparecem em todos.
fn electron_app(dir: &Path) {
    touch(&dir.join("Local Storage/leveldb/CURRENT"), 1);
    touch(&dir.join("GPUCache/index"), 1);
}

#[test]
fn program_with_an_embedded_browser_is_not_a_game() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    electron_app(&c.app_data.join("Programa"));
    touch(&c.app_data.join("Programa/plugin-list/saved.json"), 3);
    let r = scan(&c, &manifest(), &[], &ScanOptions::default());
    assert!(r.games.is_empty(), "{:?}", r.games);

    // Quem já confirmou não pode perder o backup automático sem aviso.
    let options = ScanOptions {
        confirmed: vec!["programa".into()],
        ..Default::default()
    };
    assert_eq!(scan(&c, &manifest(), &[], &options).games.len(), 1);
    let options = ScanOptions {
        confirmed: vec![domain::game::repeated_id("programa", "Programa")],
        ..Default::default()
    };
    assert_eq!(scan(&c, &manifest(), &[], &options).games.len(), 1);
}

#[test]
fn game_with_an_embedded_browser_is_still_suggested() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    electron_app(&c.app_data.join("Jogo A"));
    touch(&c.app_data.join("Jogo A/saves/perfil/slot.json"), 3);
    electron_app(&c.app_data.join("Jogo B"));
    touch(&c.app_data.join("Jogo B/slot1.sav"), 3);
    // Sem navegador embutido, o nome do arquivo continua bastando.
    touch(&c.app_data.join("Jogo C/save.json"), 3);
    let r = scan(&c, &manifest(), &[], &ScanOptions::default());
    let names: Vec<_> = r.games.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Jogo A", "Jogo B", "Jogo C"]);
}

#[test]
fn webview_cache_is_not_suggested() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(
        &c.local_app_data_low
            .join("Empresa/EBWebView/Default/save.dat"),
        3,
    );
    let r = scan(&c, &manifest(), &[], &ScanOptions::default());
    assert!(
        !r.games.iter().any(|g| g.name == "EBWebView"),
        "{:?}",
        r.games
    );
}

#[test]
fn rule_of_another_store_applies_without_store() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    let m = parse(
        "Jogo X:
  files:
    \"<home>/AppData/LocalLow/Studio/Jogo X/<storeUserId>\":
      tags: [save]
      when:
        - os: windows
          store: steam
",
    )
    .unwrap();
    touch(&c.local_app_data_low.join("Studio/Jogo X/123/slot.sav"), 3);
    let r = scan(&c, &m, &[], &ScanOptions::default());
    let g = r.games.iter().find(|g| g.name == "Jogo X").expect("Jogo X");
    assert_eq!(g.source, Source::Manifest);
}

#[test]
fn brackets_are_literal() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(&c.app_data.join("[Estudio] Jogo/Saves/a.sav"), 2);
    touch(&c.app_data.join("E Jogo/Saves/b.sav"), 2);
    let m = parse(
        "Jogo C:
  files:
    \"<winAppData>/[Estudio] Jogo/Saves\":
      tags: [save]
",
    )
    .unwrap();
    let r = scan(&c, &m, &[], &ScanOptions::default());
    let g = r.games.iter().find(|g| g.name == "Jogo C").expect("Jogo C");
    assert_eq!(g.files.len(), 1);
    assert!(g.files[0].ends_with("a.sav"));
}

#[test]
fn wildcard_in_the_middle_of_the_path() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(
        &c.local_app_data
            .join("Packages/Estudio.Jogo_abc123/SystemAppData/wgs/x"),
        2,
    );
    touch(
        &c.local_app_data
            .join("Packages/Outro_zzz/SystemAppData/wgs/y"),
        2,
    );
    let m = parse(
        "Jogo W:
  files:
    \"<winLocalAppData>/Packages/Estudio.Jogo_*/SystemAppData/wgs\":
      tags: [save]
",
    )
    .unwrap();
    let r = scan(&c, &m, &[], &ScanOptions::default());
    let g = r.games.iter().find(|g| g.name == "Jogo W").expect("Jogo W");
    assert_eq!(g.files.len(), 1);
    assert!(g.files[0].ends_with("x"));
}

#[test]
fn known_game_is_not_suggested_again() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(
        &c.local_app_data_low
            .join("Team Cherry/Hollow Knight/user1.dat"),
        4,
    );
    let r = scan(&c, &manifest(), &[], &ScanOptions::default());
    let hk: Vec<_> = r
        .games
        .iter()
        .filter(|g| g.name.contains("Hollow"))
        .collect();
    assert_eq!(hk.len(), 1, "{hk:?}");
    assert_eq!(hk[0].source, Source::Manifest);
}

#[test]
fn valid_name_is_trimmed() {
    assert_eq!(
        validate_game_name("  Meu Jogo  "),
        Ok("Meu Jogo".to_string())
    );
}

#[test]
fn empty_name_is_refused() {
    assert!(validate_game_name("").is_err());
    assert!(validate_game_name("    ").is_err());
}

#[test]
fn name_with_81_characters_is_refused() {
    assert!(validate_game_name(&"a".repeat(81)).is_err());
    assert!(validate_game_name(&"á".repeat(80)).is_ok());
}

#[test]
fn name_with_line_break_is_refused() {
    assert!(
        validate_game_name(
            "Meu
Jogo"
        )
        .is_err()
    );
}

#[test]
fn finds_a_manual_game() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    let dir = t.path().join("Jogos/MeuJogo/saves");
    touch(&dir.join("a.sav"), 1);
    touch(&dir.join("sub/b.sav"), 1);
    let opts = ScanOptions {
        manual: vec![ManualGame {
            name: "Meu Jogo".into(),
            save_dir: dir.clone(),
            exe: None,
        }],
        ..Default::default()
    };
    let r = scan(&c, &manifest(), &[], &opts);
    let g = r.games.iter().find(|g| g.id == "meu-jogo").expect("manual");
    assert_eq!(g.source, Source::Manual);
    assert_eq!(g.files.len(), 2);
    assert_eq!(g.save_roots, vec![dir]);
}

#[test]
fn last_modified_is_the_newest_file() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    let dir = t.path().join("Jogos/MeuJogo/saves");
    touch(&dir.join("velho.sav"), 1);
    touch(&dir.join("novo.sav"), 1);
    let base = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000);
    let set = |name: &str, s: u64| {
        fs::File::options()
            .write(true)
            .open(dir.join(name))
            .unwrap()
            .set_modified(base + std::time::Duration::from_secs(s))
            .unwrap();
    };
    set("velho.sav", 0);
    set("novo.sav", 3600);
    let opts = ScanOptions {
        manual: vec![ManualGame {
            name: "Meu Jogo".into(),
            save_dir: dir.clone(),
            exe: None,
        }],
        ..Default::default()
    };
    let r = scan(&c, &manifest(), &[], &opts);
    let g = r.games.iter().find(|g| g.id == "meu-jogo").unwrap();
    let expected: DateTime<Utc> = (base + std::time::Duration::from_secs(3600)).into();
    assert_eq!(g.last_modified, Some(expected));
}

#[test]
fn game_over_the_limit_is_separated() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(&c.home.join("Saved Games/Hades II/Profile1.sav"), 2000);
    let r = scan_with_limit(&c, &manifest(), &[], &ScanOptions::default(), 1000);
    assert!(!r.games.iter().any(|g| g.name == "Hades II"));
    assert!(r.over_limit.iter().any(|g| g.name == "Hades II"));
}

#[test]
fn id_of_a_name_without_latin_letters_is_not_empty() {
    let a = game_id("Звёздный путь");
    let b = game_id("星のカービィ");
    assert!(a.starts_with("jogo-") && a.len() > 5, "{a}");
    assert!(b.starts_with("jogo-"), "{b}");
    assert_ne!(a, b);
    assert_eq!(game_id("***"), game_id("***"));
}

#[test]
fn repeated_ids_are_told_apart() {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    touch(&c.app_data.join("KlausA/s.sav"), 1);
    touch(&c.app_data.join("KlausB/s.sav"), 1);
    let m = parse(
        "Klaus:
  files:
    \"<winAppData>/KlausA\":
      tags: [save]
-KLAUS-:
  files:
    \"<winAppData>/KlausB\":
      tags: [save]
",
    )
    .unwrap();
    let r = scan(&c, &m, &[], &ScanOptions::default());
    let ids: Vec<_> = r
        .games
        .iter()
        .filter(|g| g.name.to_lowercase().contains("klaus"))
        .map(|g| g.id.clone())
        .collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_ne!(ids[0], ids[1]);
}

#[test]
fn game_id_has_no_accents() {
    assert_eq!(game_id("Pokémon Emerald"), "pokemon-emerald");
    assert_eq!(game_id("Baldur's Gate 3"), "baldurs-gate-3");
    assert_eq!(
        game_id("  ELDEN RING: Nightreign "),
        "elden-ring-nightreign"
    );
}

#[test]
fn non_ascii_path_works() {
    let t = tempfile::tempdir().unwrap();
    let mut c = ctx(t.path());
    c.home = t.path().join("Users/João");
    touch(&c.home.join("Saved Games/Hades II/Profile1.sav"), 1);
    let r = scan(&c, &manifest(), &[], &ScanOptions::default());
    assert!(r.games.iter().any(|g| g.name == "Hades II"));
}

mod real_pc {
    /// `SAVESGG_MANIFEST=<arquivo> cargo test --release -- --ignored varre_pc_real --nocapture`
    #[test]
    #[ignore]
    fn scans_this_pc() {
        let path = std::env::var("SAVESGG_MANIFEST").expect("defina SAVESGG_MANIFEST");
        let m = crate::manifest::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
        let ctx = crate::paths::PathContext::from_system();
        let t = std::time::Instant::now();
        let installed = crate::stores::detect_all();
        let roots: Vec<_> = ["C:\\", "D:\\"]
            .iter()
            .map(std::path::PathBuf::from)
            .collect();
        let emus = super::find_emulator_roots(&roots);
        eprintln!("busca de emuladores: {:?}", t.elapsed());
        let th = std::time::Instant::now();
        let n =
            super::super::application::suggest::candidates(&super::DirCache::default(), &ctx, &[])
                .len();
        eprintln!("heurística: {n} candidatos em {:?}", th.elapsed());
        let opts = super::ScanOptions {
            extra_roots: emus.clone(),
            ..Default::default()
        };
        let r = super::scan(&ctx, &m, &installed, &opts);
        eprintln!("emuladores portáteis: {emus:?}");
        for g in r.games.iter().chain(&r.over_limit) {
            eprintln!(
                "{:?} | {:?} | {} | {} arquivos | {} KB",
                g.source,
                g.store,
                g.name,
                g.files.len(),
                g.total_bytes / 1024
            );
        }
        eprintln!(
            "jogos: {} (+{} grandes) em {:?}",
            r.games.len(),
            r.over_limit.len(),
            t.elapsed()
        );
    }
}
