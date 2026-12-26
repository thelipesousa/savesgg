//! Destinos de backup: pastas sincronizadas, discos externos e pastas escolhidas.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::backup::backup_root;
use crate::paths::norm;
use crate::sync_folders::{SyncProvider, SyncRoot};

/// Subpasta criada dentro das pastas sincronizadas.
pub const CLOUD_FOLDER: &str = "SavesGG Backups";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "tipo", content = "provedor", rename_all = "snake_case")]
pub enum DestinationKind {
    #[serde(rename = "pasta_sincronizada")]
    SyncedFolder(SyncProvider),
    #[serde(rename = "disco_removivel")]
    RemovableDrive,
    #[serde(rename = "pasta_local")]
    LocalFolder,
    /// Conta de nuvem conectada pelo app; a `root` é a pasta local de preparação.
    #[serde(rename = "nuvem")]
    Cloud(crate::cloud::CloudProvider),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Destination {
    /// Estável entre execuções (discos usam o número de série do volume, não a letra).
    pub id: String,
    pub label: String,
    pub kind: DestinationKind,
    pub root: PathBuf,
    pub available: bool,
    pub free_bytes: Option<u64>,
    pub has_backup: bool,
    /// Só pastas sincronizadas: o app da nuvem está aberto (sem ele nada sobe).
    #[serde(rename = "cliente_ativo")]
    pub client_running: Option<bool>,
}

/// Um disco externo plugado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveInfo {
    pub root: PathBuf,
    pub label: String,
    pub serial: u32,
    pub free_bytes: Option<u64>,
}

fn has_backup(root: &Path) -> bool {
    backup_root(root).join("biblioteca.json").is_file()
}

fn provider_label(p: SyncProvider) -> &'static str {
    match p {
        SyncProvider::OneDrive => "OneDrive",
        SyncProvider::GoogleDrive => "Google Drive",
        SyncProvider::Dropbox => "Dropbox",
    }
}

/// Raiz de destino (pasta que contém `SavesGGiblioteca.json`) a partir de uma pasta
/// escolhida pelo usuário: a própria raiz, a pasta `SavesGG` (ou a antiga `SaveGuard`)
/// ou a raiz da nuvem que tem `SavesGG Backups`. Migra o nome antigo antes de olhar.
pub fn resolve_backup_folder(picked: &Path) -> Option<PathBuf> {
    let mut candidates = vec![picked.to_path_buf()];
    let name = picked
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase());
    let is_app_folder = name.as_deref().is_some_and(|n| {
        n == crate::backup::library_folder_name().to_lowercase()
            || n == crate::legacy::OLD_FOLDER.to_lowercase()
    });
    if is_app_folder && let Some(parent) = picked.parent() {
        candidates.push(parent.to_path_buf());
    }
    candidates.push(picked.join(CLOUD_FOLDER));
    candidates.into_iter().find(|c| {
        crate::legacy::migrate_destination(c);
        has_backup(c)
    })
}

/// Nome do processo do app oficial de cada nuvem.
fn client_process(p: SyncProvider) -> &'static str {
    match p {
        SyncProvider::OneDrive => "onedrive.exe",
        SyncProvider::GoogleDrive => "googledrivefs.exe",
        SyncProvider::Dropbox => "dropbox.exe",
    }
}

/// O app da nuvem está entre os processos abertos (sem diferenciar maiúsculas)?
pub fn is_client_running(provider: SyncProvider, processes: &[String]) -> bool {
    let target = client_process(provider);
    processes.iter().any(|p| p.eq_ignore_ascii_case(target))
}

/// Preenche `client_running` das pastas sincronizadas a partir dos processos abertos.
pub fn mark_running_clients(dests: &mut [Destination], processes: &[String]) {
    for d in dests {
        if let DestinationKind::SyncedFolder(p) = d.kind {
            d.client_running = Some(is_client_running(p, processes));
        }
    }
}

/// Destinos das contas de nuvem conectadas (`base` = `%LOCALAPPDATA%\SavesGG`).
pub fn cloud_destinations(
    accounts: &[crate::cloud::CloudAccount],
    base: &Path,
) -> Vec<Destination> {
    accounts
        .iter()
        .map(|c| {
            let id = c.destination_id();
            let root = crate::cloud::staging_folder(base, &id);
            Destination {
                label: format!("{} ({})", c.provider.name(), c.email),
                kind: DestinationKind::Cloud(c.provider),
                available: true,
                free_bytes: None,
                has_backup: has_backup(&root),
                client_running: None,
                root,
                id,
            }
        })
        .collect()
}

/// Monta a lista de destinos a partir do que foi detectado (função pura, testável).
pub fn build_destinations(
    sync: &[SyncRoot],
    drives: &[DriveInfo],
    custom: &[PathBuf],
) -> Vec<Destination> {
    let mut out = Vec::new();
    for s in sync {
        let base = provider_label(s.provider);
        // "OneDrive - Empresa" → "OneDrive (Empresa)"; a pasta pessoal fica só "OneDrive".
        let folder = s
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let label = match folder.split_once(" - ") {
            Some((_, company)) => format!("{base} ({company})"),
            None => base.to_string(),
        };
        let root = s.path.join(CLOUD_FOLDER);
        out.push(Destination {
            id: format!("sync:{}", norm(&s.path).to_lowercase()),
            label,
            kind: DestinationKind::SyncedFolder(s.provider),
            available: s.path.is_dir(),
            free_bytes: None,
            has_backup: has_backup(&root),
            client_running: None,
            root,
        });
    }
    for d in drives {
        let letter = norm(&d.root);
        let name = if d.label.is_empty() {
            "Disco externo".to_string()
        } else {
            d.label.clone()
        };
        out.push(Destination {
            id: format!("disco:{:08x}", d.serial),
            label: format!("{name} ({letter})"),
            kind: DestinationKind::RemovableDrive,
            available: d.root.is_dir(),
            free_bytes: d.free_bytes,
            has_backup: has_backup(&d.root),
            client_running: None,
            root: d.root.clone(),
        });
    }
    for c in custom {
        out.push(Destination {
            id: format!("pasta:{}", norm(c).to_lowercase()),
            label: c
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| norm(c)),
            kind: DestinationKind::LocalFolder,
            available: c.is_dir(),
            free_bytes: None,
            has_backup: has_backup(c),
            client_running: None,
            root: c.clone(),
        });
    }
    out
}

/// Conta como "cópia fora do PC" para a prioridade? Pasta local (mesmo que em outra
/// partição) não protege contra formatação ou disco queimado.
pub fn counts_as_off_pc(d: &Destination) -> bool {
    !matches!(d.kind, DestinationKind::LocalFolder)
}

/// Destinos do backup automático, separados entre os que estão disponíveis agora e
/// os que estão fora (desplugados ou que sumiram) — esses recebem backup na fila.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoTargets {
    pub available: Vec<Destination>,
    pub unavailable: Vec<String>,
}

pub fn auto_targets(cfg: &crate::config::Config, all: &[Destination]) -> AutoTargets {
    let mut t = AutoTargets {
        available: Vec::new(),
        unavailable: Vec::new(),
    };
    for id in &cfg.auto_destinations {
        match all.iter().find(|d| &d.id == id && d.available) {
            Some(d) => t.available.push(d.clone()),
            None => t.unavailable.push(id.clone()),
        }
    }
    t
}

/// Bits das letras de unidade presentes (muda quando um disco entra ou sai).
/// Consulta barata, feita a cada volta do motor no lugar da lista completa.
#[cfg(windows)]
pub fn drive_mask() -> u32 {
    // SAFETY: GetLogicalDrives não recebe ponteiros.
    unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() }
}

#[cfg(not(windows))]
pub fn drive_mask() -> u32 {
    0
}

/// Todos os destinos deste PC: pastas sincronizadas, discos externos e pastas da configuração.
#[cfg(windows)]
pub fn list_destinations(cfg: &crate::config::Config) -> Vec<Destination> {
    let sync = crate::sync_folders::detect_sync_roots();
    let drives = win::external_drives();
    // Backups do 0.1.0 (SaveGuard) passam para o nome novo antes de procurar.
    for s in &sync {
        crate::legacy::migrate_synced_folder(&s.path);
    }
    for d in drives.iter().map(|d| &d.root).chain(&cfg.custom_folders) {
        crate::legacy::migrate_destination(d);
    }
    let mut out = build_destinations(&sync, &drives, &cfg.custom_folders);
    out.extend(cloud_destinations(
        &cfg.cloud_accounts,
        &crate::pastas::Pastas::atual().local,
    ));
    out
}

#[cfg(windows)]
mod win {
    use std::path::PathBuf;

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        BusTypeUsb, CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW,
        GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
        STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
    };

    use super::DriveInfo;

    /// Valores de `GetDriveTypeW` (WinBase.h).
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Disco fixo ligado por USB (HD externo).
    fn is_usb(letter: char) -> bool {
        let path = wide(&format!("\\\\.\\{letter}:"));
        // SAFETY: chamadas Win32 com buffers locais de tamanho correto; o handle é fechado.
        unsafe {
            let h = CreateFileW(
                path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if h == INVALID_HANDLE_VALUE {
                return false;
            }
            let query = STORAGE_PROPERTY_QUERY {
                PropertyId: StorageDeviceProperty,
                QueryType: PropertyStandardQuery,
                AdditionalParameters: [0],
            };
            let mut buf = [0u8; 1024];
            let mut ret = 0u32;
            let ok = DeviceIoControl(
                h,
                IOCTL_STORAGE_QUERY_PROPERTY,
                &query as *const _ as *const _,
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                buf.as_mut_ptr() as *mut _,
                buf.len() as u32,
                &mut ret,
                std::ptr::null_mut(),
            );
            CloseHandle(h);
            if ok == 0 || (ret as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
                return false;
            }
            let desc = std::ptr::read_unaligned(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR);
            desc.BusType == BusTypeUsb
        }
    }

    /// Pendrives e HDs externos plugados agora (nunca o disco do sistema).
    pub fn external_drives() -> Vec<DriveInfo> {
        let system = std::env::var("SystemDrive")
            .ok()
            .and_then(|s| s.chars().next())
            .unwrap_or('C')
            .to_ascii_uppercase();
        // SAFETY: GetLogicalDrives não recebe ponteiros.
        let mask = unsafe { GetLogicalDrives() };
        let mut out = Vec::new();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            if letter == system {
                continue;
            }
            let root = format!("{letter}:\\");
            let w = wide(&root);
            // SAFETY: `w` é uma string UTF-16 terminada em zero.
            let kind = unsafe { GetDriveTypeW(w.as_ptr()) };
            let external = kind == DRIVE_REMOVABLE || (kind == DRIVE_FIXED && is_usb(letter));
            if !external {
                continue;
            }
            let mut name = [0u16; 261];
            let mut serial = 0u32;
            let mut free = 0u64;
            // SAFETY: buffers locais com os tamanhos informados.
            let (has_vol, has_free) = unsafe {
                let v = GetVolumeInformationW(
                    w.as_ptr(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                    &mut serial,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                );
                let f = GetDiskFreeSpaceExW(
                    w.as_ptr(),
                    &mut free,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                (v != 0, f != 0)
            };
            if !has_vol {
                continue; // leitor de cartão vazio etc.
            }
            let len = name.iter().position(|&c| c == 0).unwrap_or(0);
            out.push(DriveInfo {
                root: PathBuf::from(&root),
                label: String::from_utf16_lossy(&name[..len]),
                serial,
                free_bytes: has_free.then_some(free),
            });
        }
        out
    }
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
            serde_json::json!({"tipo": "nuvem", "provedor": "gdrive"})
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
