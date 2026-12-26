//! Leitura segura de saves a partir de um arquivo zip em memória ou de uma pasta local.

use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::Path;

use zip::ZipArchive;

use crate::application::ports::{RawFile, Res, SaveSource};
use crate::domain::SaveError;

const DEFAULT_MAX_FILES: usize = 2_000;
const DEFAULT_MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const DEFAULT_MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
const MAX_DIR_DEPTH: usize = 8;

/// Limites de segurança contra arquivos gigantes ou bombas de descompactação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_files: usize,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_files: DEFAULT_MAX_FILES,
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_total_bytes: DEFAULT_MAX_TOTAL_BYTES,
        }
    }
}

/// Origem de saves em disco (arquivo `.zip` lido em memória ou pasta percorrida sem links).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileSource {
    pub limits: Limits,
}

impl SaveSource for FileSource {
    fn read(&self, path: &Path) -> Res<Vec<RawFile>> {
        let meta = fs::symlink_metadata(path)?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            return Ok(Vec::new());
        }
        if ft.is_file() {
            return self.read_zip_file(path, &meta);
        }
        if ft.is_dir() {
            return self.read_directory(path);
        }
        Ok(Vec::new())
    }
}

impl FileSource {
    fn read_zip_file(&self, path: &Path, meta: &fs::Metadata) -> Res<Vec<RawFile>> {
        if meta.len() > self.limits.max_total_bytes {
            return Err(SaveError::TooBig);
        }

        // Lê o próprio zip com limite real para evitar estouro caso o arquivo cresça durante a leitura.
        let file = File::open(path)?;
        let mut zip_bytes = Vec::new();
        let archive_cap = self.limits.max_total_bytes.saturating_add(1);
        file.take(archive_cap).read_to_end(&mut zip_bytes)?;
        if (zip_bytes.len() as u64) > self.limits.max_total_bytes {
            return Err(SaveError::TooBig);
        }

        self.read_zip_bytes(&zip_bytes)
    }

    fn read_zip_bytes(&self, zip_bytes: &[u8]) -> Res<Vec<RawFile>> {
        let reader = Cursor::new(zip_bytes);
        let mut archive = ZipArchive::new(reader).map_err(|_| SaveError::BadZip)?;
        let mut files = Vec::new();
        let mut total_bytes: u64 = 0;

        for idx in 0..archive.len() {
            let entry = archive.by_index(idx).map_err(|_| SaveError::BadZip)?;
            if entry.is_dir() {
                continue;
            }
            let raw_name = entry.name().map_err(|_| SaveError::BadZip)?;
            let Some(normalized_name) = normalize_zip_name(&raw_name) else {
                continue;
            };

            if files.len() >= self.limits.max_files {
                return Err(SaveError::TooBig);
            }

            // Nunca confia no tamanho declarado no cabeçalho do zip; limita os bytes descompactados.
            let remaining_total = self.limits.max_total_bytes.saturating_sub(total_bytes);
            let max_entry_bytes = self.limits.max_file_bytes.min(remaining_total);
            let read_cap = max_entry_bytes.saturating_add(1);

            let mut entry_bytes = Vec::new();
            entry
                .take(read_cap)
                .read_to_end(&mut entry_bytes)
                .map_err(|_| SaveError::BadZip)?;

            if (entry_bytes.len() as u64) > max_entry_bytes {
                return Err(SaveError::TooBig);
            }

            total_bytes = total_bytes.saturating_add(entry_bytes.len() as u64);
            files.push(RawFile {
                name: normalized_name,
                data: entry_bytes,
            });
        }

        Ok(files)
    }

    fn read_directory(&self, root: &Path) -> Res<Vec<RawFile>> {
        let mut walker = WalkState {
            limits: self.limits,
            files: Vec::new(),
            total_bytes: 0,
        };
        walker.walk(root, "", 0)?;
        Ok(walker.files)
    }
}

struct WalkState {
    limits: Limits,
    files: Vec<RawFile>,
    total_bytes: u64,
}

impl WalkState {
    fn walk(&mut self, dir: &Path, prefix: &str, depth: usize) -> Res<()> {
        if depth >= MAX_DIR_DEPTH {
            return Ok(());
        }

        // Ordena por nome em cada nível para garantir leitura determinística em qualquer sistema.
        let mut entries = Vec::new();
        for entry_res in fs::read_dir(dir)? {
            let entry = entry_res?;
            let Ok(entry_name) = entry.file_name().into_string() else {
                continue;
            };
            entries.push((entry_name, entry.path()));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));

        for (entry_name, entry_path) in entries {
            let meta = fs::symlink_metadata(&entry_path)?;
            let ft = meta.file_type();
            // No Windows isto inclui as junctions, mas não as pastas do OneDrive.
            if ft.is_symlink() {
                continue;
            }

            let rel_name = if prefix.is_empty() {
                entry_name
            } else {
                format!("{prefix}/{entry_name}")
            };

            if ft.is_dir() {
                self.walk(&entry_path, &rel_name, depth + 1)?;
            } else if ft.is_file() {
                self.add_file(&entry_path, &meta, rel_name)?;
            }
        }

        Ok(())
    }

    fn add_file(&mut self, path: &Path, meta: &fs::Metadata, rel_name: String) -> Res<()> {
        if self.files.len() >= self.limits.max_files {
            return Err(SaveError::TooBig);
        }

        let remaining_total = self.limits.max_total_bytes.saturating_sub(self.total_bytes);
        let max_entry_bytes = self.limits.max_file_bytes.min(remaining_total);
        if meta.len() > max_entry_bytes {
            return Err(SaveError::TooBig);
        }

        let file = File::open(path)?;
        let mut entry_bytes = Vec::new();
        let read_cap = max_entry_bytes.saturating_add(1);
        file.take(read_cap).read_to_end(&mut entry_bytes)?;

        if (entry_bytes.len() as u64) > max_entry_bytes {
            return Err(SaveError::TooBig);
        }

        self.total_bytes = self.total_bytes.saturating_add(entry_bytes.len() as u64);
        self.files.push(RawFile {
            name: rel_name,
            data: entry_bytes,
        });
        Ok(())
    }
}

fn has_drive_prefix(segment: &str) -> bool {
    match segment.as_bytes() {
        [drive, b':', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

fn normalize_zip_name(raw: &str) -> Option<String> {
    let normalized = raw.replace('\\', "/");
    if normalized.is_empty()
        || normalized.starts_with('/')
        || normalized.ends_with('/')
        || normalized.contains('\0')
        || has_drive_prefix(&normalized)
    {
        return None;
    }

    let mut parts = Vec::new();
    for part in normalized.split('/') {
        if part == ".." || has_drive_prefix(part) {
            return None;
        }
        if part.is_empty() || part == "." {
            continue;
        }
        parts.push(part);
    }

    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::tempdir;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    struct RawZipEntry<'a> {
        name: &'a str,
        data: &'a [u8],
        flags: u16,
        crc_override: Option<u32>,
    }

    // Monta um zip Stored bruto para testar nomes maliciosos, criptografia e corrupção de CRC.
    fn build_raw_zip(entries: &[RawZipEntry<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut offsets = Vec::with_capacity(entries.len());

        for entry in entries {
            let offset = out.len() as u32;
            let crc = entry.crc_override.unwrap_or_else(|| crc32_ieee(entry.data));
            let size = entry.data.len() as u32;
            let name_len = entry.name.len() as u16;
            offsets.push((offset, crc));

            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&entry.flags.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(entry.name.as_bytes());
            out.extend_from_slice(entry.data);
        }

        let cd_offset = out.len() as u32;
        for (entry, &(offset, crc)) in entries.iter().zip(offsets.iter()) {
            let size = entry.data.len() as u32;
            let name_len = entry.name.len() as u16;
            let ext_attr: u32 = if entry.name.ends_with('/') { 0x10 } else { 0 };

            out.extend_from_slice(b"PK\x01\x02");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&entry.flags.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&ext_attr.to_le_bytes());
            out.extend_from_slice(&offset.to_le_bytes());
            out.extend_from_slice(entry.name.as_bytes());
        }

        let cd_size = (out.len() as u32) - cd_offset;
        let count = entries.len() as u16;
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn plain_entry<'a>(name: &'a str, data: &'a [u8]) -> RawZipEntry<'a> {
        RawZipEntry {
            name,
            data,
            flags: 0,
            crc_override: None,
        }
    }

    fn crc32_ieee(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    fn write_deflated_zip(path: &Path, files: &[(&str, &[u8])], dirs: &[&str]) {
        let file = File::create(path).unwrap();
        let mut writer = ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated);

        for &dir_name in dirs {
            writer.add_directory(dir_name, opts).unwrap();
        }
        for &(name, content) in files {
            writer.start_file(name, opts).unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn default_limits_match_specification() {
        let src = FileSource::default();
        assert_eq!(src.limits.max_files, 2_000);
        assert_eq!(src.limits.max_file_bytes, 64 * 1024 * 1024);
        assert_eq!(src.limits.max_total_bytes, 256 * 1024 * 1024);
    }

    #[test]
    fn reads_valid_deflated_zip_in_memory_and_skips_folders() {
        let dir = tempdir().unwrap();
        let zip_path = dir.path().join("saves.zip");
        let entries = [
            ("SARC0000/0", b"payload-zero".as_slice()),
            ("SARC0000/manifest", b"meta".as_slice()),
        ];
        write_deflated_zip(&zip_path, &entries, &["SARC0000/", "empty/"]);

        let files = FileSource::default().read(&zip_path).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "SARC0000/0");
        assert_eq!(files[0].data, b"payload-zero");
        assert_eq!(files[1].name, "SARC0000/manifest");
        assert_eq!(files[1].data, b"meta");
    }

    #[test]
    fn normalizes_backslashes_and_ignores_unsafe_zip_names() {
        let dir = tempdir().unwrap();
        let zip_path = dir.path().join("names.zip");
        let raw = build_raw_zip(&[
            plain_entry("", b"empty"),
            plain_entry("/abs/save.bin", b"abs"),
            plain_entry("\\unc\\save.bin", b"unc"),
            plain_entry("../escape.bin", b"up1"),
            plain_entry("saves/../escape.bin", b"up2"),
            plain_entry("saves/..", b"up3"),
            plain_entry("..", b"up4"),
            plain_entry("C:\\Users\\save.bin", b"drive1"),
            plain_entry("C:/Users/save.bin", b"drive2"),
            plain_entry("d:relative.bin", b"drive3"),
            plain_entry("folder/", b""),
            plain_entry("ps5\\SARC0001\\0", b"good-save"),
        ]);
        fs::write(&zip_path, raw).unwrap();

        let files = FileSource::default().read(&zip_path).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "ps5/SARC0001/0");
        assert_eq!(files[0].data, b"good-save");
    }

    #[test]
    fn rejects_invalid_corrupted_and_encrypted_zips() {
        let dir = tempdir().unwrap();
        let src = FileSource::default();

        let garbage_path = dir.path().join("garbage.zip");
        fs::write(&garbage_path, b"not a zip archive").unwrap();
        assert!(matches!(src.read(&garbage_path), Err(SaveError::BadZip)));

        let bad_crc_path = dir.path().join("corrupted.zip");
        let bad_crc = build_raw_zip(&[RawZipEntry {
            name: "SARC0000/0",
            data: b"real-bytes",
            flags: 0,
            crc_override: Some(0xDEAD_BEEF),
        }]);
        fs::write(&bad_crc_path, bad_crc).unwrap();
        assert!(matches!(src.read(&bad_crc_path), Err(SaveError::BadZip)));

        let encrypted_path = dir.path().join("encrypted.zip");
        let encrypted = build_raw_zip(&[RawZipEntry {
            name: "SARC0000/0",
            data: &[0xAA; 16],
            flags: 0x0001,
            crc_override: None,
        }]);
        fs::write(&encrypted_path, encrypted).unwrap();
        assert!(matches!(src.read(&encrypted_path), Err(SaveError::BadZip)));
    }

    #[test]
    fn rejects_zip_bomb_when_uncompressed_bytes_exceed_file_limit() {
        let dir = tempdir().unwrap();
        let zip_path = dir.path().join("bomb.zip");
        // 8 KiB de zeros comprimem para poucas dezenas de bytes no disco.
        let bomb_payload = vec![0u8; 8 * 1024];
        write_deflated_zip(&zip_path, &[("bomb.bin", &bomb_payload)], &[]);
        assert!(fs::metadata(&zip_path).unwrap().len() < 512);

        let src = FileSource {
            limits: Limits {
                max_files: 10,
                max_file_bytes: 1024,
                max_total_bytes: 4096,
            },
        };
        assert!(matches!(src.read(&zip_path), Err(SaveError::TooBig)));
    }

    #[test]
    fn rejects_zip_exceeding_total_uncompressed_or_archive_file_limit() {
        let dir = tempdir().unwrap();
        let total_zip = dir.path().join("total.zip");
        let chunk = vec![b'A'; 900];
        let entries = [("a.bin", chunk.as_slice()), ("b.bin", chunk.as_slice())];
        write_deflated_zip(&total_zip, &entries, &[]);

        let src = FileSource {
            limits: Limits {
                max_files: 10,
                max_file_bytes: 1000,
                max_total_bytes: 1500,
            },
        };
        assert!(matches!(src.read(&total_zip), Err(SaveError::TooBig)));

        // Arquivo zip em si maior que max_total_bytes também deve falhar antes de abrir.
        let tiny_budget_src = FileSource {
            limits: Limits {
                max_files: 10,
                max_file_bytes: 10,
                max_total_bytes: 10,
            },
        };
        assert!(matches!(
            tiny_budget_src.read(&total_zip),
            Err(SaveError::TooBig)
        ));
    }

    #[test]
    fn rejects_zip_when_valid_file_count_exceeds_limit() {
        let dir = tempdir().unwrap();
        let zip_path = dir.path().join("many.zip");
        let raw = build_raw_zip(&[
            plain_entry("../ignored.bin", b"skip"),
            plain_entry("dir/", b""),
            plain_entry("one.bin", b"1"),
            plain_entry("two.bin", b"2"),
            plain_entry("three.bin", b"3"),
        ]);
        fs::write(&zip_path, raw).unwrap();

        let src = FileSource {
            limits: Limits {
                max_files: 2,
                max_file_bytes: 1024,
                max_total_bytes: 4096,
            },
        };
        assert!(matches!(src.read(&zip_path), Err(SaveError::TooBig)));
    }

    #[test]
    fn reads_directory_with_subfolders_in_deterministic_order() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("slot_b")).unwrap();
        fs::create_dir_all(root.join("slot_a/inner")).unwrap();
        fs::write(root.join("z_root.bin"), b"z").unwrap();
        fs::write(root.join("slot_b/1"), b"b1").unwrap();
        fs::write(root.join("slot_a/inner/0"), b"a0").unwrap();
        fs::write(root.join("a_root.bin"), b"a").unwrap();

        let files = FileSource::default().read(root).unwrap();
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            ["a_root.bin", "slot_a/inner/0", "slot_b/1", "z_root.bin"]
        );
    }

    #[test]
    fn enforces_max_directory_depth_of_eight() {
        let dir = tempdir().unwrap();
        let d7 = dir.path().join("d1/d2/d3/d4/d5/d6/d7");
        let d8 = d7.join("d8");
        fs::create_dir_all(&d8).unwrap();
        fs::write(d7.join("depth_eight.bin"), b"ok").unwrap();
        fs::write(d8.join("depth_nine.bin"), b"too-deep").unwrap();

        let files = FileSource::default().read(dir.path()).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "d1/d2/d3/d4/d5/d6/d7/depth_eight.bin");
    }

    #[test]
    fn enforces_limits_when_reading_directories() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("a.bin"), b"12345").unwrap();
        fs::write(dir.path().join("b.bin"), b"67890").unwrap();

        let max_files_src = FileSource {
            limits: Limits {
                max_files: 1,
                max_file_bytes: 100,
                max_total_bytes: 100,
            },
        };
        assert!(matches!(
            max_files_src.read(dir.path()),
            Err(SaveError::TooBig)
        ));

        let max_file_src = FileSource {
            limits: Limits {
                max_files: 10,
                max_file_bytes: 4,
                max_total_bytes: 100,
            },
        };
        assert!(matches!(
            max_file_src.read(dir.path()),
            Err(SaveError::TooBig)
        ));

        let max_total_src = FileSource {
            limits: Limits {
                max_files: 10,
                max_file_bytes: 5,
                max_total_bytes: 8,
            },
        };
        assert!(matches!(
            max_total_src.read(dir.path()),
            Err(SaveError::TooBig)
        ));
    }

    #[test]
    fn does_not_follow_links_out_of_the_folder() {
        let outside = tempdir().unwrap();
        fs::write(outside.path().join("secret.bin"), b"outside").unwrap();

        let root = tempdir().unwrap();
        fs::write(root.path().join("keep.bin"), b"inside").unwrap();

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path(), root.path().join("linked_dir")).unwrap();
            std::os::unix::fs::symlink(
                outside.path().join("secret.bin"),
                root.path().join("linked_file.bin"),
            )
            .unwrap();
        }

        #[cfg(windows)]
        {
            // A junction não pede permissão: este caso sempre é testado.
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(root.path().join("junction"))
                .arg(outside.path())
                .output()
                .unwrap();
            assert!(made.status.success());
            // Em máquinas Windows sem Modo de Desenvolvedor o SO nega criação de symlink (erro 1314).
            let _ =
                std::os::windows::fs::symlink_dir(outside.path(), root.path().join("linked_dir"));
            let _ = std::os::windows::fs::symlink_file(
                outside.path().join("secret.bin"),
                root.path().join("linked_file.bin"),
            );
        }

        let files = FileSource::default().read(root.path()).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "keep.bin");
    }

    #[test]
    fn returns_io_error_when_source_path_does_not_exist() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("missing_save.zip");
        let err = FileSource::default().read(&missing).unwrap_err();
        assert!(matches!(err, SaveError::Io(_)));
    }
}
