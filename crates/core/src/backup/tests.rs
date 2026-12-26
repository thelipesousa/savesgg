//! O backup de ponta a ponta, em pastas de verdade.

use super::*;
use crate::manifest::{CloudFlags, Store};
use crate::paths::PathContext;
use crate::protection::BackupHistory;
use crate::scan::{DetectedGame, Source};
use chrono::{Duration, TimeZone, Utc};
use std::fs;
use std::path::{Path, PathBuf};

fn ctx(root: &Path) -> PathContext {
    let home = root.join("Users/Ana");
    PathContext {
        app_data: home.join("AppData/Roaming"),
        local_app_data: home.join("AppData/Local"),
        local_app_data_low: home.join("AppData/LocalLow"),
        documents: home.join("Documents"),
        public: root.join("Users/Public"),
        program_data: root.join("ProgramData"),
        os_user_name: "Ana".into(),
        store_user_id: Some("111".into()),
        home,
    }
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 20, 21, 40, 5).unwrap()
}

struct Fixture {
    _t: tempfile::TempDir,
    ctx: PathContext,
    dest: PathBuf,
    game: DetectedGame,
}

fn fixture() -> Fixture {
    let t = tempfile::tempdir().unwrap();
    let c = ctx(t.path());
    let save = c.app_data.join("EldenRing/111");
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("ER0000.sl2"), b"slot").unwrap();
    fs::write(save.join("ER0000.sl2.bak"), b"slot-bak").unwrap();
    let dest = t.path().join("Destino");
    fs::create_dir_all(&dest).unwrap();
    let game = DetectedGame {
        id: "elden-ring".into(),
        name: "Elden Ring".into(),
        store: Store::Steam,
        save_roots: vec![save.clone()],
        files: vec![save.join("ER0000.sl2"), save.join("ER0000.sl2.bak")],
        total_bytes: 12,
        cloud: CloudFlags::default(),
        source: Source::Manifesto,
        exe_hint: None,
        base: None,
        root: None,
        store_game_id: None,
        patterns: Vec::new(),
        steam_app_id: None,
        last_modified: None,
    };
    Fixture {
        _t: t,
        ctx: c,
        dest,
        game,
    }
}

fn zip_names(path: &Path) -> Vec<String> {
    let mut z = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    (0..z.len())
        .map(|i| z.by_index(i).unwrap().name().unwrap().to_string())
        .collect()
}

#[test]
fn creates_version_and_index() {
    let f = fixture();
    let out = backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap();
    let BackupOutcome::Created(r) = out else {
        panic!("esperava Criado")
    };
    assert_eq!(r.stem, "2026-11-20_21-40-05");
    let dir = f.dest.join("SavesGG/elden-ring");
    assert!(dir.join("2026-11-20_21-40-05.zip").is_file());
    assert!(f.dest.join("SavesGG/biblioteca.json").is_file());
    assert_eq!(zip_names(&dir.join("2026-11-20_21-40-05.zip")).len(), 2);
    let meta: SnapshotMeta =
        serde_json::from_str(&fs::read_to_string(dir.join("2026-11-20_21-40-05.json")).unwrap())
            .unwrap();
    assert_eq!(meta.files.len(), 2);
    assert!(
        meta.files.iter().all(|e| e.template.starts_with('<')),
        "{:?}",
        meta.files
    );
    assert_eq!(
        meta.files[0].template,
        "<winAppData>/EldenRing/<storeUserId>/ER0000.sl2"
    );
    assert_eq!(meta.store_user_id.as_deref(), Some("111"));
    let idx = LibraryIndex::load(&f.dest).unwrap();
    assert_eq!(idx.games["elden-ring"].len(), 1);
    assert_eq!(idx.last_backup("elden-ring"), Some(now()));
}

#[test]
fn template_uses_base_and_id64() {
    let f = fixture();
    let mut g = f.game.clone();
    let base = f.dest.parent().unwrap().join("Jogos/MeuJogo");
    fs::create_dir_all(base.join("Saves")).unwrap();
    fs::write(base.join("Saves/a.sav"), b"x").unwrap();
    // id3 "111" do contexto = id64 76561197960265839
    let er = f.ctx.app_data.join("EldenRing/76561197960265839");
    fs::create_dir_all(&er).unwrap();
    fs::write(er.join("ER0000.sl2"), b"y").unwrap();
    g.base = Some(base.clone());
    g.store_game_id = Some("123".into());
    g.files = vec![base.join("Saves/a.sav"), er.join("ER0000.sl2")];
    let BackupOutcome::Created(r) = backup_game(&g, &f.ctx, &f.dest, 10, now()).unwrap() else {
        panic!()
    };
    let meta = load_meta(&f.dest, "elden-ring", &r.stem).unwrap();
    let t: Vec<_> = meta.files.iter().map(|e| e.template.as_str()).collect();
    assert!(t.contains(&"<base>/Saves/a.sav"), "{t:?}");
    assert!(
        t.contains(&"<winAppData>/EldenRing/<storeUserId64>/ER0000.sl2"),
        "{t:?}"
    );
    assert_eq!(meta.store_game_id.as_deref(), Some("123"));
}

#[test]
fn unchanged_save_creates_nothing() {
    let f = fixture();
    backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap();
    let out = backup_game(&f.game, &f.ctx, &f.dest, 10, now() + Duration::seconds(60)).unwrap();
    assert_eq!(out, BackupOutcome::Unchanged);
    assert_eq!(
        LibraryIndex::load(&f.dest).unwrap().games["elden-ring"].len(),
        1
    );
}

#[test]
fn same_second_does_not_overwrite() {
    let f = fixture();
    backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap();
    fs::write(&f.game.files[0], b"mudou").unwrap();
    let BackupOutcome::Created(r) = backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap()
    else {
        panic!()
    };
    assert_ne!(r.stem, "2026-11-20_21-40-05");
    assert_eq!(
        LibraryIndex::load(&f.dest).unwrap().games["elden-ring"].len(),
        2
    );
}

fn r(stem: &str, h: i64, safety: bool) -> SnapshotRef {
    SnapshotRef {
        stem: stem.into(),
        created: now() + Duration::hours(h),
        pinned: false,
        content_hash: String::new(),
        total_bytes: 0,
        safety,
    }
}

#[test]
fn latest_ignores_safety_versions() {
    let refs = vec![r("antiga", 0, false), r("nova", 1, true)];
    assert_eq!(latest_restorable(&refs).unwrap().stem, "antiga");
    let only_safety = vec![r("a", 0, true), r("b", 1, true)];
    assert!(latest_restorable(&only_safety).is_none());
}

#[test]
fn set_safety_writes_index_and_json() {
    let f = fixture();
    backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap();
    set_safety(&f.dest, "elden-ring", "2026-11-20_21-40-05").unwrap();
    let idx = LibraryIndex::load(&f.dest).unwrap();
    assert!(idx.games["elden-ring"][0].safety);
    assert!(
        load_meta(&f.dest, "elden-ring", "2026-11-20_21-40-05")
            .unwrap()
            .safety
    );
}

#[test]
fn old_json_without_safety_reads_false() {
    let f = fixture();
    backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap();
    let (_, json) = snapshot_paths(&f.dest, "elden-ring", "2026-11-20_21-40-05");
    let mut v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&json).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("seguranca");
    fs::write(&json, v.to_string()).unwrap();
    assert!(
        !load_meta(&f.dest, "elden-ring", "2026-11-20_21-40-05")
            .unwrap()
            .safety
    );
}

#[test]
fn retention_keeps_10_and_pinned() {
    let f = fixture();
    for i in 0..12 {
        fs::write(&f.game.files[0], format!("versao {i}")).unwrap();
        backup_game(&f.game, &f.ctx, &f.dest, 10, now() + Duration::seconds(i)).unwrap();
        if i == 0 {
            set_pinned(&f.dest, "elden-ring", "2026-11-20_21-40-05", true).unwrap();
        }
    }
    let refs = &LibraryIndex::load(&f.dest).unwrap().games["elden-ring"];
    assert_eq!(refs.len(), 11);
    assert!(
        refs.iter()
            .any(|r| r.stem == "2026-11-20_21-40-05" && r.pinned)
    );
    assert!(
        !refs.iter().any(|r| r.stem == "2026-11-20_21-40-06"),
        "a 2ª deveria sair"
    );
    let zips = fs::read_dir(f.dest.join("SavesGG/elden-ring"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "zip"))
        .count();
    assert_eq!(zips, 11);
}

#[cfg(windows)]
#[test]
fn locked_file_writes_nothing() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = fixture();
    let _lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&f.game.files[0])
        .unwrap();
    let err = backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap_err();
    assert!(matches!(err, CoreError::FileLocked(_)), "{err:?}");
    assert!(
        !f.dest.join("SavesGG/elden-ring").exists()
            || fs::read_dir(f.dest.join("SavesGG/elden-ring"))
                .unwrap()
                .next()
                .is_none()
    );
    assert!(!f.dest.join("SavesGG/biblioteca.json").exists());
}

#[test]
fn failed_backup_keeps_the_index() {
    let f = fixture();
    backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap();
    let before = fs::read_to_string(f.dest.join("SavesGG/biblioteca.json")).unwrap();
    fs::write(&f.game.files[0], b"mudou").unwrap();
    let err = backup_game_inner(
        &f.game,
        &f.ctx,
        &f.dest,
        10,
        now() + Duration::seconds(1),
        FailPoint::BeforeRename,
    );
    assert!(err.is_err());
    let after = fs::read_to_string(f.dest.join("SavesGG/biblioteca.json")).unwrap();
    assert_eq!(before, after);
    serde_json::from_str::<serde_json::Value>(&after).unwrap();
    let leftovers = fs::read_dir(f.dest.join("SavesGG/elden-ring"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(leftovers, 0, "temporários devem ser limpos");
}

#[test]
fn file_changed_while_copying_is_not_a_version() {
    let f = fixture();
    let err = backup_game_inner(
        &f.game,
        &f.ctx,
        &f.dest,
        10,
        now(),
        FailPoint::ChangeBetweenPasses,
    )
    .unwrap_err();
    assert!(matches!(err, CoreError::FileChanged(_)), "{err:?}");
    let idx = LibraryIndex::load(&f.dest).unwrap();
    assert!(idx.games.get("elden-ring").is_none_or(|v| v.is_empty()));
    let dir = f.dest.join("SavesGG/elden-ring");
    let leftovers = fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
    assert_eq!(leftovers, 0, "nada pode sobrar no destino");
}

#[test]
fn large_file_is_streamed() {
    let f = fixture();
    let big = vec![7u8; 20 * 1024 * 1024];
    fs::write(&f.game.files[0], &big).unwrap();
    let BackupOutcome::Created(r) = backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap()
    else {
        panic!()
    };
    let mut z = zip::ZipArchive::new(
        fs::File::open(f.dest.join(format!("SavesGG/elden-ring/{}.zip", r.stem))).unwrap(),
    )
    .unwrap();
    let name = z.by_index(0).unwrap().name().unwrap().to_string();
    let size = (0..z.len())
        .map(|i| z.by_index(i).unwrap().size())
        .max()
        .unwrap();
    assert_eq!(size, big.len() as u64, "{name}");
}

#[test]
fn outdated_index_is_rebuilt_from_json() {
    let f = fixture();
    backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap();
    let only_first = fs::read_to_string(f.dest.join("SavesGG/biblioteca.json")).unwrap();
    fs::write(&f.game.files[0], b"mudou").unwrap();
    backup_game(&f.game, &f.ctx, &f.dest, 10, now() + Duration::seconds(5)).unwrap();
    // Outro PC sincronizado sobrescreve o índice com uma cópia antiga.
    fs::write(f.dest.join("SavesGG/biblioteca.json"), only_first).unwrap();
    let idx = LibraryIndex::load(&f.dest).unwrap();
    assert_eq!(idx.games["elden-ring"].len(), 2);
    assert_eq!(
        idx.last_backup("elden-ring"),
        Some(now() + Duration::seconds(5))
    );
}

#[test]
fn missing_index_is_rebuilt() {
    let f = fixture();
    backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap();
    fs::remove_file(f.dest.join("SavesGG/biblioteca.json")).unwrap();
    let idx = LibraryIndex::load(&f.dest).unwrap();
    assert_eq!(idx.games["elden-ring"].len(), 1);
}

#[test]
fn cleans_orphan_temp_files() {
    let f = fixture();
    backup_game(&f.game, &f.ctx, &f.dest, 10, now()).unwrap();
    fs::write(f.dest.join("SavesGG/elden-ring/x.zip.tmp"), b"pela metade").unwrap();
    fs::write(f.dest.join("SavesGG/biblioteca.json.tmp"), b"{").unwrap();
    assert_eq!(cleanup_temp(&f.dest), 2);
    assert!(!f.dest.join("SavesGG/elden-ring/x.zip.tmp").exists());
    assert_eq!(
        LibraryIndex::load(&f.dest).unwrap().games["elden-ring"].len(),
        1
    );
    assert_eq!(cleanup_temp(&f.dest), 0);
}

#[test]
fn missing_destination_is_an_error() {
    let f = fixture();
    let err = backup_game(&f.game, &f.ctx, Path::new("Z:/nao-existe"), 10, now()).unwrap_err();
    assert!(
        matches!(err, CoreError::DestinationUnavailable(_)),
        "{err:?}"
    );
}
