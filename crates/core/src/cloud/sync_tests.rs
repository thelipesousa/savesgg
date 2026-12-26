//! A sincronização de ponta a ponta: pasta de verdade e nuvem falsa.

use super::domain::sync_state::SyncSummary;
use super::fake::FakeCloud;
use super::infrastructure::staging::STATE_FILE;
use super::{CloudError, CloudStorage, FsStaging, RemoteItem, sync};
use crate::backup::{BackupOutcome, LibraryIndex, backup_game, set_pinned};
use crate::manifest::{CloudFlags, Store};
use crate::paths::PathContext;
use crate::scan::{DetectedGame, Source};
use chrono::{DateTime, Duration, TimeZone, Utc};
use std::fs;
use std::path::Path;

fn sync_with_lock(
    dir: &Path,
    cloud: &dyn CloudStorage,
    lock: &std::sync::Mutex<()>,
) -> Result<SyncSummary, CloudError> {
    sync::sync_with_lock(&FsStaging::new(dir), cloud, lock)
}

fn sync_once(dir: &Path, cloud: &dyn CloudStorage) -> Result<SyncSummary, CloudError> {
    sync_with_lock(dir, cloud, &std::sync::Mutex::new(()))
}

fn pull(dir: &Path, cloud: &dyn CloudStorage) -> Result<usize, CloudError> {
    sync::pull(&FsStaging::new(dir), cloud)
}

fn ensure_zip(
    dir: &Path,
    cloud: &dyn CloudStorage,
    game: &str,
    stem: &str,
) -> Result<(), CloudError> {
    sync::ensure_zip(&FsStaging::new(dir), cloud, game, stem)
}

fn pending(dir: &Path) -> usize {
    sync::pending(&FsStaging::new(dir))
}

fn latest_uploaded(dir: &Path) -> std::collections::BTreeMap<String, DateTime<Utc>> {
    sync::latest_uploaded(&FsStaging::new(dir))
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 20, 21, 40, 5).unwrap()
}

fn ctx(root: &Path) -> PathContext {
    let home = root.join("Users/Ana");
    PathContext {
        app_data: home.join("AppData/Roaming"),
        local_app_data: home.join("AppData/Local"),
        local_app_data_low: home.join("AppData/LocalLow"),
        documents: home.join("Documents"),
        public: root.join("Users/Public"),
        program_data: root.join("ProgramData"),
        os_user_name: "Ana".into(),
        store_user_id: None,
        home,
    }
}

/// Faz um backup do jogo "hades" com `content`, `seg` segundos depois de `now()`.
fn backup(root: &Path, staging: &Path, content: &str, seg: i64, keep: usize) -> String {
    let c = ctx(root);
    let save = c.app_data.join("Hades");
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("slot.sav"), content).unwrap();
    let g = DetectedGame {
        id: "hades".into(),
        name: "Hades".into(),
        store: Store::SemLoja,
        save_roots: vec![save.clone()],
        files: vec![save.join("slot.sav")],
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
    fs::create_dir_all(staging).unwrap();
    match backup_game(&g, &c, staging, keep, now() + Duration::seconds(seg)).unwrap() {
        BackupOutcome::Created(r) => r.stem,
        BackupOutcome::Unchanged => panic!("sem mudança"),
    }
}

fn local_zip(staging: &Path, stem: &str) -> std::path::PathBuf {
    staging.join(format!("SavesGG/hades/{stem}.zip"))
}

#[test]
fn sync_uploads_version_and_frees_zip() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    let stem = backup(t.path(), &staging, "v1", 0, 10);
    let cloud = FakeCloud::default();
    let r = sync_once(&staging, &cloud).unwrap();
    assert_eq!(r.uploaded, 3);
    assert!(cloud.has(&format!("SavesGG/hades/{stem}.zip")));
    assert!(cloud.has(&format!("SavesGG/hades/{stem}.json")));
    assert!(cloud.has("SavesGG/biblioteca.json"));
    assert!(!local_zip(&staging, &stem).exists(), "zip local liberado");
    assert!(staging.join(format!("SavesGG/hades/{stem}.json")).is_file());
    assert_eq!(pending(&staging), 0);
}

#[test]
fn sync_without_changes_uploads_nothing() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    backup(t.path(), &staging, "v1", 0, 10);
    let cloud = FakeCloud::default();
    sync_once(&staging, &cloud).unwrap();
    assert_eq!(sync_once(&staging, &cloud).unwrap().uploaded, 0);
}

#[test]
fn sync_pinned_version_uploads_json_again() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    let stem = backup(t.path(), &staging, "v1", 0, 10);
    let cloud = FakeCloud::default();
    sync_once(&staging, &cloud).unwrap();
    set_pinned(&staging, "hades", &stem, true).unwrap();
    let before = cloud.uploads();
    let r = sync_once(&staging, &cloud).unwrap();
    // o .json da versão e o índice (que também guarda o "fixada")
    assert_eq!(r.uploaded, 2);
    assert_eq!(cloud.uploads() - before, 2);
    let json = String::from_utf8(cloud.read(&format!("SavesGG/hades/{stem}.json"))).unwrap();
    assert!(json.contains("\"pinned\": true"));
}

#[test]
fn sync_retention_deletes_in_the_cloud() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    let old = backup(t.path(), &staging, "v1", 0, 1);
    let cloud = FakeCloud::default();
    sync_once(&staging, &cloud).unwrap();
    let newer = backup(t.path(), &staging, "v2", 60, 1);
    let r = sync_once(&staging, &cloud).unwrap();
    assert_eq!(r.deleted, 2);
    assert!(!cloud.has(&format!("SavesGG/hades/{old}.zip")));
    assert!(!cloud.has(&format!("SavesGG/hades/{old}.json")));
    assert!(cloud.has(&format!("SavesGG/hades/{newer}.zip")));
    assert_eq!(
        LibraryIndex::load(&staging).unwrap().games["hades"].len(),
        1
    );
}

#[test]
fn sync_never_deletes_what_is_not_in_the_state() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    backup(t.path(), &staging, "v1", 0, 1);
    let cloud = FakeCloud::default();
    cloud.put("SavesGG/outro/2026-01-01_00-00-00.zip", b"de outro lugar");
    sync_once(&staging, &cloud).unwrap();
    backup(t.path(), &staging, "v2", 60, 1);
    sync_once(&staging, &cloud).unwrap();
    sync_once(&staging, &cloud).unwrap();
    assert!(cloud.has("SavesGG/outro/2026-01-01_00-00-00.zip"));
}

#[test]
fn sync_resumes_after_a_failure() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    let stem = backup(t.path(), &staging, "v1", 0, 10);
    let cloud = FakeCloud::default();
    cloud.fail_after(1);
    assert!(matches!(
        sync_once(&staging, &cloud),
        Err(CloudError::Network(_))
    ));
    assert!(
        local_zip(&staging, &stem).exists(),
        "nada liberado com a versão incompleta"
    );
    assert!(pending(&staging) > 0);
    cloud.clear_failure();
    sync_once(&staging, &cloud).unwrap();
    assert!(cloud.has(&format!("SavesGG/hades/{stem}.json")));
    assert!(cloud.has("SavesGG/biblioteca.json"));
    assert!(!local_zip(&staging, &stem).exists());
    assert_eq!(pending(&staging), 0);
}

#[test]
fn pull_brings_versions_from_another_pc() {
    let t = tempfile::tempdir().unwrap();
    let other = t.path().join("outro-pc");
    let stem = backup(t.path(), &other, "v1", 0, 10);
    let cloud = FakeCloud::default();
    sync_once(&other, &cloud).unwrap();
    let staging = t.path().join("pc-novo");
    assert_eq!(pull(&staging, &cloud).unwrap(), 1);
    let idx = LibraryIndex::load(&staging).unwrap();
    assert_eq!(idx.games["hades"][0].stem, stem);
    assert!(
        staging.join("SavesGG/biblioteca.json").is_file(),
        "destino passa a ter backup"
    );
    assert_eq!(pull(&staging, &cloud).unwrap(), 0);
    // nada a reenviar além do índice deste PC
    assert_eq!(sync_once(&staging, &cloud).unwrap().uploaded, 1);
}

#[test]
fn pull_ignores_invalid_names() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    let cloud = FakeCloud::default();
    cloud.put("SavesGG/../x.json", b"{}");
    cloud.put("SavesGG/Jogo X/2026-11-20_21-40-05.json", b"{}");
    cloud.put("SavesGG/jogo/a.exe", b"MZ");
    cloud.put("SavesGG/jogo/../../fora.json", b"{}");
    assert_eq!(pull(&staging, &cloud).unwrap(), 0);
    assert!(!t.path().join("x.json").exists());
    assert!(!t.path().join("fora.json").exists());
    assert!(!staging.join("SavesGG/jogo/a.exe").exists());
    assert!(!staging.join("SavesGG/Jogo X").exists());
}

#[test]
fn ensure_zip_downloads_only_when_missing() {
    let t = tempfile::tempdir().unwrap();
    let other = t.path().join("outro-pc");
    let stem = backup(t.path(), &other, "v1", 0, 10);
    let cloud = FakeCloud::default();
    sync_once(&other, &cloud).unwrap();
    let staging = t.path().join("pc-novo");
    pull(&staging, &cloud).unwrap();
    let before = cloud.downloaded();
    ensure_zip(&staging, &cloud, "hades", &stem).unwrap();
    assert!(local_zip(&staging, &stem).is_file());
    assert_eq!(cloud.downloaded(), before + 1);
    ensure_zip(&staging, &cloud, "hades", &stem).unwrap();
    assert_eq!(cloud.downloaded(), before + 1);
    // o zip baixado não volta a subir
    assert_eq!(sync_once(&staging, &cloud).unwrap().uploaded, 1); // só o índice
    assert!(ensure_zip(&staging, &cloud, "../x", &stem).is_err());
}

#[test]
fn latest_uploaded_ignores_pending() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    backup(t.path(), &staging, "v1", 0, 10);
    assert!(latest_uploaded(&staging).is_empty());
    let cloud = FakeCloud::default();
    sync_once(&staging, &cloud).unwrap();
    assert_eq!(latest_uploaded(&staging)["hades"], now());
}

#[test]
fn sync_keeps_orphan_zip_from_another_pc() {
    // Outro PC enviou o zip e caiu antes do json: este PC não pode apagar o zip.
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    backup(t.path(), &staging, "v1", 0, 10);
    let cloud = FakeCloud::default();
    cloud.put("SavesGG/hades/2026-01-01_00-00-00.zip", b"zip do outro pc");
    pull(&staging, &cloud).unwrap();
    sync_once(&staging, &cloud).unwrap();
    sync_once(&staging, &cloud).unwrap();
    assert!(cloud.has("SavesGG/hades/2026-01-01_00-00-00.zip"));
}

#[test]
fn sync_game_missing_here_is_kept_in_the_cloud() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    let stem = backup(t.path(), &staging, "v1", 0, 10);
    let cloud = FakeCloud::default();
    sync_once(&staging, &cloud).unwrap();
    fs::remove_dir_all(staging.join("SavesGG/hades")).unwrap();
    let r = sync_once(&staging, &cloud).unwrap();
    assert_eq!(r.deleted, 0);
    assert!(cloud.has(&format!("SavesGG/hades/{stem}.zip")));
    assert!(cloud.has(&format!("SavesGG/hades/{stem}.json")));
}

#[test]
fn sync_uploads_version_with_suffix() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    let a = backup(t.path(), &staging, "v1", 0, 10);
    let b = backup(t.path(), &staging, "v2", 0, 10); // mesmo segundo: ganha sufixo
    assert_ne!(a, b);
    let cloud = FakeCloud::default();
    sync_once(&staging, &cloud).unwrap();
    assert!(cloud.has(&format!("SavesGG/hades/{b}.zip")), "{b}");
    assert_eq!(pending(&staging), 0);
}

#[test]
fn pull_rebuilds_a_lost_index() {
    let t = tempfile::tempdir().unwrap();
    let other = t.path().join("outro-pc");
    let stem = backup(t.path(), &other, "v1", 0, 10);
    let cloud = FakeCloud::default();
    sync_once(&other, &cloud).unwrap();
    let staging = t.path().join("pc-novo");
    pull(&staging, &cloud).unwrap();
    fs::remove_file(staging.join("SavesGG/biblioteca.json")).unwrap();
    pull(&staging, &cloud).unwrap();
    let idx = LibraryIndex::load(&staging).unwrap();
    assert_eq!(idx.games["hades"][0].stem, stem);
}

/// Provedor que confere se a trava do destino está livre durante o envio.
struct LockProbe<'a> {
    cloud: FakeCloud,
    lock: &'a std::sync::Mutex<()>,
    free_on_upload: std::sync::Mutex<Vec<bool>>,
}
impl CloudStorage for LockProbe<'_> {
    fn list(&self, p: &str) -> Result<Vec<RemoteItem>, CloudError> {
        self.cloud.list(p)
    }
    fn upload(&self, c: &str, o: &Path) -> Result<(), CloudError> {
        self.free_on_upload
            .lock()
            .unwrap()
            .push(self.lock.try_lock().is_ok());
        self.cloud.upload(c, o)
    }
    fn download(&self, c: &str, d: &Path) -> Result<(), CloudError> {
        self.cloud.download(c, d)
    }
    fn delete(&self, c: &str) -> Result<(), CloudError> {
        self.cloud.delete(c)
    }
}

#[test]
fn sync_frees_the_lock_while_uploading() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    backup(t.path(), &staging, "v1", 0, 10);
    let lock = std::sync::Mutex::new(());
    let p = LockProbe {
        cloud: FakeCloud::default(),
        lock: &lock,
        free_on_upload: std::sync::Mutex::new(Vec::new()),
    };
    sync_with_lock(&staging, &p, &lock).unwrap();
    let free = p.free_on_upload.lock().unwrap().clone();
    assert_eq!(free.len(), 3);
    assert!(
        free.iter().all(|l| *l),
        "o backup local não pode esperar o envio"
    );
}

#[test]
fn sync_login_error_deletes_nothing() {
    let t = tempfile::tempdir().unwrap();
    let staging = t.path().join("prep");
    let stem = backup(t.path(), &staging, "v1", 0, 10);
    let cloud = FakeCloud::default();
    cloud.always_login();
    assert!(matches!(
        sync_once(&staging, &cloud),
        Err(CloudError::Login)
    ));
    assert!(local_zip(&staging, &stem).exists());
    assert!(!staging.join(STATE_FILE).exists() || pending(&staging) > 0);
}
