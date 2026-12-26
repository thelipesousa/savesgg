//! Restauração: devolve cada save ao lugar certo, no PC atual.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use super::application::restore as app;
pub use super::domain::restore_plan::{
    BatchResult, RestoreItem, RestorePlan, RestoreReport, vars_for,
};
use super::infrastructure::fs_store::FsBackupStore;
use super::infrastructure::save_files::FsSaveFiles;
use crate::CoreError;
pub use crate::paths::{GameVars, PathContext};
use crate::stores::InstalledGame;

/// Monta o plano: para onde vai cada arquivo e o que já existe lá.
pub fn plan_restore(
    dest_root: &Path,
    game_id: &str,
    stem: &str,
    ctx: &PathContext,
    vars: &GameVars,
) -> Result<RestorePlan, CoreError> {
    let store = FsBackupStore::new(dest_root);
    app::plan(&store, &FsSaveFiles, game_id, stem, ctx, vars)
}

/// Valida as pastas escolhidas pelo usuário para itens sem destino (zip_path → pasta).
pub fn resolve_overrides(
    plan: &RestorePlan,
    folders: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, PathBuf>, CoreError> {
    app::resolve_overrides(&FsSaveFiles, plan, folders)
}

/// Executa o plano. `overrides` (zip_path → arquivo final) resolve itens sem destino.
/// Antes de sobrescrever, guarda os saves atuais como uma versão fixada.
pub fn apply_restore(
    plan: &RestorePlan,
    dest_root: &Path,
    ctx: &PathContext,
    overrides: &BTreeMap<String, PathBuf>,
    now: DateTime<Utc>,
) -> Result<RestoreReport, CoreError> {
    let store = FsBackupStore::new(dest_root);
    app::apply(plan, &store, &FsSaveFiles, ctx, overrides, now)
}

/// Restaura a versão mais recente (que não seja de segurança) de um jogo.
pub fn restore_latest(
    dest_root: &Path,
    game_id: &str,
    ctx: &PathContext,
    installed: &[InstalledGame],
    now: DateTime<Utc>,
) -> BatchResult {
    let store = FsBackupStore::new(dest_root);
    app::restore_latest(&store, &FsSaveFiles, game_id, ctx, installed, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{BackupOutcome, LibraryIndex, backup_game, load_meta, snapshot_paths};
    use crate::backup::{latest_restorable, set_safety};
    use crate::manifest::{CloudFlags, Store};
    use crate::scan::{DetectedGame, Source};
    use chrono::{Duration, TimeZone, Utc};
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};

    fn ctx(root: &Path, user: &str, sid: &str) -> PathContext {
        let home = root.join("Users").join(user);
        PathContext {
            app_data: home.join("AppData/Roaming"),
            local_app_data: home.join("AppData/Local"),
            local_app_data_low: home.join("AppData/LocalLow"),
            documents: home.join("Documents"),
            public: root.join("Users/Public"),
            program_data: root.join("ProgramData"),
            os_user_name: user.into(),
            store_user_id: Some(sid.into()),
            home,
        }
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 10, 0, 0).unwrap()
    }

    /// Faz um backup do "Elden Ring" no PC da Ana e devolve (tempdir, destino, stem).
    fn ana_backup() -> (tempfile::TempDir, PathBuf, String) {
        let t = tempfile::tempdir().unwrap();
        let a = ctx(t.path(), "Ana", "111");
        let save = a.app_data.join("EldenRing/111");
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("ER0000.sl2"), b"progresso da ana").unwrap();
        let dest = t.path().join("Pendrive");
        fs::create_dir_all(&dest).unwrap();
        let game = DetectedGame {
            id: "elden-ring".into(),
            name: "Elden Ring".into(),
            store: Store::Steam,
            save_roots: vec![save.clone()],
            files: vec![save.join("ER0000.sl2")],
            total_bytes: 16,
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
        let BackupOutcome::Created(r) = backup_game(&game, &a, &dest, 10, now()).unwrap() else {
            panic!()
        };
        (t, dest, r.stem)
    }

    /// Faz outra versão do save da Ana com `content`, `hours` depois de `now()`.
    fn another_ana_version(root: &Path, dest: &Path, content: &[u8], hours: i64) -> String {
        let a = ctx(root, "Ana", "111");
        let save = a.app_data.join("EldenRing/111");
        fs::write(save.join("ER0000.sl2"), content).unwrap();
        let game = DetectedGame {
            id: "elden-ring".into(),
            name: "Elden Ring".into(),
            store: Store::Steam,
            save_roots: vec![save.clone()],
            files: vec![save.join("ER0000.sl2")],
            total_bytes: content.len() as u64,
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
        match backup_game(&game, &a, dest, 10, now() + Duration::hours(hours)).unwrap() {
            BackupOutcome::Created(r) => r.stem,
            BackupOutcome::Unchanged => panic!("sem mudança"),
        }
    }

    #[test]
    fn batch_restores_the_latest() {
        let (t, dest, _) = ana_backup();
        another_ana_version(t.path(), &dest, b"chefe final", 1);
        let b = ctx(t.path(), "Bruno", "222");
        let r = restore_latest(&dest, "elden-ring", &b, &[], now() + Duration::hours(2));
        assert_eq!(
            r,
            BatchResult::Restored {
                files: 1,
                safety: None
            }
        );
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        assert_eq!(fs::read(target).unwrap(), b"chefe final");
    }

    #[test]
    fn batch_skips_safety_versions() {
        let (t, dest, _) = ana_backup();
        let newer = another_ana_version(t.path(), &dest, b"estado antigo do pc", 1);
        set_safety(&dest, "elden-ring", &newer).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        restore_latest(&dest, "elden-ring", &b, &[], now() + Duration::hours(2));
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        assert_eq!(fs::read(target).unwrap(), b"progresso da ana");
    }

    #[test]
    fn batch_with_only_safety_versions_is_an_error() {
        let (t, dest, stem) = ana_backup();
        set_safety(&dest, "elden-ring", &stem).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        match restore_latest(&dest, "elden-ring", &b, &[], now()) {
            BatchResult::Error { message } => {
                assert!(message.contains("só há versões de segurança"), "{message}")
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn batch_asks_for_a_folder_when_unresolved() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].template = "Q:/Jogos/Elden/ER0000.sl2".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        assert_eq!(
            restore_latest(&dest, "elden-ring", &b, &[], now()),
            BatchResult::NeedsFolder { missing: 1 }
        );
    }

    #[cfg(windows)]
    #[test]
    fn batch_locked_file_is_an_error() {
        use std::os::windows::fs::OpenOptionsExt;
        let (t, dest, _) = ana_backup();
        let b = ctx(t.path(), "Bruno", "222");
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"progresso do bruno").unwrap();
        let _game = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&target)
            .unwrap();
        assert!(matches!(
            restore_latest(&dest, "elden-ring", &b, &[], now() + Duration::hours(1)),
            BatchResult::Error { .. }
        ));
    }

    #[test]
    fn restoring_on_the_same_pc_keeps_normal_versions() {
        // O save do PC já é igual ao backup (ex.: a Steam Cloud devolveu antes).
        let (t, dest, stem) = ana_backup();
        let a = ctx(t.path(), "Ana", "111");
        let r = restore_latest(&dest, "elden-ring", &a, &[], now() + Duration::hours(1));
        assert_eq!(
            r,
            BatchResult::Restored {
                files: 1,
                safety: None
            }
        );
        let idx = LibraryIndex::load(&dest).unwrap();
        assert!(idx.games["elden-ring"].iter().all(|r| !r.safety));
        // De novo: continua restaurando a mesma versão (não vira "só há versões de segurança").
        let r2 = restore_latest(&dest, "elden-ring", &a, &[], now() + Duration::hours(2));
        assert!(matches!(r2, BatchResult::Restored { .. }), "{r2:?}");
        assert_eq!(
            latest_restorable(&LibraryIndex::load(&dest).unwrap().games["elden-ring"])
                .unwrap()
                .stem,
            stem
        );
    }

    #[test]
    fn batch_missing_game_is_an_error() {
        let (t, dest, _) = ana_backup();
        let b = ctx(t.path(), "Bruno", "222");
        assert!(matches!(
            restore_latest(&dest, "nao-existe", &b, &[], now()),
            BatchResult::Error { .. }
        ));
    }

    #[test]
    fn restores_on_a_new_pc() {
        let (t, dest, stem) = ana_backup();
        let b = ctx(t.path(), "Bruno", "222");
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert_eq!(plan.unresolved, 0);
        assert_eq!(plan.conflicts, 0);
        let rep = apply_restore(&plan, &dest, &b, &BTreeMap::new(), now()).unwrap();
        assert_eq!(rep.restored, 1);
        assert!(rep.safety_snapshot.is_none());
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        assert_eq!(fs::read(target).unwrap(), b"progresso da ana");
    }

    #[test]
    fn absolute_path_on_missing_drive_is_unresolved() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].template = "Q:/Jogos/Elden/ER0000.sl2".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert_eq!(plan.unresolved, 1);
        assert!(plan.items[0].target.is_none());
    }

    #[test]
    fn absolute_path_without_parent_is_unresolved() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        let phantom = t
            .path()
            .join("SteamLibrary/steamapps/common/Jogo/ER0000.sl2");
        meta.files[0].template = phantom.to_string_lossy().replace('\\', "/");
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert_eq!(
            plan.unresolved, 1,
            "pasta do jogo não existe neste PC: precisa perguntar"
        );
    }

    #[test]
    fn base_resolves_only_when_installed() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].template = "<base>/Saves/ER0000.sl2".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let without = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert_eq!(without.unresolved, 1);
        let base = t.path().join("Jogos/Elden");
        let vars = GameVars {
            base: Some(base.clone()),
            ..Default::default()
        };
        let with = plan_restore(&dest, "elden-ring", &stem, &b, &vars).unwrap();
        assert_eq!(with.unresolved, 0);
        assert_eq!(
            with.items[0].target.as_deref(),
            Some(base.join("Saves/ER0000.sl2").as_path())
        );
    }

    #[test]
    fn vars_come_from_the_game_installed_here() {
        use crate::stores::InstalledGame;
        let (_t, dest, stem) = ana_backup();
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.store_game_id = Some("1245620".into());
        let inst = vec![
            InstalledGame {
                name: "Outro".into(),
                store: Store::Steam,
                install_dir: PathBuf::from("E:/Outro"),
                store_game_id: Some("999".into()),
                store_user_id: None,
                store_root: None,
            },
            InstalledGame {
                name: "ELDEN RING".into(),
                store: Store::Steam,
                install_dir: PathBuf::from("E:/Steam/steamapps/common/ELDEN RING"),
                store_game_id: Some("1245620".into()),
                store_user_id: None,
                store_root: Some(PathBuf::from("C:/Steam")),
            },
        ];
        let v = vars_for(&meta, &inst);
        assert_eq!(
            v.base,
            Some(PathBuf::from("E:/Steam/steamapps/common/ELDEN RING"))
        );
        assert_eq!(v.root, Some(PathBuf::from("C:/Steam")));
        meta.store_game_id = None;
        assert_eq!(vars_for(&meta, &inst), GameVars::default());
    }

    fn plan_with_two_unresolved(t: &Path) -> RestorePlan {
        let item = |zip: &str| RestoreItem {
            zip_path: zip.into(),
            template: format!("Q:/{zip}"),
            target: None,
            exists: false,
            existing_modified: None,
        };
        let mut ok = item("pronto/c.sav");
        ok.target = Some(t.join("ja/c.sav"));
        RestorePlan {
            game_id: "x".into(),
            game_name: "X".into(),
            stem: "s".into(),
            items: vec![item("slot1/save.dat"), item("slot2/save.dat"), ok],
            unresolved: 2,
            conflicts: 0,
        }
    }

    #[test]
    fn overrides_check_folder_and_duplicates() {
        let t = tempfile::tempdir().unwrap();
        let plan = plan_with_two_unresolved(t.path());
        let folder = t.path().to_string_lossy().into_owned();
        // mesma pasta para os dois save.dat → iriam para o mesmo arquivo
        let dup = BTreeMap::from([
            ("slot1/save.dat".to_string(), folder.clone()),
            ("slot2/save.dat".to_string(), folder.clone()),
        ]);
        assert!(resolve_overrides(&plan, &dup).is_err());
        // pasta relativa ou vazia
        let rel = BTreeMap::from([("slot1/save.dat".to_string(), String::new())]);
        assert!(resolve_overrides(&plan, &rel).is_err());
        // item que já tem destino não aceita override
        let resolved = BTreeMap::from([("pronto/c.sav".to_string(), folder.clone())]);
        assert!(resolve_overrides(&plan, &resolved).unwrap().is_empty());
        // válido
        let one = BTreeMap::from([("slot1/save.dat".to_string(), folder.clone())]);
        let r = resolve_overrides(&plan, &one).unwrap();
        assert_eq!(r["slot1/save.dat"], t.path().join("save.dat"));
    }

    #[test]
    fn override_resolves_the_item() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].template = "Q:/Jogos/Elden/ER0000.sl2".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        let chosen = t.path().join("Escolhida/ER0000.sl2");
        let ov = BTreeMap::from([(plan.items[0].zip_path.clone(), chosen.clone())]);
        let rep = apply_restore(&plan, &dest, &b, &ov, now()).unwrap();
        assert_eq!(rep.restored, 1);
        assert_eq!(fs::read(chosen).unwrap(), b"progresso da ana");
    }

    #[test]
    fn conflict_creates_a_pinned_backup() {
        let (t, dest, stem) = ana_backup();
        let b = ctx(t.path(), "Bruno", "222");
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"progresso do bruno").unwrap();
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert_eq!(plan.conflicts, 1);
        assert!(plan.items[0].existing_modified.is_some());
        let rep = apply_restore(
            &plan,
            &dest,
            &b,
            &BTreeMap::new(),
            now() + Duration::hours(1),
        )
        .unwrap();
        let safety = rep.safety_snapshot.expect("backup de segurança");
        let idx = LibraryIndex::load(&dest).unwrap();
        let r = idx.games["elden-ring"]
            .iter()
            .find(|r| r.stem == safety.stem)
            .unwrap();
        assert!(r.pinned);
        assert!(r.safety, "marcada como versão de segurança");
        assert!(safety.safety);
        assert_eq!(fs::read(&target).unwrap(), b"progresso da ana");
        let meta = load_meta(&dest, "elden-ring", &safety.stem).unwrap();
        assert_eq!(meta.files.len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn file_in_use_restores_nothing() {
        use std::os::windows::fs::OpenOptionsExt;
        let (t, dest, stem) = ana_backup();
        let b = ctx(t.path(), "Bruno", "222");
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"progresso do bruno").unwrap();
        // O jogo aberto deixa ler, mas não escrever (FILE_SHARE_READ = 1).
        let _game = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&target)
            .unwrap();
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        let err = apply_restore(&plan, &dest, &b, &BTreeMap::new(), now()).unwrap_err();
        assert!(matches!(err, CoreError::FileLocked(_)), "{err:?}");
        drop(_game);
        assert_eq!(fs::read(&target).unwrap(), b"progresso do bruno");
        let idx = LibraryIndex::load(&dest).unwrap();
        assert_eq!(
            idx.games["elden-ring"].len(),
            1,
            "não deve criar versão de segurança à toa"
        );
    }

    #[test]
    fn zip_slip_is_rejected() {
        let (t, dest, stem) = ana_backup();
        let (zip_path, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut zw = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
        zw.start_file("../../evil.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"mal").unwrap();
        zw.finish().unwrap();
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].zip_path = "../../evil.txt".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let err = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap_err();
        assert!(matches!(err, CoreError::UnsafePath(_)), "{err:?}");
        assert!(!t.path().join("evil.txt").exists());
    }

    #[test]
    fn template_with_dot_dot_is_rejected() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].template = "<winAppData>/../../../Windows/x.dll".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let err = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap_err();
        assert!(matches!(err, CoreError::UnsafePath(_)), "{err:?}");
    }

    #[test]
    fn tampered_content_is_an_error() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].blake3 = "0".repeat(64);
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert!(apply_restore(&plan, &dest, &b, &BTreeMap::new(), now()).is_err());
        assert!(!b.app_data.join("EldenRing/222/ER0000.sl2").exists());
    }
}
