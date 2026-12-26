//! Grava os saves prontos para o PS5: um zip por save e as instruções.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::zip_out::write_zip;
use crate::application::export_ps5::Ps5Package;
use crate::application::ports::Res;

const HOW_TO: &str = include_str!("how-to-send.txt");
pub const HOW_TO_NAME: &str = "COMO ENVIAR AO PS5.txt";

#[derive(Debug)]
pub struct Written {
    pub folder: PathBuf,
    pub files: Vec<String>,
}

/// Cria uma pasta nova em `parent`. Se algo falhar, ela sai inteira.
pub fn write_packages(parent: &Path, packages: &[Ps5Package]) -> Res<Written> {
    let folder = new_folder(parent)?;
    let files = write_all(&folder, packages);
    if files.is_err() {
        let _ = fs::remove_dir_all(&folder);
    }
    Ok(Written {
        files: files?,
        folder,
    })
}

fn write_all(folder: &Path, packages: &[Ps5Package]) -> Res<Vec<String>> {
    let mut names = Vec::new();
    for p in packages {
        let name = if p.autosave {
            "Automatico.zip".to_string()
        } else {
            format!("{}.zip", p.slot)
        };
        write_zip(&folder.join(&name), &p.files)?;
        names.push(name);
    }
    fs::write(folder.join(HOW_TO_NAME), HOW_TO.replace('\n', "\r\n"))?;
    Ok(names)
}

/// Nunca reaproveita uma pasta que já existe: não mistura saves de vezes diferentes.
fn new_folder(parent: &Path) -> Res<PathBuf> {
    let mut n = 1;
    loop {
        let name = match n {
            1 => "GTA 6 para PS5".to_string(),
            n => format!("GTA 6 para PS5 ({n})"),
        };
        let folder = parent.join(name);
        match fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::ports::RawFile;

    fn package(slot: &str, autosave: bool, name: &str) -> Ps5Package {
        Ps5Package {
            slot: slot.into(),
            autosave,
            files: vec![RawFile {
                name: name.into(),
                data: vec![1],
            }],
        }
    }

    #[test]
    fn each_save_has_its_zip_and_a_new_folder_every_time() {
        let t = tempfile::tempdir().unwrap();
        let p = [
            package("SARC0000", false, "a/x"),
            package("SARC0015", true, "b/x"),
        ];
        let first = write_packages(t.path(), &p).unwrap();
        assert_eq!(first.files, ["SARC0000.zip", "Automatico.zip"]);
        assert!(first.folder.join(HOW_TO_NAME).is_file());
        assert_ne!(write_packages(t.path(), &p).unwrap().folder, first.folder);
    }

    #[test]
    fn failure_leaves_nothing_behind() {
        let t = tempfile::tempdir().unwrap();
        let p = [
            package("SARC0000", false, "a/x"),
            package("SARC0001", false, "../x"),
        ];
        assert!(write_packages(t.path(), &p).is_err());
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 0);
    }
}
