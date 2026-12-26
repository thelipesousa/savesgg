//! Backups trocados entre duas versões do SavesGG, com os jogos deste PC. O arquivo só usa
//! o que existe desde a 0.3.2, para rodar igual no código antigo e no novo:
//!
//! 1. numa versão: `REAL_DEST=<pasta vazia> SAVESGG_MANIFEST=<manifest.yaml>
//!    cargo test -p savesgg-core --test real_backups -- --ignored writes --nocapture`
//! 2. na outra: `REAL_DEST=<a mesma pasta> cargo test ... -- --ignored reads --nocapture`
//!
//! Nada é escrito fora de `REAL_DEST` e da pasta temporária.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use savesgg_core::backup::{LibraryIndex, backup_game, load_meta, snapshot_paths};
use savesgg_core::paths::{GameVars, PathContext};
use savesgg_core::restore::{apply_restore, plan_restore};
use savesgg_core::scan::{ScanOptions, scan};

fn dest() -> PathBuf {
    PathBuf::from(std::env::var_os("REAL_DEST").expect("defina REAL_DEST"))
}

/// Um PC de mentira inteiro dentro de `root`.
fn fake_pc(root: &Path) -> PathContext {
    let home = root.join("Users/Bruno");
    PathContext {
        app_data: home.join("AppData/Roaming"),
        local_app_data: home.join("AppData/Local"),
        local_app_data_low: home.join("AppData/LocalLow"),
        documents: home.join("Documents"),
        public: root.join("Users/Public"),
        program_data: root.join("ProgramData"),
        os_user_name: "Bruno".into(),
        store_user_id: Some("222".into()),
        home,
    }
}

#[test]
#[ignore = "usa os jogos deste PC (REAL_DEST e SAVESGG_MANIFEST)"]
fn writes_a_backup_of_every_game() {
    let path = std::env::var("SAVESGG_MANIFEST").expect("defina SAVESGG_MANIFEST");
    let manifest = savesgg_core::manifest::parse(&fs::read_to_string(path).unwrap()).unwrap();
    let ctx = PathContext::from_system();
    let installed = savesgg_core::stores::detect_all();
    let found = scan(&ctx, &manifest, &installed, &ScanOptions::default());
    let mut written = 0;
    for g in &found.games {
        match backup_game(g, &ctx, &dest(), 10, Utc::now()) {
            Ok(_) => written += 1,
            // Programa aberto agora: recusar é o certo.
            Err(e) => eprintln!("pulado {}: {e}", g.name),
        }
    }
    eprintln!("{written} jogos gravados");
    assert!(written > 0);
}

#[test]
#[ignore = "lê os backups de REAL_DEST"]
fn reads_and_restores_every_version() {
    let dest = dest();
    let index = LibraryIndex::load(&dest).unwrap();
    let (mut restored, mut files, mut only_meta) = (0, 0, 0);
    for (game, versions) in &index.games {
        for v in versions {
            let t = tempfile::tempdir().unwrap();
            let pc = fake_pc(t.path());
            let vars = GameVars {
                base: Some(t.path().join("Jogo")),
                root: Some(t.path().join("Loja")),
                ..Default::default()
            };
            let meta = load_meta(&dest, game, &v.stem).unwrap();
            let mut plan = plan_restore(&dest, game, &v.stem, &pc, &vars).unwrap();
            if !snapshot_paths(&dest, game, &v.stem).0.is_file() {
                only_meta += 1; // o zip está só na nuvem
                continue;
            }
            // Caminho absoluto apontaria para o PC de verdade: fica de fora.
            for item in &mut plan.items {
                item.target = item.target.take().filter(|p| p.starts_with(t.path()));
            }
            let report = apply_restore(&plan, &dest, &pc, &BTreeMap::new(), Utc::now()).unwrap();
            let expected: Vec<_> = plan
                .items
                .iter()
                .filter_map(|i| Some((i.target.as_ref()?, &i.zip_path)))
                .collect();
            assert_eq!(report.restored, expected.len(), "{game}");
            for (target, zip_path) in &expected {
                let entry = meta.files.iter().find(|f| &f.zip_path == *zip_path);
                let hash = blake3::hash(&fs::read(target).unwrap()).to_hex();
                assert_eq!(hash.as_str(), entry.unwrap().blake3, "{target:?}");
            }
            eprintln!(
                "{} | {} de {} arquivos conferem",
                meta.game_name,
                expected.len(),
                meta.files.len()
            );
            restored += 1;
            files += expected.len();
        }
    }
    eprintln!("{restored} versões restauradas, {files} arquivos, {only_meta} só com a ficha");
    assert!(restored + only_meta > 0);
}
