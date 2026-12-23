//! Preferências do conversor neste PC: chaves trazidas pelo usuário e pastas escolhidas.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::application::ports::{KeyStore, Res, Target};
use crate::domain::SealKeys;

/// Grava ao lado e troca de nome, para nunca deixar o arquivo pela metade.
pub(super) fn write_json<T: Serialize>(path: &Path, value: &T) -> Res<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = temp_of(path);
    let data = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    let done = fs::File::create(&temp)
        .and_then(|mut f| {
            f.write_all(&data)?;
            f.sync_all()
        })
        .and_then(|()| fs::rename(&temp, path));
    if done.is_err() {
        // O resto pode ter chaves dentro.
        let _ = fs::remove_file(&temp);
    }
    Ok(done?)
}

fn temp_of(path: &Path) -> PathBuf {
    path.with_extension("json.tmp")
}

fn remove_if_there(path: &Path) -> Res<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn read_json<T: for<'a> Deserialize<'a>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

pub struct FileKeyStore {
    path: PathBuf,
}

impl FileKeyStore {
    pub fn new(path: PathBuf) -> Self {
        FileKeyStore { path }
    }
}

impl KeyStore for FileKeyStore {
    fn load(&self) -> Option<SealKeys> {
        read_json(&self.path)
    }
    fn save(&self, keys: &SealKeys) -> Res<()> {
        write_json(&self.path, keys)
    }
    fn clear(&self) -> Res<()> {
        // O temporário fica para trás se o PC desligar no meio da gravação.
        remove_if_there(&temp_of(&self.path))?;
        remove_if_there(&self.path)
    }
}

/// Pastas que o usuário apontou quando a padrão não serve.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ChosenFolders {
    pub vodka: Option<PathBuf>,
    pub victory: Option<PathBuf>,
}

impl ChosenFolders {
    pub fn load(path: &Path) -> Self {
        read_json(path).unwrap_or_default()
    }
    pub fn save(&self, path: &Path) -> Res<()> {
        write_json(path, self)
    }
    pub fn get(&self, target: Target) -> Option<&PathBuf> {
        match target {
            Target::Vodka => self.vodka.as_ref(),
            Target::Victory => self.victory.as_ref(),
        }
    }
    pub fn set(&mut self, target: Target, folder: PathBuf) {
        match target {
            Target::Vodka => self.vodka = Some(folder),
            Target::Victory => self.victory = Some(folder),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::asav::fixtures::fake_keys;

    #[test]
    fn keys_are_kept_and_can_be_forgotten() {
        let t = tempfile::tempdir().unwrap();
        let s = FileKeyStore::new(t.path().join("gta6/chaves.json"));
        assert!(s.load().is_none());
        s.clear().unwrap();
        s.save(&fake_keys()).unwrap();
        assert!(s.load() == Some(fake_keys()));
        fs::write(t.path().join("gta6/chaves.json.tmp"), b"resto").unwrap();
        s.clear().unwrap();
        assert!(s.load().is_none());
        assert_eq!(
            fs::read_dir(t.path().join("gta6")).unwrap().count(),
            0,
            "nenhum resto com as chaves"
        );
    }

    #[test]
    fn chosen_folder_is_remembered_per_target() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("pastas.json");
        let mut c = ChosenFolders::load(&p);
        c.set(Target::Vodka, "D:/V".into());
        c.save(&p).unwrap();
        let c = ChosenFolders::load(&p);
        assert_eq!(c.get(Target::Vodka), Some(&PathBuf::from("D:/V")));
        assert_eq!(c.get(Target::Victory), None);
    }
}
