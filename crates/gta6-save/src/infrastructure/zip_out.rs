//! Grava arquivos num zip e confere lendo de volta.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::source::FileSource;
use crate::application::ports::{RawFile, Res, SaveSource};
use crate::domain::SaveError;

/// Grava ao lado e troca de nome só depois de conferir: nunca fica um zip pela metade.
pub fn write_zip(path: &Path, files: &[RawFile]) -> Res<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let done = write_and_check(&temp, files).and_then(|()| Ok(fs::rename(&temp, path)?));
    if done.is_err() {
        let _ = fs::remove_file(&temp);
    }
    done
}

fn write_and_check(path: &Path, files: &[RawFile]) -> Res<()> {
    let zip_error = |e: zip::result::ZipError| SaveError::Io(std::io::Error::other(e));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut w = zip::ZipWriter::new(fs::File::create(path)?);
    // O Victory espera encontrar também as pastas dentro do zip.
    let dirs: BTreeSet<&str> = files
        .iter()
        .flat_map(|f| f.name.match_indices('/').map(|(i, _)| &f.name[..=i]))
        .collect();
    for d in dirs {
        w.add_directory(d, options).map_err(zip_error)?;
    }
    for f in files {
        w.start_file(f.name.as_str(), options).map_err(zip_error)?;
        w.write_all(&f.data)?;
    }
    w.finish().map_err(zip_error)?.sync_all()?;
    match FileSource::default().read(path)? == files {
        true => Ok(()),
        false => Err(SaveError::BackupFailed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_has_folders_and_reads_back_the_same() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.zip");
        let files = [RawFile {
            name: "saves/x/0".into(),
            data: vec![7; 5000],
        }];
        write_zip(&p, &files).unwrap();
        assert_eq!(FileSource::default().read(&p).unwrap(), files);
        let mut z = zip::ZipArchive::new(fs::File::open(&p).unwrap()).unwrap();
        assert!(z.by_name("saves/x/").unwrap().is_dir());
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
    }

    #[test]
    fn failure_keeps_the_zip_that_was_there() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.zip");
        fs::write(&p, b"antigo").unwrap();
        // Este nome não sobrevive à leitura: a conferência falha.
        let bad = [RawFile {
            name: "../x".into(),
            data: vec![1],
        }];
        assert!(write_zip(&p, &bad).is_err());
        assert_eq!(fs::read(&p).unwrap(), b"antigo");
        assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
    }
}
