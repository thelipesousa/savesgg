//! Destinos de backup: pastas sincronizadas, discos externos, pastas escolhidas e contas
//! de nuvem.
//!
//! `domain` diz o que é um destino, `application` monta a lista e `infrastructure` olha
//! os discos, as pastas e o registro do Windows.

pub mod application;
pub mod domain;
pub mod infrastructure;

use std::path::{Path, PathBuf};

pub use domain::{
    AutoTargets, CLOUD_FOLDER, Destination, DestinationKind, DriveInfo, SyncProvider, SyncRoot,
    auto_targets, counts_as_off_pc, is_client_running, mark_running_clients,
};
pub use infrastructure::drives::drive_mask;
use infrastructure::folders::FsFolders;
pub use infrastructure::folders::resolve_backup_folder;
use infrastructure::{drives, legacy, sync_folders};

/// Monta a lista de destinos a partir do que foi detectado.
pub fn build_destinations(
    sync: &[SyncRoot],
    drives: &[DriveInfo],
    custom: &[PathBuf],
) -> Vec<Destination> {
    application::build(&FsFolders, sync, drives, custom)
}

/// Destinos das contas de nuvem conectadas (`base` = `%LOCALAPPDATA%\SavesGG`).
pub fn cloud_destinations(
    accounts: &[crate::cloud::CloudAccount],
    base: &Path,
) -> Vec<Destination> {
    application::from_cloud(&FsFolders, accounts, base)
}

/// Todos os destinos deste PC: pastas sincronizadas, discos externos e pastas da configuração.
#[cfg(windows)]
pub fn list_destinations(cfg: &crate::config::Config) -> Vec<Destination> {
    let sync = sync_folders::detect_sync_roots();
    let drives = drives::external_drives();
    // Backups do 0.1.0 (SaveGuard) passam para o nome novo antes de procurar.
    for s in &sync {
        legacy::migrate_synced_folder(&s.path);
    }
    for d in drives.iter().map(|d| &d.root).chain(&cfg.custom_folders) {
        legacy::migrate_destination(d);
    }
    let mut out = build_destinations(&sync, &drives, &cfg.custom_folders);
    out.extend(cloud_destinations(
        &cfg.cloud_accounts,
        &crate::app_folders::AppFolders::current().local,
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_index(dir: &std::path::Path) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("biblioteca.json"), "{}").unwrap();
    }

    #[test]
    fn folder_with_savesgg_inside() {
        let t = tempfile::tempdir().unwrap();
        write_index(&t.path().join("SavesGG"));
        assert_eq!(
            resolve_backup_folder(t.path()),
            Some(t.path().to_path_buf())
        );
    }

    #[test]
    fn picking_the_savesgg_folder_itself() {
        let t = tempfile::tempdir().unwrap();
        write_index(&t.path().join("SavesGG"));
        assert_eq!(
            resolve_backup_folder(&t.path().join("SavesGG")),
            Some(t.path().to_path_buf())
        );
    }

    #[test]
    fn picking_savesgg_backups() {
        let t = tempfile::tempdir().unwrap();
        let b = t.path().join("SavesGG Backups");
        write_index(&b.join("SavesGG"));
        assert_eq!(resolve_backup_folder(&b), Some(b.clone()));
        // escolher a raiz da nuvem também acha a subpasta
        assert_eq!(resolve_backup_folder(t.path()), Some(b));
    }

    #[test]
    fn old_saveguard_folder_is_migrated() {
        let t = tempfile::tempdir().unwrap();
        write_index(&t.path().join("SaveGuard"));
        assert_eq!(
            resolve_backup_folder(t.path()),
            Some(t.path().to_path_buf())
        );
        assert!(t.path().join("SavesGG/biblioteca.json").is_file());
    }

    #[test]
    fn folder_without_backup() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(resolve_backup_folder(t.path()), None);
    }
    use crate::sync_folders::{SyncProvider, SyncRoot};
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn cloud_account_becomes_a_destination() {
        use crate::cloud::{CloudAccount, CloudProvider, staging_folder};
        let t = tempfile::tempdir().unwrap();
        let account = CloudAccount {
            provider: CloudProvider::Gdrive,
            id: "abc".into(),
            email: "ana@gmail.com".into(),
            name: "Ana".into(),
        };
        let d = cloud_destinations(std::slice::from_ref(&account), t.path());
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].id, "nuvem:gdrive:abc");
        assert_eq!(d[0].label, "Google Drive (ana@gmail.com)");
        assert_eq!(d[0].kind, DestinationKind::Cloud(CloudProvider::Gdrive));
        assert_eq!(d[0].root, staging_folder(t.path(), "nuvem:gdrive:abc"));
        assert!(d[0].available);
        assert!(!d[0].has_backup);
        assert!(counts_as_off_pc(&d[0]));
    }

    #[test]
    fn cloud_destination_json() {
        let v = serde_json::to_value(DestinationKind::Cloud(crate::cloud::CloudProvider::Gdrive))
            .unwrap();
        assert_eq!(
            v,
            serde_json::json!({"type": "cloud", "provider": "gdrive"})
        );
    }

    #[test]
    fn running_client_is_recognized() {
        let p = vec!["explorer.exe".to_string(), "onedrive.exe".to_string()];
        assert!(is_client_running(SyncProvider::OneDrive, &p));
        assert!(!is_client_running(SyncProvider::Dropbox, &p));
        assert!(!is_client_running(SyncProvider::OneDrive, &[]));
        assert!(is_client_running(
            SyncProvider::GoogleDrive,
            &["GoogleDriveFS.exe".to_string()]
        ));
    }

    #[test]
    fn synced_destination_knows_if_client_runs() {
        let t = tempfile::tempdir().unwrap();
        let od = t.path().join("OneDrive");
        fs::create_dir_all(&od).unwrap();
        let sync = [SyncRoot {
            provider: SyncProvider::OneDrive,
            path: od,
        }];
        let drives = [DriveInfo {
            root: t.path().to_path_buf(),
            label: "PEN".into(),
            serial: 1,
            free_bytes: None,
        }];
        let mut d = build_destinations(&sync, &drives, &[]);
        mark_running_clients(&mut d, &[]);
        assert_eq!(d[0].client_running, Some(false));
        assert_eq!(d[1].client_running, None);
        mark_running_clients(&mut d, &["OneDrive.exe".to_string()]);
        assert_eq!(d[0].client_running, Some(true));
    }

    #[test]
    fn synced_folder_becomes_a_destination() {
        let t = tempfile::tempdir().unwrap();
        let od = t.path().join("OneDrive");
        fs::create_dir_all(&od).unwrap();
        let sync = [SyncRoot {
            provider: SyncProvider::OneDrive,
            path: od.clone(),
        }];
        let d = build_destinations(&sync, &[], &[]);
        assert_eq!(d.len(), 1);
        assert_eq!(
            d[0].kind,
            DestinationKind::SyncedFolder(SyncProvider::OneDrive)
        );
        assert_eq!(d[0].root, od.join("SavesGG Backups"));
        assert_eq!(d[0].label, "OneDrive");
        assert!(d[0].available);
        assert!(!d[0].has_backup);
        assert!(d[0].id.starts_with("sync:"));
    }

    #[test]
    fn company_onedrive_label() {
        let t = tempfile::tempdir().unwrap();
        let company = t.path().join("OneDrive - Faculdade X");
        let personal = t.path().join("OneDrive");
        let sync = [
            SyncRoot {
                provider: SyncProvider::OneDrive,
                path: company,
            },
            SyncRoot {
                provider: SyncProvider::OneDrive,
                path: personal,
            },
        ];
        let labels: Vec<_> = build_destinations(&sync, &[], &[])
            .into_iter()
            .map(|d| d.label)
            .collect();
        assert_eq!(labels, ["OneDrive (Faculdade X)", "OneDrive"]);
    }

    #[test]
    fn removable_drive_uses_serial_in_id() {
        let t = tempfile::tempdir().unwrap();
        let drives = [DriveInfo {
            root: t.path().to_path_buf(),
            label: "PENDRIVE".into(),
            serial: 0xABCD_1234,
            free_bytes: Some(1_000),
        }];
        let d = build_destinations(&[], &drives, &[]);
        assert_eq!(d[0].id, "disco:abcd1234");
        assert_eq!(d[0].kind, DestinationKind::RemovableDrive);
        assert_eq!(d[0].free_bytes, Some(1_000));
        assert!(d[0].label.contains("PENDRIVE"));
    }

    #[test]
    fn custom_folder_marks_has_backup() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("SavesGG")).unwrap();
        fs::write(t.path().join("SavesGG/biblioteca.json"), "{}").unwrap();
        let d = build_destinations(&[], &[], &[t.path().to_path_buf()]);
        assert_eq!(d[0].kind, DestinationKind::LocalFolder);
        assert!(d[0].has_backup);
        assert!(d[0].available);
    }

    #[test]
    fn only_cloud_and_external_drives_are_off_pc() {
        let t = tempfile::tempdir().unwrap();
        let sync = [SyncRoot {
            provider: SyncProvider::Dropbox,
            path: t.path().to_path_buf(),
        }];
        let drives = [DriveInfo {
            root: t.path().to_path_buf(),
            label: "HD".into(),
            serial: 1,
            free_bytes: None,
        }];
        let d = build_destinations(&sync, &drives, &[t.path().to_path_buf()]);
        let off_pc: Vec<bool> = d.iter().map(counts_as_off_pc).collect();
        assert_eq!(off_pc, [true, true, false]);
    }

    #[test]
    fn targets_split_by_availability() {
        let t = tempfile::tempdir().unwrap();
        let sync = [SyncRoot {
            provider: SyncProvider::OneDrive,
            path: t.path().to_path_buf(),
        }];
        let drives = [DriveInfo {
            root: PathBuf::from("Z:/sumiu"),
            label: "PEN".into(),
            serial: 1,
            free_bytes: None,
        }];
        let all = build_destinations(&sync, &drives, &[]);
        let sync_id = all[0].id.clone();
        let cfg = crate::config::Config {
            auto_destinations: vec![sync_id.clone(), "disco:00000001".into(), "pasta:x".into()],
            ..Default::default()
        };
        let a = auto_targets(&cfg, &all);
        assert_eq!(
            a.available.iter().map(|d| d.id.clone()).collect::<Vec<_>>(),
            vec![sync_id]
        );
        assert_eq!(
            a.unavailable,
            vec!["disco:00000001".to_string(), "pasta:x".to_string()]
        );
    }

    #[test]
    fn no_automatic_destinations_is_empty() {
        let a = auto_targets(&crate::config::Config::default(), &[]);
        assert!(a.available.is_empty() && a.unavailable.is_empty());
    }

    #[test]
    fn missing_custom_folder_is_unavailable() {
        let d = build_destinations(&[], &[], &[PathBuf::from("Z:/sumiu")]);
        assert!(!d[0].available);
    }

    #[test]
    fn folder_id_ignores_case() {
        let a = build_destinations(&[], &[], &[PathBuf::from(r"D:\Backups")]);
        let b = build_destinations(&[], &[], &[PathBuf::from("d:/backups")]);
        assert_eq!(a[0].id, b[0].id);
    }
}

#[cfg(all(test, windows))]
mod real_pc {
    /// `cargo test -- --ignored destinos_reais --nocapture`
    #[test]
    #[ignore]
    fn real_destinations() {
        for d in super::list_destinations(&crate::config::Config::default()) {
            eprintln!(
                "{} | {} | {:?} | disponível={} | backup={}",
                d.id, d.label, d.kind, d.available, d.has_backup
            );
        }
    }
}
