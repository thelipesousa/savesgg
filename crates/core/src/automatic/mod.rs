//! Backup automático: o que copiar quando o prazo vence e a fila dos destinos fora do ar.
//! O agendamento fica em `watch`; aqui não há nada do Tauri.

pub mod application;
pub mod domain;
pub mod infrastructure;
pub mod locks;

use std::path::Path;

use chrono::{DateTime, Utc};

pub use domain::{AutoOutcome, all_backup_ids, can_copy, clear_protected, needs_dest_refresh};
pub use locks::DestLocks;

use crate::config::Config;
use crate::destinations::Destination;
use crate::scan::ScanData;
use application::{AutoBackup, BackupStore};
use infrastructure::DiskBackupStore;

fn disk(pending_base: &Path) -> DiskBackupStore {
    DiskBackupStore {
        pending_base: pending_base.to_path_buf(),
    }
}

/// Executa os backups automáticos vencidos.
pub fn execute_due(
    ids: &[String],
    scan: &ScanData,
    cfg: &Config,
    dests: &[Destination],
    pending_base: &Path,
    locks: &DestLocks,
    now: DateTime<Utc>,
) -> Vec<AutoOutcome> {
    let store = disk(pending_base);
    AutoBackup {
        store: &store,
        cfg,
        dests,
        locks,
    }
    .execute_due(ids, scan, now)
}

/// Envia os pendentes dos destinos automáticos que estão disponíveis. Devolve quantas versões.
pub fn flush_all(
    cfg: &Config,
    dests: &[Destination],
    pending_base: &Path,
    locks: &DestLocks,
) -> usize {
    let store = disk(pending_base);
    AutoBackup {
        store: &store,
        cfg,
        dests,
        locks,
    }
    .flush_all()
}

/// Total de versões esperando na fila (todos os destinos automáticos).
pub fn total_pending(cfg: &Config, pending_base: &Path) -> usize {
    let store = disk(pending_base);
    cfg.auto_destinations
        .iter()
        .map(|id| store.queued(id))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::destinations::build_destinations;
    use crate::manifest::{CloudFlags, Store};
    use crate::paths::PathContext;
    use crate::pending::pending_count;
    use crate::scan::{DetectedGame, ScanResult, Source};
    use std::fs;

    struct Fixture {
        t: tempfile::TempDir,
        scan: ScanData,
    }

    fn fixture() -> Fixture {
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
        let save = ctx.app_data.join("Jogo");
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("a.sav"), b"slot").unwrap();
        let game = DetectedGame {
            id: "jogo".into(),
            name: "Jogo".into(),
            store: Store::NoStore,
            save_roots: vec![save.clone()],
            files: vec![save.join("a.sav")],
            total_bytes: 4,
            cloud: CloudFlags::default(),
            source: Source::Manifest,
            exe_hint: None,
            base: None,
            root: None,
            store_game_id: None,
            patterns: vec![save.to_string_lossy().replace('\\', "/")],
            steam_app_id: None,
            last_modified: None,
        };
        let scan = ScanData {
            result: ScanResult {
                games: vec![game],
                over_limit: vec![],
            },
            ctx,
        };
        Fixture { t, scan }
    }

    fn cfg_with(ids: Vec<String>) -> Config {
        Config {
            auto_destinations: ids,
            ..Default::default()
        }
    }

    fn folder(p: &Path) -> Vec<crate::destinations::Destination> {
        build_destinations(&[], &[], &[p.to_path_buf()])
    }

    #[test]
    fn execute_due_copies_to_automatic_destinations() {
        let f = fixture();
        let dest = f.t.path().join("Destino");
        fs::create_dir_all(&dest).unwrap();
        let dests = folder(&dest);
        let cfg = cfg_with(vec![dests[0].id.clone()]);
        let out = execute_due(
            &["jogo".into()],
            &f.scan,
            &cfg,
            &dests,
            &f.t.path().join("pend"),
            &DestLocks::default(),
            Utc::now(),
        );
        assert!(matches!(&out[..], [AutoOutcome::Copied { .. }]), "{out:?}");
        assert_eq!(
            crate::backup::LibraryIndex::load(&dest).unwrap().games["jogo"].len(),
            1
        );
    }

    #[test]
    fn missing_destination_goes_to_the_queue() {
        let f = fixture();
        let dest = f.t.path().join("Pendrive");
        let dests = folder(&dest); // a pasta não existe: indisponível
        let cfg = cfg_with(vec![dests[0].id.clone()]);
        let base = f.t.path().join("pend");
        let locks = DestLocks::default();
        let out = execute_due(
            &["jogo".into()],
            &f.scan,
            &cfg,
            &dests,
            &base,
            &locks,
            Utc::now(),
        );
        assert!(matches!(&out[..], [AutoOutcome::Queued { .. }]), "{out:?}");
        let pr = crate::pending::pending_root(&base, &dests[0].id);
        assert_eq!(pending_count(&pr), 1);
        // o destino volta
        fs::create_dir_all(&dest).unwrap();
        let dests = folder(&dest);
        assert_eq!(flush_all(&cfg, &dests, &base, &locks), 1);
        assert_eq!(pending_count(&pr), 0);
    }

    #[test]
    fn automatic_backup_sees_new_and_deleted_saves() {
        let f = fixture();
        let save_dir = f.scan.result.games[0].save_roots[0].clone();
        fs::remove_file(save_dir.join("a.sav")).unwrap();
        fs::write(save_dir.join("b.sav"), b"novo").unwrap();
        let dest = f.t.path().join("Destino");
        fs::create_dir_all(&dest).unwrap();
        let dests = folder(&dest);
        let cfg = cfg_with(vec![dests[0].id.clone()]);
        let out = execute_due(
            &["jogo".into()],
            &f.scan,
            &cfg,
            &dests,
            &f.t.path().join("p"),
            &DestLocks::default(),
            Utc::now(),
        );
        assert!(matches!(&out[..], [AutoOutcome::Copied { .. }]), "{out:?}");
        let idx = crate::backup::LibraryIndex::load(&dest).unwrap();
        let stem = &idx.games["jogo"][0].stem;
        let meta = crate::backup::load_meta(&dest, "jogo", stem).unwrap();
        assert!(
            meta.files.iter().any(|e| e.template.ends_with("b.sav")),
            "{:?}",
            meta.files
        );
        assert!(!meta.files.iter().any(|e| e.template.ends_with("a.sav")));
    }

    #[test]
    fn source_error_is_not_queued() {
        let mut f = fixture();
        f.scan.result.games[0].patterns.clear(); // sem padrões: usa a lista antiga
        fs::remove_file(&f.scan.result.games[0].files[0]).unwrap();
        let dest = f.t.path().join("Destino");
        fs::create_dir_all(&dest).unwrap();
        let dests = folder(&dest);
        let cfg = cfg_with(vec![dests[0].id.clone()]);
        let base = f.t.path().join("p");
        let out = execute_due(
            &["jogo".into()],
            &f.scan,
            &cfg,
            &dests,
            &base,
            &DestLocks::default(),
            Utc::now(),
        );
        assert!(
            matches!(&out[..], [AutoOutcome::Failed { retry: true, .. }]),
            "{out:?}"
        );
        assert_eq!(
            pending_count(&crate::pending::pending_root(&base, &dests[0].id)),
            0
        );
    }

    #[test]
    fn destinations_are_refreshed_only_when_needed() {
        assert!(needs_dest_refresh(None, 0b100, 0, 0, false), "primeira vez");
        assert!(!needs_dest_refresh(Some(0b100), 0b100, 10, 15, false));
        assert!(
            needs_dest_refresh(Some(0b100), 0b110, 10, 15, false),
            "disco novo"
        );
        assert!(
            needs_dest_refresh(Some(0b100), 0b100, 10, 70, false),
            "a cada 60 s"
        );
        assert!(
            needs_dest_refresh(Some(0b100), 0b100, 10, 15, true),
            "config mudou"
        );
    }

    #[test]
    fn copy_off_the_pc_removes_the_risk() {
        let t = tempfile::tempdir().unwrap();
        let mut at_risk: std::collections::BTreeSet<String> = ["a".into(), "b".into()].into();
        let local = folder(t.path());
        let pen = build_destinations(
            &[],
            &[crate::destinations::DriveInfo {
                root: t.path().to_path_buf(),
                label: "PEN".into(),
                serial: 7,
                free_bytes: None,
            }],
            &[],
        );
        let all: Vec<_> = local.iter().chain(&pen).cloned().collect();
        let out = vec![
            AutoOutcome::Copied {
                game_id: "a".into(),
                destination_id: local[0].id.clone(),
            },
            AutoOutcome::Copied {
                game_id: "b".into(),
                destination_id: pen[0].id.clone(),
            },
        ];
        clear_protected(&mut at_risk, &out, &all);
        assert_eq!(
            at_risk,
            ["a".to_string()].into(),
            "pasta local não protege; pendrive sim"
        );
    }

    #[test]
    fn no_automatic_destination_does_nothing() {
        let f = fixture();
        let out = execute_due(
            &["jogo".into()],
            &f.scan,
            &cfg_with(vec![]),
            &[],
            &f.t.path().join("p"),
            &DestLocks::default(),
            Utc::now(),
        );
        assert!(out.is_empty());
    }

    #[test]
    fn unconfirmed_suggestion_is_left_out() {
        let mut f = fixture();
        f.scan.result.games[0].source = Source::Heuristic;
        let dest = f.t.path().join("Destino");
        fs::create_dir_all(&dest).unwrap();
        let dests = folder(&dest);
        let mut cfg = cfg_with(vec![dests[0].id.clone()]);
        let out = execute_due(
            &["jogo".into()],
            &f.scan,
            &cfg,
            &dests,
            &f.t.path().join("p"),
            &DestLocks::default(),
            Utc::now(),
        );
        assert!(out.is_empty(), "{out:?}");
        cfg.confirmed_games.push("jogo".into());
        let out = execute_due(
            &["jogo".into()],
            &f.scan,
            &cfg,
            &dests,
            &f.t.path().join("p"),
            &DestLocks::default(),
            Utc::now(),
        );
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn lock_per_destination_serializes() {
        // Dois jogos com backup ao mesmo tempo no mesmo destino: sem trava, um
        // gravaria o índice por cima do outro e uma versão sumiria da lista.
        let mut f = fixture();
        let mut g2 = f.scan.result.games[0].clone();
        g2.id = "jogo2".into();
        let save2 = f.t.path().join("Saves2");
        fs::create_dir_all(&save2).unwrap();
        fs::write(save2.join("b.sav"), b"outro").unwrap();
        g2.save_roots = vec![save2.clone()];
        g2.files = vec![save2.join("b.sav")];
        f.scan.result.games.push(g2);
        let dest = f.t.path().join("Destino");
        fs::create_dir_all(&dest).unwrap();
        let dests = folder(&dest);
        let cfg = cfg_with(vec![dests[0].id.clone()]);
        let locks = std::sync::Arc::new(DestLocks::default());
        let scan = std::sync::Arc::new(f.scan);
        let base = f.t.path().join("p");
        for round in 0..5i64 {
            for g in &scan.result.games {
                fs::write(&g.files[0], format!("rodada {round}")).unwrap();
            }
            let hs: Vec<_> = ["jogo", "jogo2"]
                .into_iter()
                .map(|id| {
                    let (locks, scan, cfg, dests, base) = (
                        locks.clone(),
                        scan.clone(),
                        cfg.clone(),
                        dests.clone(),
                        base.clone(),
                    );
                    std::thread::spawn(move || {
                        execute_due(
                            &[id.to_string()],
                            &scan,
                            &cfg,
                            &dests,
                            &base,
                            &locks,
                            Utc::now() + chrono::Duration::seconds(round),
                        )
                    })
                })
                .collect();
            for h in hs {
                h.join().unwrap();
            }
        }
        let idx = crate::backup::LibraryIndex::load(&dest).unwrap();
        let raw: crate::backup::LibraryIndex = serde_json::from_str(
            &fs::read_to_string(dest.join("SavesGG/biblioteca.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(idx.games["jogo"].len(), 5);
        assert_eq!(idx.games["jogo2"].len(), 5);
        assert_eq!(
            raw, idx,
            "o arquivo do índice não pode ter perdido entradas"
        );
    }

    #[test]
    fn copy_everything_skips_ignored_and_unconfirmed_games() {
        let mut f = fixture();
        let mut ignored = f.scan.result.games[0].clone();
        ignored.id = "ignorado".into();
        let mut large = ignored.clone();
        large.id = "grande".into();
        f.scan.result.games.push(ignored);
        f.scan.result.over_limit.push(large);
        let mut cfg = Config {
            ignored_games: vec!["ignorado".into()],
            ..Default::default()
        };
        assert_eq!(all_backup_ids(&f.scan, &cfg), ["jogo"]);
        cfg.confirmed_games.push("grande".into());
        assert_eq!(all_backup_ids(&f.scan, &cfg), ["jogo", "grande"]);
    }
}
