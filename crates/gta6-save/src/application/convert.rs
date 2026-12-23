//! Converter: cópia de segurança, registro para desfazer e só então a gravação.

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use std::path::Path;

use super::inspect::Found;
use super::ports::{
    Container, ProcessProbe, RawFile, Record, RecordSlot, Res, SafetyStore, SlotStore, Target,
};
use crate::domain::asav::convert_to_pc;
use crate::domain::container::{GAME_DIR, USER_DIR, folder_name, version_files};
use crate::domain::{SaveError, SealKeys};

impl Target {
    pub fn label(self) -> &'static str {
        match self {
            Target::Vodka => "VODKA",
            Target::Victory => "Victory",
        }
    }

    /// Programas que usam a pasta deste destino.
    pub fn programs(self) -> &'static [&'static str] {
        match self {
            // O VODKA divide o código e às vezes a pasta com estes outros.
            Target::Vodka => &[
                "vodka.exe",
                "larp.exe",
                "minixs.exe",
                "bandaid.exe",
                "revictory-rdna3.exe",
            ],
            Target::Victory => &["victory.exe", "victory-amd.exe"],
        }
    }

    pub fn ensure_closed(self, probe: &dyn ProcessProbe) -> Res<()> {
        match probe.running(self.programs()) {
            Some(_) => Err(SaveError::Running(self.label().into())),
            None => Ok(()),
        }
    }
}

pub fn hash(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Converte os espaços escolhidos. Qualquer problema para tudo antes de gravar.
fn convert_slots(found: &Found, slots: &[String], keys: &SealKeys) -> Res<Vec<(String, Vec<u8>)>> {
    let mut wanted = slots.to_vec();
    wanted.sort();
    wanted.dedup();
    if wanted.is_empty() {
        return Err(SaveError::NothingSelected);
    }
    wanted
        .into_iter()
        .map(|slot| {
            let save = found.saves.get(&slot).ok_or(SaveError::NoSaves)?;
            if save.damaged {
                return Err(SaveError::Damaged);
            }
            Ok((slot, convert_to_pc(keys, &save.data)?))
        })
        .collect()
}

/// Identificação única da conversão, que também dá nome aos arquivos dela.
fn new_id(safety: &dyn SafetyStore, now: DateTime<Utc>) -> String {
    let base = now.format("%Y%m%dT%H%M%S%3f").to_string();
    let used: Vec<String> = safety.records().into_iter().map(|r| r.id).collect();
    (0..)
        .map(|n| match n {
            0 => base.clone(),
            n => format!("{base}-{n}"),
        })
        .find(|id| !used.contains(id))
        .unwrap_or(base)
}

fn record_for(
    id: String,
    now: DateTime<Utc>,
    target: Target,
    folder: &Path,
    converted: &[(String, Vec<u8>)],
    existing: &[Container],
) -> Record {
    Record {
        id,
        created_at: now,
        target,
        folder: folder.to_path_buf(),
        slots: converted
            .iter()
            .map(|(name, data)| RecordSlot {
                name: name.clone(),
                existed: existing.iter().any(|c| c.name == *name),
                converted_hash: hash(data),
            })
            .collect(),
        undone: false,
    }
}

/// O que as duas conversões recebem.
pub struct Request<'a> {
    pub found: &'a Found,
    pub slots: &'a [String],
    pub keys: &'a SealKeys,
    pub now: DateTime<Utc>,
}

/// Grava direto na pasta do VODKA. Devolve os espaços convertidos.
pub fn convert_into_folder(
    req: &Request,
    folder: &Path,
    store: &dyn SlotStore,
    safety: &dyn SafetyStore,
    probe: &dyn ProcessProbe,
) -> Res<Vec<String>> {
    Target::Vodka.ensure_closed(probe)?;
    let converted = convert_slots(req.found, req.slots, req.keys)?;
    let existing = store.containers()?;
    let id = new_id(safety, req.now);
    safety.backup(&id, &store.all_files()?)?;
    // O registro vem antes da gravação: se o PC desligar no meio, dá para desfazer.
    let record = record_for(id, req.now, Target::Vodka, folder, &converted, &existing);
    safety.write_record(&record)?;
    // A cópia pode ter demorado: confere de novo logo antes de gravar.
    if let Err(e) = Target::Vodka.ensure_closed(probe) {
        let _ = safety.discard_record(&record.id);
        return Err(e);
    }

    let mut installed: Vec<(&str, u64)> = Vec::new();
    for (name, data) in &converted {
        match store.install(name, &version_files(name, data)) {
            Ok(v) => installed.push((name, v)),
            Err(e) => {
                // Tenta voltar todos, mesmo que um falhe.
                let clean = installed
                    .iter()
                    .fold(true, |ok, (n, v)| store.remove_version(n, *v).is_ok() && ok);
                // Se algo não voltou, o registro fica: o usuário ainda pode desfazer.
                if clean {
                    let _ = safety.discard_record(&record.id);
                }
                return Err(e);
            }
        }
    }
    Ok(converted.into_iter().map(|(n, _)| n).collect())
}

/// Pasta e loja do Victory, quando ele já rodou neste PC.
pub type VictoryFolder<'a> = Option<(&'a Path, &'a dyn SlotStore)>;

/// O zip do Victory antes de gravar.
pub struct VictoryPlan {
    pub files: Vec<RawFile>,
    converted: Vec<(String, Vec<u8>)>,
    existing: Vec<Container>,
}

/// Arquivos do zip que o Victory importa com F1.
///
/// Ao importar, o Victory troca a pasta de saves inteira (menos as configurações do
/// jogo). Por isso o zip leva junto o perfil e os outros saves que já estavam lá.
pub fn victory_files(req: &Request, victory: VictoryFolder) -> Res<VictoryPlan> {
    let converted = convert_slots(req.found, req.slots, req.keys)?;
    let existing = match victory {
        Some((_, store)) => store.containers()?,
        None => Vec::new(),
    };
    let mut files = Vec::new();
    let mut push =
        |name: &str, version: u64, data: &std::collections::BTreeMap<String, Vec<u8>>| {
            for (file, bytes) in data {
                files.push(RawFile {
                    name: format!(
                        "saves/{USER_DIR}/{GAME_DIR}/{}/v{version}/{file}",
                        folder_name(name)
                    ),
                    data: bytes.clone(),
                });
            }
        };
    for c in &existing {
        let replaced = converted.iter().any(|(n, _)| *n == c.name);
        if !replaced && c.name != "SettingsProfileSettings" {
            push(&c.name, c.version, &c.files);
        }
    }
    for (name, data) in &converted {
        push(name, 1, &version_files(name, data));
    }
    Ok(VictoryPlan {
        files,
        converted,
        existing,
    })
}

/// Gera o zip do Victory. `write_zip` grava no lugar que o usuário escolheu.
pub fn convert_for_victory(
    req: &Request,
    victory: VictoryFolder,
    safety: &dyn SafetyStore,
    probe: &dyn ProcessProbe,
    write_zip: &dyn Fn(&[RawFile]) -> Res<()>,
) -> Res<Vec<String>> {
    // Com o Victory salvando, o perfil poderia ir para o zip pela metade.
    if victory.is_some() {
        Target::Victory.ensure_closed(probe)?;
    }
    let VictoryPlan {
        files,
        converted,
        existing,
    } = victory_files(req, victory)?;
    let record = match victory {
        Some((folder, store)) => {
            let id = new_id(safety, req.now);
            safety.backup(&id, &store.all_files()?)?;
            let r = record_for(id, req.now, Target::Victory, folder, &converted, &existing);
            safety.write_record(&r)?;
            Some(r)
        }
        None => None,
    };
    if let Err(e) = write_zip(&files) {
        if let Some(r) = record {
            let _ = safety.discard_record(&r.id);
        }
        return Err(e);
    }
    Ok(converted.into_iter().map(|(n, _)| n).collect())
}

#[cfg(test)]
mod tests {
    use super::super::fakes::*;
    use super::super::inspect::find_saves;
    use super::*;
    use crate::domain::asav::fixtures::*;

    fn found(slots: &[&str]) -> Found {
        let k = fake_keys();
        let files: Vec<RawFile> = slots
            .iter()
            .map(|s| RawFile {
                name: (*s).into(),
                data: fake_save(&k, 1, s, "novo", 50),
            })
            .collect();
        find_saves(&files, Some(&k)).unwrap()
    }

    fn names(slots: &[&str]) -> Vec<String> {
        slots.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn backup_and_record_come_before_the_new_version() {
        let log = Log::default();
        let store = FakeStore::with(&log, &[("SARC0000", 4)]);
        let safety = FakeSafety::new(&log);
        let f = found(&["SARC0000", "SARC0001"]);
        let slots = names(&["SARC0000", "SARC0001"]);
        let req = request(&f, &slots);
        let done =
            convert_into_folder(&req, Path::new("X"), &store, &safety, &FakeProbe(false)).unwrap();
        assert_eq!(done, slots);
        assert_eq!(
            log.all(),
            [
                "backup",
                "record",
                "install SARC0000 v5",
                "install SARC0001 v1"
            ]
        );
        let r = &safety.records()[0];
        assert_eq!(
            r.slots.iter().map(|s| s.existed).collect::<Vec<_>>(),
            [true, false]
        );
    }

    #[test]
    fn open_program_stops_before_touching_anything() {
        let log = Log::default();
        let store = FakeStore::with(&log, &[]);
        let f = found(&["SARC0000"]);
        let slots = names(&["SARC0000"]);
        let e = convert_into_folder(
            &request(&f, &slots),
            Path::new("X"),
            &store,
            &FakeSafety::new(&log),
            &FakeProbe(true),
        );
        assert!(matches!(e, Err(SaveError::Running(_))));
        assert!(log.all().is_empty());
    }

    #[test]
    fn failure_in_the_middle_removes_what_was_written() {
        let log = Log::default();
        let store = FakeStore::with(&log, &[("SARC0000", 4)]).failing_on("SARC0001");
        let safety = FakeSafety::new(&log);
        let f = found(&["SARC0000", "SARC0001"]);
        let slots = names(&["SARC0000", "SARC0001"]);
        let e = convert_into_folder(
            &request(&f, &slots),
            Path::new("X"),
            &store,
            &safety,
            &FakeProbe(false),
        );
        assert!(e.is_err());
        assert_eq!(store.version_of("SARC0000"), Some(4));
        assert!(safety.records().is_empty());
    }

    #[test]
    fn failed_backup_writes_nothing() {
        let log = Log::default();
        let store = FakeStore::with(&log, &[("SARC0000", 4)]);
        let f = found(&["SARC0000"]);
        let slots = names(&["SARC0000"]);
        let e = convert_into_folder(
            &request(&f, &slots),
            Path::new("X"),
            &store,
            &FakeSafety::new(&log).broken(),
            &FakeProbe(false),
        );
        assert!(matches!(e, Err(SaveError::BackupFailed)));
        assert_eq!(store.version_of("SARC0000"), Some(4));
    }

    #[test]
    fn nothing_selected_or_unknown_slot_is_refused() {
        let f = found(&["SARC0000"]);
        assert!(matches!(
            convert_slots(&f, &[], &fake_keys()),
            Err(SaveError::NothingSelected)
        ));
        assert!(convert_slots(&f, &names(&["../x"]), &fake_keys()).is_err());
    }

    #[test]
    fn victory_zip_keeps_profile_and_other_saves_but_not_settings() {
        let log = Log::default();
        let store = FakeStore::with(
            &log,
            &[
                ("Player", 7),
                ("SARC0000", 2),
                ("SARC0009", 3),
                ("SettingsProfileSettings", 1),
            ],
        );
        let f = found(&["SARC0000"]);
        let slots = names(&["SARC0000"]);
        let plan = victory_files(&request(&f, &slots), Some((Path::new("X"), &store))).unwrap();
        let versions: Vec<String> = plan
            .files
            .iter()
            .filter(|x| x.name.ends_with("/0"))
            .map(|x| {
                let parts: Vec<&str> = x.name.split('/').collect();
                let name = parts[3].split('~').next().unwrap();
                format!("{name} {}", parts[4])
            })
            .collect();
        assert_eq!(versions, ["Player v7", "SARC0009 v3", "SARC0000 v1"]);
    }

    #[test]
    fn victory_without_a_folder_makes_the_zip_and_no_record() {
        let log = Log::default();
        let safety = FakeSafety::new(&log);
        let f = found(&["SARC0000"]);
        let slots = names(&["SARC0000"]);
        let n = std::cell::Cell::new(0);
        convert_for_victory(
            &request(&f, &slots),
            None,
            &safety,
            &FakeProbe(true),
            &|files| {
                n.set(files.len());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(n.get(), 3);
        assert!(safety.records().is_empty());
    }

    #[test]
    fn victory_zip_that_fails_leaves_no_record() {
        let log = Log::default();
        let store = FakeStore::with(&log, &[("Player", 7)]);
        let safety = FakeSafety::new(&log);
        let f = found(&["SARC0000"]);
        let slots = names(&["SARC0000"]);
        let e = convert_for_victory(
            &request(&f, &slots),
            Some((Path::new("X"), &store)),
            &safety,
            &FakeProbe(false),
            &|_| Err(SaveError::BadZip),
        );
        assert!(e.is_err());
        assert!(safety.records().is_empty());
    }
}
