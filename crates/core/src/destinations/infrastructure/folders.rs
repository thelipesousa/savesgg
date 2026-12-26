//! Olha as pastas no disco e acha a raiz de um backup escolhido pelo usuário.

use std::path::{Path, PathBuf};

use super::legacy;
use crate::backup::{backup_root, library_folder_name};
use crate::destinations::application::Folders;
use crate::destinations::domain::CLOUD_FOLDER;

pub struct FsFolders;

impl Folders for FsFolders {
    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn has_backup(&self, root: &Path) -> bool {
        has_backup(root)
    }
}

fn has_backup(root: &Path) -> bool {
    backup_root(root).join("biblioteca.json").is_file()
}

/// Raiz de destino (pasta que contém `SavesGG\biblioteca.json`) a partir de uma pasta
/// escolhida pelo usuário: a própria raiz, a pasta `SavesGG` (ou a antiga `SaveGuard`)
/// ou a raiz da nuvem que tem `SavesGG Backups`. Migra o nome antigo antes de olhar.
pub fn resolve_backup_folder(picked: &Path) -> Option<PathBuf> {
    let mut candidates = vec![picked.to_path_buf()];
    let name = picked
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase());
    let is_app_folder = name.as_deref().is_some_and(|n| {
        n == library_folder_name().to_lowercase() || n == legacy::OLD_FOLDER.to_lowercase()
    });
    if is_app_folder && let Some(parent) = picked.parent() {
        candidates.push(parent.to_path_buf());
    }
    candidates.push(picked.join(CLOUD_FOLDER));
    candidates.into_iter().find(|c| {
        legacy::migrate_destination(c);
        has_backup(c)
    })
}
