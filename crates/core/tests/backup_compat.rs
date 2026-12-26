//! Formatos de backup que já estão nos pendrives, HDs e nuvens das pessoas, e o JSON que
//! a interface lê. Se um destes testes falhar, backups antigos deixariam de abrir.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, TimeZone, Utc};
use savesgg_core::backup::{BackupOutcome, LibraryIndex, backup_game, load_meta, set_safety};
use savesgg_core::cloud::CloudProvider;
use savesgg_core::destinations::{Destination, DestinationKind, DriveInfo, build_destinations};
use savesgg_core::manifest::{CloudFlags, Store};
use savesgg_core::paths::PathContext;
use savesgg_core::pending::pending_root;
use savesgg_core::restore::{LoteResultado, restore_latest};
use savesgg_core::scan::{DetectedGame, Source};
use savesgg_core::sync_folders::{SyncProvider, SyncRoot};
use serde_json::{Value, json};

const STEM: &str = "2026-11-20_21-40-05";

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 20, 21, 40, 5).unwrap()
}

fn ctx(root: &Path, user: &str, store_user: &str) -> PathContext {
    let home = root.join("Users").join(user);
    PathContext {
        app_data: home.join("AppData/Roaming"),
        local_app_data: home.join("AppData/Local"),
        local_app_data_low: home.join("AppData/LocalLow"),
        documents: home.join("Documents"),
        public: root.join("Users/Public"),
        program_data: root.join("ProgramData"),
        os_user_name: user.into(),
        store_user_id: Some(store_user.into()),
        home,
    }
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// Um destino como a versão 0.3.2 deixa, escrito à mão.
fn old_backup(dest: &Path, content: &[u8]) {
    let dir = dest.join("SavesGG/hades");
    fs::create_dir_all(&dir).unwrap();
    let mut zip = zip::ZipWriter::new(fs::File::create(dir.join(format!("{STEM}.zip"))).unwrap());
    zip.start_file(
        "winAppData/Hades/storeUserId/slot.sav",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(content).unwrap();
    zip.finish().unwrap();
    let meta = json!({
        "game_id": "hades", "game_name": "Hades", "created": "2026-11-20T21:40:05Z",
        "source_pc": "PC-DA-ANA",
        "files": [{
            "template": "<winAppData>/Hades/<storeUserId>/slot.sav",
            "zip_path": "winAppData/Hades/storeUserId/slot.sav",
            "size": content.len(),
            "blake3": blake3::hash(content).to_hex().to_string()
        }],
        "total_bytes": content.len(), "content_hash": "abc", "pinned": true,
        "store": "sem_loja", "store_user_id": "111", "store_game_id": null, "seguranca": false
    });
    fs::write(dir.join(format!("{STEM}.json")), meta.to_string()).unwrap();
    let index = json!({ "version": 1, "games": { "hades": [{
        "stem": STEM, "created": "2026-11-20T21:40:05Z", "pinned": true,
        "content_hash": "abc", "total_bytes": content.len(), "seguranca": false
    }]}});
    fs::write(dest.join("SavesGG/biblioteca.json"), index.to_string()).unwrap();
}

#[test]
fn old_backup_is_listed_and_restored_on_another_pc() {
    let t = tempfile::tempdir().unwrap();
    let dest = t.path().join("Pendrive");
    old_backup(&dest, b"progresso");
    let index = LibraryIndex::load(&dest).unwrap();
    assert!(index.games["hades"][0].pinned);
    assert_eq!(
        load_meta(&dest, "hades", STEM).unwrap().source_pc,
        "PC-DA-ANA"
    );

    let new_pc = ctx(t.path(), "Bruno", "222");
    let result = restore_latest(&dest, "hades", &new_pc, &[], now());
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        json!({ "tipo": "restaurado", "arquivos": 1, "seguranca": null })
    );
    let save = new_pc.app_data.join("Hades/222/slot.sav");
    assert_eq!(fs::read(save).unwrap(), b"progresso");
}

#[test]
fn new_backup_is_written_in_the_same_format() {
    let t = tempfile::tempdir().unwrap();
    let pc = ctx(t.path(), "Ana", "111");
    let save = pc.app_data.join("Hades/111");
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("slot.sav"), b"progresso").unwrap();
    let dest = t.path().join("Destino");
    fs::create_dir_all(&dest).unwrap();
    let game = DetectedGame {
        id: "hades".into(),
        name: "Hades".into(),
        store: Store::Steam,
        save_roots: vec![save.clone()],
        files: vec![save.join("slot.sav")],
        total_bytes: 9,
        cloud: CloudFlags::default(),
        source: Source::Manifesto,
        exe_hint: None,
        base: None,
        root: None,
        store_game_id: Some("1145360".into()),
        patterns: Vec::new(),
        steam_app_id: None,
        last_modified: None,
    };
    let outcome = backup_game(&game, &pc, &dest, 10, now()).unwrap();
    assert!(matches!(outcome, BackupOutcome::Criado(_)));
    set_safety(&dest, "hades", STEM).unwrap();

    let dir = dest.join("SavesGG/hades");
    let mut meta = read(&dir.join(format!("{STEM}.json")));
    meta["source_pc"] = "PC".into();
    // O hash do conteúdo diz se o save mudou: se o cálculo mudar, todo jogo ganharia
    // uma versão repetida na primeira passada.
    let content_hash = "402346fb35abc864200ad6cde98af1263650689e377bb629a7fd3c085aab36e9";
    assert_eq!(
        meta,
        json!({
            "game_id": "hades", "game_name": "Hades", "created": "2026-11-20T21:40:05Z",
            "source_pc": "PC",
            "files": [{
                "template": "<winAppData>/Hades/<storeUserId>/slot.sav",
                "zip_path": "winAppData/Hades/storeUserId/slot.sav",
                "size": 9,
                "blake3": blake3::hash(b"progresso").to_hex().to_string()
            }],
            "total_bytes": 9, "content_hash": content_hash, "pinned": false,
            "store": "steam", "store_user_id": "111", "store_game_id": "1145360",
            "seguranca": true
        })
    );
    assert_eq!(
        read(&dest.join("SavesGG/biblioteca.json")),
        json!({ "version": 1, "games": { "hades": [{
            "stem": STEM, "created": "2026-11-20T21:40:05Z", "pinned": false,
            "content_hash": content_hash, "total_bytes": 9, "seguranca": true
        }]}})
    );
}

#[test]
fn pending_queue_folder_does_not_change() {
    assert_eq!(
        pending_root(Path::new("base"), "disco:abcd1234"),
        Path::new("base").join("bd49cefd1b17efe1")
    );
}

#[test]
fn destination_ids_and_json_do_not_change() {
    let t = tempfile::tempdir().unwrap();
    let sync = [SyncRoot {
        provider: SyncProvider::OneDrive,
        path: PathBuf::from("Z:/OneDrive"),
    }];
    let drives = [DriveInfo {
        root: t.path().into(),
        label: "HD".into(),
        serial: 0xABCD_1234,
        free_bytes: None,
    }];
    let all = build_destinations(&sync, &drives, &[PathBuf::from("Z:/Backups")]);
    // Os ids ficam na configuração como destinos automáticos.
    let ids: Vec<&str> = all.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(
        ids,
        ["sync:z:/onedrive", "disco:abcd1234", "pasta:z:/backups"]
    );
    let kinds: Vec<Value> = all
        .iter()
        .map(|d: &Destination| serde_json::to_value(d.kind).unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            json!({ "tipo": "pasta_sincronizada", "provedor": "one_drive" }),
            json!({ "tipo": "disco_removivel" }),
            json!({ "tipo": "pasta_local" }),
        ]
    );
    assert_eq!(
        serde_json::to_value(DestinationKind::Nuvem(CloudProvider::Gdrive)).unwrap(),
        json!({ "tipo": "nuvem", "provedor": "gdrive" })
    );
    let keys: Vec<String> = serde_json::to_value(&all[0])
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        keys.into_iter().collect::<std::collections::BTreeSet<_>>(),
        [
            "id",
            "label",
            "kind",
            "root",
            "available",
            "free_bytes",
            "has_backup",
            "cliente_ativo"
        ]
        .map(String::from)
        .into()
    );
}

#[test]
fn batch_results_keep_the_json_the_screens_read() {
    let json_of = |r: LoteResultado| serde_json::to_value(r).unwrap();
    assert_eq!(
        json_of(LoteResultado::Restaurado {
            arquivos: 2,
            seguranca: Some("s".into())
        }),
        json!({ "tipo": "restaurado", "arquivos": 2, "seguranca": "s" })
    );
    assert_eq!(
        json_of(LoteResultado::PrecisaDePasta { faltando: 1 }),
        json!({ "tipo": "precisa_de_pasta", "faltando": 1 })
    );
    assert_eq!(
        json_of(LoteResultado::Erro {
            mensagem: "x".into()
        }),
        json!({ "tipo": "erro", "mensagem": "x" })
    );
}
