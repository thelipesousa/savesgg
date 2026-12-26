//! Os saves deste PC no disco.

use std::fs;
use std::io::Read;
use std::path::Path;

use chrono::{DateTime, Utc};

use super::atomic::write_atomic;
use crate::CoreError;
use crate::backup::application::ports::SaveFiles;

/// Erros de compartilhamento do Windows (arquivo aberto por outro processo).
fn is_locked(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(32) | Some(33))
}

fn open_original(path: &Path) -> Result<fs::File, CoreError> {
    fs::File::open(path).map_err(|e| lock_or_io(path, e))
}

/// Lê o arquivo em blocos (sem carregar tudo na memória), mandando cada bloco para
/// `sink`. Devolve (tamanho, BLAKE3).
pub fn stream_file(
    path: &Path,
    mut sink: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> Result<(u64, String), CoreError> {
    let mut f = open_original(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut size = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|e| lock_or_io(path, e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        sink(&buf[..n])?;
        size += n as u64;
    }
    Ok((size, hasher.finalize().to_hex().to_string()))
}

fn lock_or_io(path: &Path, e: std::io::Error) -> CoreError {
    if is_locked(&e) {
        CoreError::FileLocked(path.to_path_buf())
    } else {
        e.into()
    }
}

pub struct FsSaveFiles;

impl SaveFiles for FsSaveFiles {
    fn fingerprint(&self, path: &Path) -> Result<(u64, String), CoreError> {
        stream_file(path, |_| Ok(()))
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn drive_exists(&self, path: &Path) -> bool {
        let s = path.to_string_lossy().replace('\\', "/");
        match s.split_once('/') {
            Some((drive, _)) if !drive.is_empty() => Path::new(&format!("{drive}/")).exists(),
            _ => false,
        }
    }

    fn modified(&self, path: &Path) -> Option<DateTime<Utc>> {
        let time = path.metadata().ok()?.modified().ok()?;
        Some(DateTime::<Utc>::from(time))
    }

    fn check_writable(&self, path: &Path) -> Result<(), CoreError> {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .map(|_| ())
            .map_err(|e| lock_or_io(path, e))
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
        path.parent().map_or(Ok(()), fs::create_dir_all)?;
        write_atomic(path, bytes)
    }

    fn pc_name(&self) -> String {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }
}
