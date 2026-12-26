//! Fila de pendentes: backups automáticos feitos enquanto o destino estava fora
//! (pendrive desplugado, pasta da nuvem sumida) e enviados quando ele volta.
//!
//! Cada destino tem uma pasta própria em `%LOCALAPPDATA%\SavesGG\pendentes\<hash>`,
//! com o mesmo formato de um destino normal (`SavesGG\<jogo>\<versão>.zip/.json`).

use std::path::{Path, PathBuf};

use super::application::flush::flush;
use super::application::ports::{BackupStore, VersionId};
use super::infrastructure::fs_store::FsBackupStore;
use crate::CoreError;

/// Pasta de pendentes de um destino (o id vira hash: tem `:` e `/`).
pub fn pending_root(base: &Path, destination_id: &str) -> PathBuf {
    base.join(&blake3::hash(destination_id.as_bytes()).to_hex()[..16])
}

fn versions(root: &Path) -> Vec<VersionId> {
    FsBackupStore::new(root).complete_versions()
}

/// Quantas versões esperam envio.
pub fn pending_count(pending_root: &Path) -> usize {
    versions(pending_root).len()
}

/// Envia os pendentes para o destino e limpa a fila.
pub fn flush_pending(pending_root: &Path, dest_root: &Path) -> Result<usize, CoreError> {
    flush_listed(pending_root, dest_root, &versions(pending_root))
}

fn flush_listed(
    pending_root: &Path,
    dest_root: &Path,
    list: &[VersionId],
) -> Result<usize, CoreError> {
    let queue = FsBackupStore::new(pending_root);
    flush(&queue, &FsBackupStore::new(dest_root), list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{BackupOutcome, LibraryIndex, backup_game};
    use crate::manifest::{CloudFlags, Store};
    use crate::paths::PathContext;
    use crate::scan::{DetectedGame, Source};
    use chrono::{TimeZone, Utc};
    use std::fs;

    struct Fixture {
        t: tempfile::TempDir,
        ctx: PathContext,
        game: DetectedGame,
    }

    fn fx() -> Fixture {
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
            store: Store::SemLoja,
            save_roots: vec![save.clone()],
            files: vec![save.join("a.sav")],
            total_bytes: 4,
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
        Fixture { t, ctx, game }
    }

    fn now() -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 22, 0, 0).unwrap()
    }

    #[test]
    fn pending_goes_to_the_destination_when_it_returns() {
        let f = fx();
        let p = pending_root(&f.t.path().join("pendentes"), "disco:abcd1234");
        fs::create_dir_all(&p).unwrap();
        let BackupOutcome::Created(r) = backup_game(&f.game, &f.ctx, &p, 10, now()).unwrap() else {
            panic!()
        };
        assert_eq!(pending_count(&p), 1);
        let dest = f.t.path().join("Pendrive");
        fs::create_dir_all(&dest).unwrap();
        assert_eq!(flush_pending(&p, &dest).unwrap(), 1);
        let idx = LibraryIndex::load(&dest).unwrap();
        assert!(idx.games["jogo"].iter().any(|x| x.stem == r.stem));
        assert!(dest.join(format!("SavesGG/jogo/{}.zip", r.stem)).is_file());
        assert_eq!(pending_count(&p), 0);
    }

    #[test]
    fn does_not_duplicate_what_is_already_there() {
        let f = fx();
        let p = pending_root(&f.t.path().join("pendentes"), "pasta:x");
        let dest = f.t.path().join("Destino");
        fs::create_dir_all(&p).unwrap();
        fs::create_dir_all(&dest).unwrap();
        backup_game(&f.game, &f.ctx, &p, 10, now()).unwrap();
        // a mesma versão já chegou ao destino por outro caminho
        let src = p.join("SavesGG/jogo");
        fs::create_dir_all(dest.join("SavesGG/jogo")).unwrap();
        for e in fs::read_dir(&src).unwrap().flatten() {
            fs::copy(e.path(), dest.join("SavesGG/jogo").join(e.file_name())).unwrap();
        }
        assert_eq!(flush_pending(&p, &dest).unwrap(), 0);
        assert_eq!(pending_count(&p), 0);
    }

    #[test]
    fn flush_keeps_versions_added_later() {
        let f = fx();
        let p = pending_root(&f.t.path().join("pendentes"), "disco:9");
        let dest = f.t.path().join("Pendrive");
        fs::create_dir_all(&p).unwrap();
        fs::create_dir_all(&dest).unwrap();
        backup_game(&f.game, &f.ctx, &p, 10, now()).unwrap();
        let list = versions(&p); // o envio já listou o que vai mandar...
        fs::write(&f.game.files[0], b"jogou mais").unwrap();
        // ...e uma versão nova entra na fila enquanto isso
        backup_game(
            &f.game,
            &f.ctx,
            &p,
            10,
            now() + chrono::Duration::seconds(60),
        )
        .unwrap();
        assert_eq!(flush_listed(&p, &dest, &list).unwrap(), 1);
        assert_eq!(
            pending_count(&p),
            1,
            "a versão nova tem que continuar na fila"
        );
        // e a fila não pode achar que a versão nova já foi feita (índice sem restos)
        let idx = LibraryIndex::load(&p).unwrap();
        assert_eq!(idx.games["jogo"].len(), 1);
    }

    #[test]
    fn unavailable_destination_keeps_pending() {
        let f = fx();
        let p = pending_root(&f.t.path().join("pendentes"), "disco:1");
        fs::create_dir_all(&p).unwrap();
        backup_game(&f.game, &f.ctx, &p, 10, now()).unwrap();
        let err = flush_pending(&p, Path::new("Z:/nada")).unwrap_err();
        assert!(
            matches!(err, CoreError::DestinationUnavailable(_)),
            "{err:?}"
        );
        assert_eq!(pending_count(&p), 1);
    }

    #[test]
    fn different_ids_use_different_folders() {
        let b = Path::new("C:/pendentes");
        let a = pending_root(b, "disco:1");
        let c = pending_root(b, "disco:2");
        assert_ne!(a, c);
        assert!(a.starts_with(b) && c.starts_with(b));
        assert_eq!(a, pending_root(b, "disco:1"));
    }

    #[test]
    fn empty_queue_counts_zero() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(pending_count(&t.path().join("nada")), 0);
    }
}
