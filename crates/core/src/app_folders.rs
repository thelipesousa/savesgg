//! Onde o SavesGG guarda os próprios dados (configuração, fila, preparação da nuvem).
//!
//! Instalado: `%APPDATA%\SavesGG` e `%LOCALAPPDATA%\SavesGG`.
//! Portable: se existir a pasta `dados` ao lado do executável, tudo vai para ela
//! (o app anda junto no pendrive).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Nome da pasta que liga o modo portable.
pub const PORTABLE_FOLDER: &str = "dados";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppFolders {
    /// Configuração e cache do manifesto.
    pub config: PathBuf,
    /// Fila de pendentes, preparação da nuvem.
    pub local: PathBuf,
    /// Rodando do pendrive (pasta `dados` ao lado do exe).
    pub portable: bool,
}

impl AppFolders {
    /// Decide as pastas a partir do executável e das pastas do Windows.
    pub fn resolve(
        exe: Option<&Path>,
        data: Option<PathBuf>,
        data_local: Option<PathBuf>,
    ) -> AppFolders {
        if let Some(data_dir) = exe
            .and_then(Path::parent)
            .map(|d| d.join(PORTABLE_FOLDER))
            .filter(|d| d.is_dir())
        {
            return AppFolders {
                config: data_dir.clone(),
                local: data_dir,
                portable: true,
            };
        }
        let local = data_local
            .unwrap_or_else(std::env::temp_dir)
            .join("SavesGG");
        AppFolders {
            config: data
                .map(|d| d.join("SavesGG"))
                .unwrap_or_else(|| local.clone()),
            local,
            portable: false,
        }
    }

    /// Pastas deste processo (decididas uma vez).
    pub fn current() -> &'static AppFolders {
        static P: OnceLock<AppFolders> = OnceLock::new();
        P.get_or_init(|| {
            let exe = std::env::current_exe().ok();
            AppFolders::resolve(exe.as_deref(), dirs::data_dir(), dirs::data_local_dir())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_app_uses_the_windows_folders() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("SavesGG.exe");
        let p = AppFolders::resolve(Some(&exe), Some("C:/R".into()), Some("C:/L".into()));
        assert_eq!(p.config, PathBuf::from("C:/R/SavesGG"));
        assert_eq!(p.local, PathBuf::from("C:/L/SavesGG"));
        assert!(!p.portable);
    }

    #[test]
    fn dados_folder_beside_the_exe_turns_on_portable() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join(PORTABLE_FOLDER)).unwrap();
        let exe = t.path().join("SavesGG.exe");
        let p = AppFolders::resolve(Some(&exe), Some("C:/R".into()), Some("C:/L".into()));
        assert_eq!(p.config, t.path().join("dados"));
        assert_eq!(p.local, t.path().join("dados"));
        assert!(p.portable);
    }

    #[test]
    fn file_named_dados_does_not_turn_on_portable() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join(PORTABLE_FOLDER), b"x").unwrap();
        let exe = t.path().join("SavesGG.exe");
        let p = AppFolders::resolve(Some(&exe), Some("C:/R".into()), Some("C:/L".into()));
        assert!(!p.portable);
    }

    #[test]
    fn works_without_exe_and_folders() {
        let p = AppFolders::resolve(None, None, None);
        assert!(!p.portable);
        assert!(p.local.ends_with("SavesGG"));
        assert_eq!(p.config, p.local);
    }
}
