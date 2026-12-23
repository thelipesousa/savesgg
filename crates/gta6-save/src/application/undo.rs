//! Desfazer uma conversão, trocando só os espaços que ela mudou.
//!
//! O save antigo volta como uma versão nova, acima da atual: é a de maior número que o
//! jogo abre, e assim a troca é um único renomear, sem apagar nada antes.

use std::collections::BTreeMap;

use serde::Serialize;

use super::convert::hash;
use super::ports::{ProcessProbe, RawFile, Record, Res, SafetyStore, SlotStore, VersionFiles};
use crate::domain::SaveError;
use crate::domain::container::{folder_name, is_complete, version_number};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UndoPreview {
    /// Mudaram depois da conversão: o usuário jogou.
    pub changed: Vec<String>,
    /// Não existiam antes: saem do jogo.
    pub removed: Vec<String>,
}

pub fn find_record(safety: &dyn SafetyStore, id: &str) -> Res<Record> {
    safety
        .records()
        .into_iter()
        .find(|r| r.id == id && !r.undone)
        .ok_or(SaveError::NothingToUndo)
}

pub fn preview(
    record: &Record,
    store: &dyn SlotStore,
    safety: &dyn SafetyStore,
) -> Res<UndoPreview> {
    let now = store.containers()?;
    let backup = safety.read_backup(&record.id)?;
    // Igual ao de antes: o zip do Victory não foi importado, ou o desfazer parou no meio.
    let untouched = |name: &str, data: &Vec<u8>| {
        previous_files(&backup, name).is_some_and(|f| f.get("0") == Some(data))
    };
    let current = |name: &str| {
        now.iter()
            .find(|c| c.name == name)
            .and_then(|c| c.files.get("0"))
    };
    Ok(UndoPreview {
        changed: record
            .slots
            .iter()
            .filter(|s| {
                current(&s.name)
                    .is_some_and(|d| hash(d) != s.converted_hash && !untouched(&s.name, d))
            })
            .map(|s| s.name.clone())
            .collect(),
        removed: record
            .slots
            .iter()
            .filter(|s| !s.existed && current(&s.name).is_some())
            .map(|s| s.name.clone())
            .collect(),
    })
}

/// A versão completa de maior número deste save dentro da cópia de segurança.
fn previous_files(backup: &[RawFile], name: &str) -> Option<VersionFiles> {
    let folder = folder_name(name);
    let mut versions: BTreeMap<u64, VersionFiles> = BTreeMap::new();
    for f in backup {
        let parts: Vec<&str> = f.name.split('/').collect();
        if let [dir, version, file] = parts[..]
            && dir.eq_ignore_ascii_case(&folder)
            && let Some(v) = version_number(version)
        {
            versions
                .entry(v)
                .or_default()
                .insert(file.to_string(), f.data.clone());
        }
    }
    versions
        .into_values()
        .rev()
        .find(|files| is_complete(name, files))
}

/// Uma tentativa nova nunca escreve por cima da cópia da anterior: se aquela parou no
/// meio, é nela que está o progresso feito depois da conversão.
fn undo_backup_id(safety: &dyn SafetyStore, id: &str) -> String {
    let base = format!("{id}-antes-de-desfazer");
    let mut name = base.clone();
    let mut n = 1;
    while safety.has_backup(&name) {
        n += 1;
        name = format!("{base}-{n}");
    }
    name
}

pub fn undo(
    mut record: Record,
    store: &dyn SlotStore,
    safety: &dyn SafetyStore,
    probe: &dyn ProcessProbe,
) -> Res<()> {
    record.target.ensure_closed(probe)?;
    let backup = safety.read_backup(&record.id)?;
    // Tudo é conferido antes de mudar o primeiro save.
    let mut plan = Vec::new();
    for s in &record.slots {
        let files = match s.existed {
            true => Some(previous_files(&backup, &s.name).ok_or(SaveError::BackupFailed)?),
            false => None,
        };
        plan.push((s.name.as_str(), files));
    }
    let existing = store.containers()?;
    // O progresso feito depois da conversão fica guardado aqui.
    safety.backup(&undo_backup_id(safety, &record.id), &store.all_files()?)?;
    record.target.ensure_closed(probe)?;
    for (name, files) in plan {
        let current = existing.iter().find(|c| c.name == name);
        match files {
            // Já está como antes (Victory sem importar, ou nova tentativa depois de falha).
            Some(f) if current.is_some_and(|c| c.files == f) => {}
            Some(f) => {
                store.install(name, &f)?;
            }
            None if current.is_some() => store.remove(name)?,
            None => {}
        }
    }
    record.undone = true;
    safety.write_record(&record)
}

#[cfg(test)]
mod tests {
    use super::super::convert::convert_into_folder;
    use super::super::fakes::*;
    use super::super::inspect::find_saves;
    use super::*;
    use crate::domain::asav::fixtures::*;
    use crate::domain::container::version_files;
    use std::path::Path;

    struct Setup {
        store: FakeStore,
        safety: FakeSafety,
        before: VersionFiles,
    }

    /// SARC0000 já existia; SARC0001 é novo.
    fn converted() -> Setup {
        let log = Log::default();
        let store = FakeStore::with(&log, &[("SARC0000", 4), ("Player", 2)]);
        let before = store.files_of("SARC0000").unwrap();
        let safety = FakeSafety::new(&log);
        let k = fake_keys();
        let files: Vec<RawFile> = ["SARC0000", "SARC0001"]
            .iter()
            .map(|s| RawFile {
                name: s.to_string(),
                data: fake_save(&k, 1, s, "novo", 50),
            })
            .collect();
        let f = find_saves(&files, Some(&k)).unwrap();
        let slots = vec!["SARC0000".to_string(), "SARC0001".to_string()];
        convert_into_folder(
            &request(&f, &slots),
            Path::new("X"),
            &store,
            &safety,
            &FakeProbe(false),
        )
        .unwrap();
        Setup {
            store,
            safety,
            before,
        }
    }

    #[test]
    fn undo_brings_the_old_save_back_and_removes_the_new_one() {
        let s = converted();
        let r = s.safety.records().remove(0);
        undo(r, &s.store, &s.safety, &FakeProbe(false)).unwrap();
        assert_eq!(s.store.files_of("SARC0000").unwrap(), s.before);
        assert_eq!(s.store.version_of("SARC0000"), Some(6));
        assert_eq!(s.store.version_of("SARC0001"), None);
        assert_eq!(s.store.version_of("Player"), Some(2));
        let id = s.safety.records()[0].id.clone();
        assert!(matches!(
            find_record(&s.safety, &id),
            Err(SaveError::NothingToUndo)
        ));
    }

    #[test]
    fn preview_tells_what_was_played_after_the_conversion() {
        let s = converted();
        let r = s.safety.records().remove(0);
        let p = preview(&r, &s.store, &s.safety).unwrap();
        assert_eq!(p.changed, Vec::<String>::new());
        assert_eq!(p.removed, ["SARC0001"]);

        let played = fake_save(&fake_keys(), 2, "SARC0000", "joguei", 99);
        s.store
            .install("SARC0000", &version_files("SARC0000", &played))
            .unwrap();
        assert_eq!(
            preview(&r, &s.store, &s.safety).unwrap().changed,
            ["SARC0000"]
        );
        undo(r.clone(), &s.store, &s.safety, &FakeProbe(false)).unwrap();
        let kept = s
            .safety
            .read_backup(&format!("{}-antes-de-desfazer", r.id))
            .unwrap();
        assert!(kept.iter().any(|f| f.data == played));
    }

    #[test]
    fn undo_with_the_game_open_changes_nothing() {
        let s = converted();
        let r = s.safety.records().remove(0);
        assert!(undo(r, &s.store, &s.safety, &FakeProbe(true)).is_err());
        assert_eq!(s.store.version_of("SARC0000"), Some(5));
    }

    #[test]
    fn undo_can_be_repeated_after_stopping_in_the_middle() {
        let s = converted();
        let r = s.safety.records().remove(0);
        s.store.install("SARC0000", &s.before).unwrap();
        undo(r, &s.store, &s.safety, &FakeProbe(false)).unwrap();
        assert_eq!(s.store.version_of("SARC0000"), Some(6));
        assert_eq!(s.store.version_of("SARC0001"), None);
    }

    #[test]
    fn second_try_keeps_the_copy_made_by_the_first() {
        let s = converted();
        let r = s.safety.records().remove(0);
        let played = fake_save(&fake_keys(), 2, "SARC0001", "joguei", 99);
        s.store
            .install("SARC0001", &version_files("SARC0001", &played))
            .unwrap();
        // A primeira tentativa guardou a cópia, tirou o SARC0001 e parou.
        let first = format!("{}-antes-de-desfazer", r.id);
        s.safety
            .backup(&first, &s.store.all_files().unwrap())
            .unwrap();
        s.store.remove("SARC0001").unwrap();
        undo(r, &s.store, &s.safety, &FakeProbe(false)).unwrap();
        let kept = s.safety.read_backup(&first).unwrap();
        assert!(kept.iter().any(|f| f.data == played));
    }

    #[test]
    fn save_equal_to_the_old_one_is_not_reported_as_played() {
        let s = converted();
        let r = s.safety.records().remove(0);
        s.store.install("SARC0000", &s.before).unwrap();
        assert!(preview(&r, &s.store, &s.safety).unwrap().changed.is_empty());
    }
}
