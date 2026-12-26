//! Nuvem falsa em memória, para testar o enviador sem internet.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use super::{CloudError, CloudStorage, RemoteItem};

#[derive(Default)]
pub struct FakeCloud {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    /// Quantas operações ainda funcionam antes de "cair a internet".
    remaining: Mutex<Option<usize>>,
    login: Mutex<bool>,
    uploads: Mutex<usize>,
    downloaded: Mutex<usize>,
}

impl FakeCloud {
    pub fn put(&self, path: &str, data: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_string(), data.to_vec());
    }
    pub fn has(&self, path: &str) -> bool {
        self.files.lock().unwrap().contains_key(path)
    }
    pub fn read(&self, path: &str) -> Vec<u8> {
        self.files.lock().unwrap()[path].clone()
    }
    pub fn fail_after(&self, n: usize) {
        *self.remaining.lock().unwrap() = Some(n);
    }
    pub fn clear_failure(&self) {
        *self.remaining.lock().unwrap() = None;
    }
    pub fn always_login(&self) {
        *self.login.lock().unwrap() = true;
    }
    pub fn uploads(&self) -> usize {
        *self.uploads.lock().unwrap()
    }
    pub fn downloaded(&self) -> usize {
        *self.downloaded.lock().unwrap()
    }

    fn operate(&self) -> Result<(), CloudError> {
        if *self.login.lock().unwrap() {
            return Err(CloudError::Login);
        }
        let mut r = self.remaining.lock().unwrap();
        match r.as_mut() {
            Some(0) => Err(CloudError::Network("internet caiu (falso)".into())),
            Some(n) => {
                *n -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }
}

impl CloudStorage for FakeCloud {
    fn list(&self, folder: &str) -> Result<Vec<RemoteItem>, CloudError> {
        self.operate()?;
        let prefix = format!("{}/", folder.trim_end_matches('/'));
        let mut seen = BTreeMap::new();
        for (k, v) in self.files.lock().unwrap().iter() {
            let Some(rest) = k.strip_prefix(&prefix) else {
                continue;
            };
            match rest.split_once('/') {
                Some((dir, _)) => {
                    seen.entry(dir.to_string()).or_insert(RemoteItem {
                        name: dir.to_string(),
                        is_folder: true,
                        size: 0,
                    });
                }
                None => {
                    seen.insert(
                        rest.to_string(),
                        RemoteItem {
                            name: rest.to_string(),
                            is_folder: false,
                            size: v.len() as u64,
                        },
                    );
                }
            }
        }
        Ok(seen.into_values().collect())
    }

    fn upload(&self, path: &str, source: &Path) -> Result<(), CloudError> {
        self.operate()?;
        let data = std::fs::read(source).map_err(|e| CloudError::Local(e.to_string()))?;
        self.put(path, &data);
        *self.uploads.lock().unwrap() += 1;
        Ok(())
    }

    fn download(&self, path: &str, dest: &Path) -> Result<(), CloudError> {
        self.operate()?;
        let data = self
            .files
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or_else(|| CloudError::Server(format!("não existe: {path}")))?;
        if let Some(d) = dest.parent() {
            std::fs::create_dir_all(d).map_err(|e| CloudError::Local(e.to_string()))?;
        }
        std::fs::write(dest, data).map_err(|e| CloudError::Local(e.to_string()))?;
        *self.downloaded.lock().unwrap() += 1;
        Ok(())
    }

    fn delete(&self, path: &str) -> Result<(), CloudError> {
        self.operate()?;
        self.files.lock().unwrap().remove(path);
        Ok(())
    }
}
