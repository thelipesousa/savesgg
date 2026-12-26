//! Migração do nome antigo do app (SaveGuard, versão 0.1.0) para SavesGG.
//!
//! Nada é apagado: pastas de backup são renomeadas no mesmo lugar (operação atômica no
//! mesmo disco) e a configuração é copiada. Se o nome novo já existe, o antigo fica como
//! está para o usuário decidir.

use std::fs;
use std::path::Path;

use crate::backup::backup_root;
use crate::destinations::CLOUD_FOLDER;

/// Pasta de backup do 0.1.0 dentro de um destino.
pub const OLD_FOLDER: &str = "SaveGuard";
/// Subpasta do 0.1.0 dentro das pastas sincronizadas.
pub const OLD_CLOUD_FOLDER: &str = "SaveGuard Backups";
/// Pasta do 0.1.0 em `%APPDATA%` e `%LOCALAPPDATA%`.
pub const OLD_APP_FOLDER: &str = "SaveGuard";

/// Renomeia `old` para `new_path` quando só o antigo existe. Devolve se renomeou.
fn rename_if_only_old(old: &Path, new_path: &Path) -> bool {
    old.is_dir() && !new_path.exists() && fs::rename(old, new_path).is_ok()
}

/// `<destino>\SaveGuard` → `<destino>\SavesGG` (pendrive, HD, pasta escolhida, fila).
pub fn migrate_destination(dest_root: &Path) -> bool {
    rename_if_only_old(&dest_root.join(OLD_FOLDER), &backup_root(dest_root))
}

/// `<nuvem>\SaveGuard Backups\SaveGuard` → `<nuvem>\SavesGG Backups\SavesGG`.
pub fn migrate_synced_folder(sync_root: &Path) -> bool {
    let moved = rename_if_only_old(
        &sync_root.join(OLD_CLOUD_FOLDER),
        &sync_root.join(CLOUD_FOLDER),
    );
    let inside = migrate_destination(&sync_root.join(CLOUD_FOLDER));
    moved || inside
}

/// Copia `config.json` e `manifest.yaml` de `%APPDATA%\SaveGuard` para a pasta nova,
/// só quando ainda não existem lá. O original fica (o usuário desinstala o 0.1.0).
pub fn migrate_config(old_folder: &Path, new_folder: &Path) -> usize {
    let mut copied = 0;
    for name in ["config.json", "manifest.yaml"] {
        let from = old_folder.join(name);
        let to = new_folder.join(name);
        if from.is_file()
            && !to.exists()
            && fs::create_dir_all(new_folder).is_ok()
            && fs::copy(&from, &to).is_ok()
        {
            copied += 1;
        }
    }
    copied
}

/// Move a fila `%LOCALAPPDATA%\SaveGuard\pendentes` para a pasta nova. Só a fila: o
/// resto de `%LOCALAPPDATA%\SaveGuard` é a instalação do 0.1.0.
/// Também ajusta a pasta interna de cada destino da fila (`<hash>\SaveGuard`).
pub fn migrate_queue(old_folder: &Path, new_folder: &Path) -> bool {
    let new_path = new_folder.join("pendentes");
    let moved = !new_path.exists()
        && old_folder.join("pendentes").is_dir()
        && fs::create_dir_all(new_folder).is_ok()
        && rename_if_only_old(&old_folder.join("pendentes"), &new_path);
    if let Ok(dirs) = fs::read_dir(&new_path) {
        for d in dirs.flatten() {
            migrate_destination(&d.path());
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_index(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("biblioteca.json"), "{}").unwrap();
    }

    #[test]
    fn old_destination_is_renamed() {
        let t = tempfile::tempdir().unwrap();
        write_index(&t.path().join("SaveGuard"));
        assert!(migrate_destination(t.path()));
        assert!(t.path().join("SavesGG/biblioteca.json").is_file());
        assert!(!t.path().join("SaveGuard").exists());
        assert!(!migrate_destination(t.path()), "segunda vez não faz nada");
    }

    #[test]
    fn destination_with_both_names_is_kept() {
        let t = tempfile::tempdir().unwrap();
        write_index(&t.path().join("SaveGuard"));
        write_index(&t.path().join("SavesGG"));
        assert!(!migrate_destination(t.path()));
        assert!(t.path().join("SaveGuard/biblioteca.json").is_file());
    }

    #[test]
    fn synced_folder_migrates_both_levels() {
        let t = tempfile::tempdir().unwrap();
        write_index(&t.path().join("SaveGuard Backups/SaveGuard"));
        assert!(migrate_synced_folder(t.path()));
        assert!(
            t.path()
                .join("SavesGG Backups/SavesGG/biblioteca.json")
                .is_file()
        );
        assert!(!t.path().join("SaveGuard Backups").exists());
    }

    #[test]
    fn synced_folder_without_old_data() {
        let t = tempfile::tempdir().unwrap();
        assert!(!migrate_synced_folder(t.path()));
        assert!(!t.path().join("SavesGG Backups").exists());
    }

    #[test]
    fn config_is_copied_without_overwriting() {
        let t = tempfile::tempdir().unwrap();
        let old_dir = t.path().join("SaveGuard");
        let new_dir = t.path().join("SavesGG");
        fs::create_dir_all(&old_dir).unwrap();
        fs::write(old_dir.join("config.json"), r#"{"theme":"cyberpunk"}"#).unwrap();
        fs::write(old_dir.join("manifest.yaml"), "a: 1").unwrap();
        assert_eq!(migrate_config(&old_dir, &new_dir), 2);
        assert!(old_dir.join("config.json").is_file(), "original fica");
        fs::write(new_dir.join("config.json"), r#"{"theme":"pastel"}"#).unwrap();
        assert_eq!(migrate_config(&old_dir, &new_dir), 0);
        assert!(
            fs::read_to_string(new_dir.join("config.json"))
                .unwrap()
                .contains("pastel")
        );
    }

    #[test]
    fn queue_moves_and_the_old_install_stays() {
        let t = tempfile::tempdir().unwrap();
        let old_dir = t.path().join("SaveGuard");
        let new_dir = t.path().join("SavesGG");
        write_index(&old_dir.join("pendentes/abc/SaveGuard"));
        fs::write(old_dir.join("saveguard.exe"), "exe").unwrap();
        assert!(migrate_queue(&old_dir, &new_dir));
        assert!(
            new_dir
                .join("pendentes/abc/SavesGG/biblioteca.json")
                .is_file()
        );
        assert!(old_dir.join("saveguard.exe").is_file());
        assert!(!migrate_queue(&old_dir, &new_dir));
    }
}
