//! Os casos de uso com destino e saves em memória.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, TimeZone, Utc};

use super::create::{BackupOutcome, create};
use super::ports::{BackupStore, SaveFiles, VersionId, VersionReader};
use super::restore::{apply, plan};
use crate::CoreError;
use crate::backup::domain::index::LibraryIndex;
use crate::backup::domain::snapshot::SnapshotMeta;
use crate::manifest::{CloudFlags, Store};
use crate::paths::{GameVars, PathContext};
use crate::scan::{DetectedGame, Source};

type Versions = BTreeMap<(String, String), (SnapshotMeta, BTreeMap<String, Vec<u8>>)>;

/// Saves em memória. `fail_after`: quantas gravações funcionam antes de dar erro.
#[derive(Default)]
struct FakeSaves {
    files: RefCell<BTreeMap<PathBuf, Vec<u8>>>,
    fail_after: Option<usize>,
    writes: RefCell<usize>,
}

impl FakeSaves {
    fn put(&self, path: &Path, content: &[u8]) {
        self.files.borrow_mut().insert(path.into(), content.into());
    }
    fn get(&self, path: &Path) -> Vec<u8> {
        self.files.borrow()[path].clone()
    }
}

impl SaveFiles for FakeSaves {
    fn fingerprint(&self, path: &Path) -> Result<(u64, String), CoreError> {
        let c = self.get(path);
        Ok((c.len() as u64, blake3::hash(&c).to_hex().to_string()))
    }
    fn is_file(&self, path: &Path) -> bool {
        self.files.borrow().contains_key(path)
    }
    fn is_dir(&self, _: &Path) -> bool {
        true
    }
    fn drive_exists(&self, _: &Path) -> bool {
        true
    }
    fn modified(&self, _: &Path) -> Option<DateTime<Utc>> {
        None
    }
    fn check_writable(&self, _: &Path) -> Result<(), CoreError> {
        Ok(())
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
        if self.fail_after == Some(*self.writes.borrow()) {
            return Err(CoreError::Format("disco cheio".into()));
        }
        *self.writes.borrow_mut() += 1;
        self.put(path, bytes);
        Ok(())
    }
    fn pc_name(&self) -> String {
        "PC".into()
    }
}

struct FakeStore<'a> {
    saves: &'a FakeSaves,
    index: RefCell<LibraryIndex>,
    versions: RefCell<Versions>,
}

struct FakeVersion(BTreeMap<String, Vec<u8>>);

impl VersionReader for FakeVersion {
    fn read(&mut self, zip_path: &str) -> Result<Vec<u8>, CoreError> {
        Ok(self.0[zip_path].clone())
    }
}

impl<'a> FakeStore<'a> {
    fn new(saves: &'a FakeSaves) -> Self {
        FakeStore {
            saves,
            index: RefCell::default(),
            versions: RefCell::default(),
        }
    }
}

impl BackupStore for FakeStore<'_> {
    fn location(&self) -> &Path {
        Path::new("memória")
    }
    fn is_available(&self) -> bool {
        true
    }
    fn load_index(&self) -> Result<LibraryIndex, CoreError> {
        Ok(self.index.borrow().clone())
    }
    fn save_index(&self, index: &LibraryIndex) -> Result<(), CoreError> {
        *self.index.borrow_mut() = index.clone();
        Ok(())
    }
    fn rebuild_index(&self) -> LibraryIndex {
        self.index.borrow().clone()
    }
    fn load_meta(&self, game_id: &str, stem: &str) -> Result<SnapshotMeta, CoreError> {
        Ok(self.versions.borrow()[&(game_id.into(), stem.into())]
            .0
            .clone())
    }
    fn save_meta(&self, game_id: &str, stem: &str, meta: &SnapshotMeta) -> Result<(), CoreError> {
        let mut all = self.versions.borrow_mut();
        all.get_mut(&(game_id.into(), stem.into())).unwrap().0 = meta.clone();
        Ok(())
    }
    fn has_zip(&self, game_id: &str, stem: &str) -> bool {
        self.versions
            .borrow()
            .contains_key(&(game_id.into(), stem.into()))
    }
    fn write_version(
        &self,
        stem: &str,
        meta: &SnapshotMeta,
        sources: &[&Path],
    ) -> Result<(), CoreError> {
        let content = meta
            .files
            .iter()
            .zip(sources)
            .map(|(f, p)| (f.zip_path.clone(), self.saves.get(p)))
            .collect();
        self.versions
            .borrow_mut()
            .insert((meta.game_id.clone(), stem.into()), (meta.clone(), content));
        Ok(())
    }
    fn delete_version(&self, game_id: &str, stem: &str) {
        self.versions
            .borrow_mut()
            .remove(&(game_id.into(), stem.into()));
    }
    fn open_version(&self, game_id: &str, stem: &str) -> Result<Box<dyn VersionReader>, CoreError> {
        let content = self.versions.borrow()[&(game_id.into(), stem.into())]
            .1
            .clone();
        Ok(Box::new(FakeVersion(content)))
    }
    fn complete_versions(&self) -> Vec<VersionId> {
        unimplemented!("a fila é testada em disco")
    }
    fn has_version(&self, _: &VersionId) -> bool {
        unimplemented!("a fila é testada em disco")
    }
    fn version_files(&self, _: &VersionId) -> (PathBuf, PathBuf) {
        unimplemented!("a fila é testada em disco")
    }
    fn import(&self, _: &VersionId, _: &Path, _: &Path) -> Result<(), CoreError> {
        unimplemented!("a fila é testada em disco")
    }
    fn clear(&self) {
        unimplemented!("a fila é testada em disco")
    }
}

fn ctx() -> PathContext {
    let home = PathBuf::from("C:/Users/Ana");
    PathContext {
        app_data: home.join("AppData/Roaming"),
        local_app_data: home.join("AppData/Local"),
        local_app_data_low: home.join("AppData/LocalLow"),
        documents: home.join("Documents"),
        public: PathBuf::from("C:/Users/Public"),
        program_data: PathBuf::from("C:/ProgramData"),
        os_user_name: "Ana".into(),
        store_user_id: None,
        home,
    }
}

fn save(name: &str) -> PathBuf {
    PathBuf::from("C:/Users/Ana/AppData/Roaming/Hades").join(name)
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 20, 21, 40, 5).unwrap()
}

fn game() -> DetectedGame {
    DetectedGame {
        id: "hades".into(),
        name: "Hades".into(),
        store: Store::SemLoja,
        save_roots: Vec::new(),
        files: vec![save("a.sav"), save("b.sav")],
        total_bytes: 0,
        cloud: CloudFlags::default(),
        source: Source::Manifesto,
        exe_hint: None,
        base: None,
        root: None,
        store_game_id: None,
        patterns: Vec::new(),
        steam_app_id: None,
        last_modified: None,
    }
}

fn created(outcome: BackupOutcome) -> String {
    match outcome {
        BackupOutcome::Created(v) => v.stem,
        BackupOutcome::Unchanged => panic!("deveria criar uma versão"),
    }
}

/// Uma versão com "velho" guardada; depois a pessoa joga e o PC fica com "novo".
fn played_after_backup(store: &FakeStore) -> String {
    for name in ["a.sav", "b.sav"] {
        store.saves.put(&save(name), b"velho");
    }
    let stem = created(create(&game(), &ctx(), store, store.saves, 10, now()).unwrap());
    for name in ["a.sav", "b.sav"] {
        store.saves.put(&save(name), b"novo");
    }
    stem
}

#[test]
fn restoring_keeps_what_was_there_as_a_pinned_safety_version() {
    let saves = FakeSaves::default();
    let store = FakeStore::new(&saves);
    let stem = played_after_backup(&store);
    let p = plan(&store, &saves, "hades", &stem, &ctx(), &GameVars::default()).unwrap();
    assert_eq!((p.conflicts, p.unresolved), (2, 0));

    let later = now() + Duration::hours(1);
    let report = apply(&p, &store, &saves, &ctx(), &BTreeMap::new(), later).unwrap();
    assert_eq!(report.restored, 2);
    assert_eq!(saves.get(&save("a.sav")), b"velho");

    let safety = report.safety_snapshot.unwrap().stem;
    let index = store.load_index().unwrap();
    let version = index.versions("hades").iter().find(|v| v.stem == safety);
    assert!(version.is_some_and(|v| v.pinned && v.safety));
    let kept = &store.versions.borrow()[&("hades".to_string(), safety)].1;
    assert!(kept.values().all(|c| c == b"novo"));
}

#[test]
fn failure_in_the_middle_says_which_version_has_the_previous_saves() {
    let saves = FakeSaves {
        fail_after: Some(1),
        ..Default::default()
    };
    let store = FakeStore::new(&saves);
    let stem = played_after_backup(&store);
    let p = plan(&store, &saves, "hades", &stem, &ctx(), &GameVars::default()).unwrap();

    let later = now() + Duration::hours(1);
    let error = apply(&p, &store, &saves, &ctx(), &BTreeMap::new(), later).unwrap_err();
    let index = store.load_index().unwrap();
    let safety = index.versions("hades").iter().find(|v| v.safety).unwrap();
    let message = error.to_string();
    assert!(message.contains("restauração parcial (1 de 2"), "{message}");
    assert!(message.contains(&safety.stem), "{message}");
}

#[test]
fn retention_runs_only_on_unpinned_versions_after_the_new_one_is_saved() {
    let saves = FakeSaves::default();
    let store = FakeStore::new(&saves);
    saves.put(&save("b.sav"), b"igual");
    for (i, content) in [b"1", b"2", b"3"].into_iter().enumerate() {
        saves.put(&save("a.sav"), content);
        let at = now() + Duration::seconds(i as i64);
        created(create(&game(), &ctx(), &store, &saves, 2, at).unwrap());
    }
    let index = store.load_index().unwrap();
    let stems: Vec<&str> = index
        .versions("hades")
        .iter()
        .map(|v| v.stem.as_str())
        .collect();
    assert_eq!(stems, ["2026-11-20_21-40-06", "2026-11-20_21-40-07"]);
    assert_eq!(store.versions.borrow().len(), 2);
}
