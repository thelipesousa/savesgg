//! Cópias de segurança (`<id>.zip`) e registros das conversões (`<id>.json`).
//! Nada aqui é apagado sozinho: é o que permite desfazer.

use std::fs;
use std::path::PathBuf;

use super::source::FileSource;
use super::store::write_json;
use super::zip_out::write_zip;
use crate::application::ports::{RawFile, Record, Res, SafetyStore, SaveSource};
use crate::domain::SaveError;

pub struct DiskSafety {
    dir: PathBuf,
}

impl DiskSafety {
    pub fn new(dir: PathBuf) -> Self {
        DiskSafety { dir }
    }
    fn zip(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.zip"))
    }
    fn json(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }
}

impl SafetyStore for DiskSafety {
    fn backup(&self, id: &str, files: &[RawFile]) -> Res<()> {
        fs::create_dir_all(&self.dir)?;
        write_zip(&self.zip(id), files)
    }

    fn has_backup(&self, id: &str) -> bool {
        self.zip(id).exists()
    }

    fn read_backup(&self, id: &str) -> Res<Vec<RawFile>> {
        FileSource::default()
            .read(&self.zip(id))
            .map_err(|_| SaveError::BackupFailed)
    }

    fn write_record(&self, record: &Record) -> Res<()> {
        write_json(&self.json(&record.id), record)
    }

    fn discard_record(&self, id: &str) -> Res<()> {
        Ok(fs::remove_file(self.json(id))?)
    }

    fn records(&self) -> Vec<Record> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut out: Vec<Record> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .filter_map(|p| {
                let r: Record = serde_json::from_slice(&fs::read(&p).ok()?).ok()?;
                // O id vira nome de arquivo: só vale o do próprio arquivo.
                (p.file_stem()?.to_str()? == r.id).then_some(r)
            })
            .collect();
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::ports::Target;
    use chrono::DateTime;

    fn record(id: &str, at: i64) -> Record {
        Record {
            id: id.into(),
            created_at: DateTime::from_timestamp(at, 0).unwrap(),
            target: Target::Vodka,
            folder: "X".into(),
            slots: vec![],
            undone: false,
        }
    }

    #[test]
    fn records_come_back_newest_first_and_bad_files_are_ignored() {
        let t = tempfile::tempdir().unwrap();
        let s = DiskSafety::new(t.path().join("backups"));
        assert!(s.records().is_empty());
        s.backup("a", &[]).unwrap();
        s.write_record(&record("a", 1)).unwrap();
        s.write_record(&record("b", 2)).unwrap();
        fs::write(t.path().join("backups/c.json"), b"{").unwrap();
        fs::copy(
            t.path().join("backups/a.json"),
            t.path().join("backups/d.json"),
        )
        .unwrap();
        let ids: Vec<String> = s.records().into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["b", "a"]);
        s.discard_record("b").unwrap();
        assert_eq!(s.records().len(), 1);
    }

    #[test]
    fn backup_reads_back_and_a_damaged_one_is_refused() {
        let t = tempfile::tempdir().unwrap();
        let s = DiskSafety::new(t.path().into());
        let files = vec![RawFile {
            name: "a/v1/0".into(),
            data: vec![1, 2],
        }];
        s.backup("x", &files).unwrap();
        s.backup("vazio", &[]).unwrap();
        assert_eq!(s.read_backup("x").unwrap(), files);
        assert!(s.read_backup("vazio").unwrap().is_empty());
        fs::write(t.path().join("x.zip"), b"nada").unwrap();
        assert!(matches!(s.read_backup("x"), Err(SaveError::BackupFailed)));
    }
}
