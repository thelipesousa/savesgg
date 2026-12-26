//! Monta a lista de destinos a partir do que foi detectado neste PC.

use std::path::{Path, PathBuf};

use super::domain::{
    CLOUD_FOLDER, Destination, DestinationKind, DriveInfo, SyncProvider, SyncRoot,
};
use crate::paths::norm;

/// O que é preciso saber de uma pasta para ela virar destino.
pub trait Folders {
    fn is_dir(&self, path: &Path) -> bool;
    /// Já tem backups do SavesGG?
    fn has_backup(&self, root: &Path) -> bool;
}

fn provider_label(p: SyncProvider) -> &'static str {
    match p {
        SyncProvider::OneDrive => "OneDrive",
        SyncProvider::GoogleDrive => "Google Drive",
        SyncProvider::Dropbox => "Dropbox",
    }
}

/// Destinos das contas de nuvem conectadas (`base` = `%LOCALAPPDATA%\SavesGG`).
pub fn from_cloud(
    folders: &dyn Folders,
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
                has_backup: folders.has_backup(&root),
                client_running: None,
                root,
                id,
            }
        })
        .collect()
}

/// Monta a lista de destinos a partir do que foi detectado (as pastas são olhadas por `folders`).
pub fn build(
    folders: &dyn Folders,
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
            available: folders.is_dir(&s.path),
            free_bytes: None,
            has_backup: folders.has_backup(&root),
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
            available: folders.is_dir(&d.root),
            free_bytes: d.free_bytes,
            has_backup: folders.has_backup(&d.root),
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
            available: folders.is_dir(c),
            free_bytes: None,
            has_backup: folders.has_backup(c),
            client_running: None,
            root: c.clone(),
        });
    }
    out
}
