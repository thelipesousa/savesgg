//! Dublês das portas: os casos de uso são testados sem disco.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use chrono::{DateTime, Utc};

use super::convert::Request;
use super::inspect::Found;
use super::ports::*;
use crate::domain::SaveError;
use crate::domain::asav::fixtures::{fake_keys, fake_save};
use crate::domain::container::{folder_name, version_files};

/// Ordem das ações importantes.
#[derive(Clone, Default)]
pub struct Log(Rc<RefCell<Vec<String>>>);

impl Log {
    fn add(&self, s: impl Into<String>) {
        self.0.borrow_mut().push(s.into());
    }
    pub fn all(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

pub fn request<'a>(found: &'a Found, slots: &'a [String]) -> Request<'a> {
    static KEYS: std::sync::OnceLock<crate::domain::SealKeys> = std::sync::OnceLock::new();
    Request {
        found,
        slots,
        keys: KEYS.get_or_init(fake_keys),
        now: DateTime::<Utc>::from_timestamp(1_797_785_281, 0).unwrap(),
    }
}

pub struct FakeProbe(pub bool);

impl ProcessProbe for FakeProbe {
    fn running(&self, exes: &[&str]) -> Option<String> {
        self.0.then(|| exes[0].to_string())
    }
}

pub struct FakeStore {
    log: Log,
    data: RefCell<BTreeMap<String, BTreeMap<u64, VersionFiles>>>,
    fail_on: Option<String>,
}

impl FakeStore {
    pub fn with(log: &Log, slots: &[(&str, u64)]) -> Self {
        let data = slots
            .iter()
            .map(|(name, v)| {
                let save = fake_save(&fake_keys(), 2, name, "antigo", 1);
                (
                    name.to_string(),
                    BTreeMap::from([(*v, version_files(name, &save))]),
                )
            })
            .collect();
        FakeStore {
            log: log.clone(),
            data: RefCell::new(data),
            fail_on: None,
        }
    }
    pub fn failing_on(mut self, name: &str) -> Self {
        self.fail_on = Some(name.into());
        self
    }
    pub fn version_of(&self, name: &str) -> Option<u64> {
        self.data.borrow().get(name)?.keys().max().copied()
    }
    pub fn files_of(&self, name: &str) -> Option<VersionFiles> {
        self.data.borrow().get(name)?.values().next_back().cloned()
    }
}

impl SlotStore for FakeStore {
    fn containers(&self) -> Res<Vec<Container>> {
        Ok(self
            .data
            .borrow()
            .iter()
            .filter_map(|(name, versions)| {
                let (version, files) = versions.last_key_value()?;
                Some(Container {
                    name: name.clone(),
                    version: *version,
                    files: files.clone(),
                })
            })
            .collect())
    }
    fn all_files(&self) -> Res<Vec<RawFile>> {
        let mut out = Vec::new();
        for (name, versions) in self.data.borrow().iter() {
            for (v, files) in versions {
                for (file, data) in files {
                    out.push(RawFile {
                        name: format!("{}/v{v}/{file}", folder_name(name)),
                        data: data.clone(),
                    });
                }
            }
        }
        Ok(out)
    }
    fn install(&self, name: &str, files: &VersionFiles) -> Res<u64> {
        if self.fail_on.as_deref() == Some(name) {
            return Err(SaveError::VerifyFailed);
        }
        let mut data = self.data.borrow_mut();
        let versions = data.entry(name.into()).or_default();
        let v = versions.keys().max().unwrap_or(&0) + 1;
        versions.insert(v, files.clone());
        self.log.add(format!("install {name} v{v}"));
        Ok(v)
    }
    fn remove_version(&self, name: &str, version: u64) -> Res<()> {
        if let Some(v) = self.data.borrow_mut().get_mut(name) {
            v.remove(&version);
        }
        Ok(())
    }
    fn remove(&self, name: &str) -> Res<()> {
        self.data.borrow_mut().remove(name);
        Ok(())
    }
}

pub struct FakeSafety {
    log: Log,
    zips: RefCell<BTreeMap<String, Vec<RawFile>>>,
    records: RefCell<Vec<Record>>,
    broken: bool,
}

impl FakeSafety {
    pub fn new(log: &Log) -> Self {
        FakeSafety {
            log: log.clone(),
            zips: RefCell::default(),
            records: RefCell::default(),
            broken: false,
        }
    }
    pub fn broken(mut self) -> Self {
        self.broken = true;
        self
    }
}

impl SafetyStore for FakeSafety {
    fn backup(&self, id: &str, files: &[RawFile]) -> Res<()> {
        if self.broken {
            return Err(SaveError::BackupFailed);
        }
        self.log.add("backup");
        self.zips.borrow_mut().insert(id.into(), files.to_vec());
        Ok(())
    }
    fn has_backup(&self, id: &str) -> bool {
        self.zips.borrow().contains_key(id)
    }
    fn read_backup(&self, id: &str) -> Res<Vec<RawFile>> {
        self.zips
            .borrow()
            .get(id)
            .cloned()
            .ok_or(SaveError::BackupFailed)
    }
    fn write_record(&self, record: &Record) -> Res<()> {
        self.log.add("record");
        let mut all = self.records.borrow_mut();
        all.retain(|r| r.id != record.id);
        all.push(record.clone());
        Ok(())
    }
    fn discard_record(&self, id: &str) -> Res<()> {
        self.records.borrow_mut().retain(|r| r.id != id);
        Ok(())
    }
    fn records(&self) -> Vec<Record> {
        self.records.borrow().clone()
    }
}
