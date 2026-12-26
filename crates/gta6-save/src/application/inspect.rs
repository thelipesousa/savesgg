//! Lê a origem e escolhe a melhor cópia de cada save.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::ports::{RawFile, Res};
use crate::domain::asav::{Header, check_ps5_story, parse_header, seal_matches};
use crate::domain::{SaveError, SealKeys, slayer};

/// Um save do PS5 pronto para converter.
#[derive(Debug, Clone)]
pub struct Ps5Save {
    pub header: Header,
    pub data: Vec<u8>,
    /// O que vem depois do save no arquivo (só o `memory.dat` tem).
    pub tail: Vec<u8>,
    /// Pasta do save dentro da origem.
    pub folder: String,
    /// Cópia de segurança do PS5 (`sce_bu`).
    pub backup_copy: bool,
    pub autosave: bool,
    /// Com chaves: o selo não conferiu em nenhuma cópia.
    pub damaged: bool,
}

#[derive(Debug, Clone)]
pub struct Found {
    /// Por espaço (`SARC0000`...).
    pub saves: BTreeMap<String, Ps5Save>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SaveView {
    pub slot: String,
    pub title: String,
    pub saved_at: DateTime<Utc>,
    pub autosave: bool,
    pub replaces: bool,
    pub damaged: bool,
}

struct Candidate {
    save: Ps5Save,
    /// Cópias de segurança do PS5 (`sce_bu`) só entram se a principal não servir.
    main: bool,
    /// Veio do `chives.dat`: é o original, não a cópia aberta ao lado.
    original: bool,
}

/// Acha os saves de história nos arquivos lidos. Com chaves, prefere a cópia que confere.
pub fn find_saves(files: &[RawFile], keys: Option<&SealKeys>) -> Res<Found> {
    let mut candidates: BTreeMap<String, Vec<Candidate>> = BTreeMap::new();
    let mut open_copy = false;
    let mut unknown = false;
    let mut damaged_files = 0usize;

    for f in files {
        let wrapped = slayer::unwrap_save(&f.data);
        let raw = wrapped.as_ref().map_or(f.data.as_slice(), |(_, body)| body);
        if wrapped.is_some() {
            // Ao lado do chives.dat fica uma cópia aberta, que pode ter sido editada.
            open_copy = true;
        }
        if !raw.starts_with(b"ASAV") {
            continue;
        }
        let header = match parse_header(raw) {
            Ok(h) => h,
            Err(SaveError::UnknownFormat) => {
                unknown = true;
                continue;
            }
            Err(_) => {
                damaged_files += 1;
                continue;
            }
        };
        // Perfil e configurações do PS5 não são convertidos.
        if !header.slot.starts_with("SARC") {
            continue;
        }
        if check_ps5_story(raw).is_err() {
            unknown = true;
            continue;
        }
        let original = wrapped.is_some();
        let path = f.name.to_lowercase();
        let label = wrapped.map_or_else(
            || path.rsplit('/').next().unwrap_or_default().to_string(),
            |(name, _)| name.to_lowercase(),
        );
        let backup_copy = path.contains("sce_bu");
        let damaged = keys.is_some_and(|k| !seal_matches(k, raw));
        candidates
            .entry(header.slot.clone())
            .or_default()
            .push(Candidate {
                main: !backup_copy,
                original,
                save: Ps5Save {
                    data: raw[..header.stored].to_vec(),
                    tail: raw[header.stored..].to_vec(),
                    folder: f
                        .name
                        .rsplit_once('/')
                        .map_or(String::new(), |(dir, _)| dir.into()),
                    backup_copy,
                    autosave: label == "memory.dat",
                    header,
                    damaged,
                },
            });
    }

    let saves: BTreeMap<String, Ps5Save> = candidates
        .into_iter()
        .filter_map(|(slot, list)| {
            list.into_iter()
                .max_by_key(|c| (!c.save.damaged, c.main, c.original, c.save.header.saved_at))
                .map(|c| (slot, c.save))
        })
        .collect();

    if saves.is_empty() {
        return Err(if unknown {
            SaveError::UnknownFormat
        } else if damaged_files > 0 {
            SaveError::Damaged
        } else {
            SaveError::NoSaves
        });
    }
    // Nenhum confere: o mais provável é a chave errada, não todos os saves danificados.
    if keys.is_some() && saves.values().all(|s| s.damaged) {
        return Err(SaveError::WrongKeys);
    }

    let mut notes = Vec::new();
    if open_copy {
        notes.push(
            "Vale o save original do PS5. Alterações feitas na cópia aberta do zip não entram."
                .to_string(),
        );
    }
    if unknown {
        notes.push(
            "Alguns saves usam um formato que o SavesGG não conhece e ficaram de fora.".into(),
        );
    }
    if damaged_files > 0 {
        notes.push("Alguns arquivos de save estão danificados e ficaram de fora.".into());
    }
    Ok(Found { saves, notes })
}

/// O que a tela mostra. `existing`: nomes dos saves que já estão no destino.
pub fn views(found: &Found, existing: &[String]) -> Vec<SaveView> {
    found
        .saves
        .iter()
        .map(|(slot, s)| SaveView {
            slot: slot.clone(),
            title: s.header.title.clone(),
            saved_at: s.header.saved_at,
            autosave: s.autosave,
            replaces: existing.contains(slot),
            damaged: s.damaged,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::asav::fixtures::*;

    fn file(name: &str, data: Vec<u8>) -> RawFile {
        RawFile {
            name: name.into(),
            data,
        }
    }

    #[test]
    fn takes_the_original_inside_chives_and_warns_about_the_open_copy() {
        let k = fake_keys();
        let s = fake_save(&k, 1, "SARC0000", "Missão", 5);
        let auto = fake_save(&k, 1, "SARC0015", "Auto", 9);
        let files = [
            file("a/SARC0000", b"JSAV\x03\0\0\0{}".to_vec()),
            file("a/chives.dat", slayer::wrap(&[("SARC0000", &s)])),
            file("b/chives.dat", slayer::wrap(&[("memory.dat", &auto)])),
        ];
        let f = find_saves(&files, Some(&k)).unwrap();
        assert_eq!(f.saves["SARC0000"].data, s);
        assert!(!f.saves["SARC0000"].autosave && f.saves["SARC0015"].autosave);
        assert_eq!(f.notes.len(), 1);
    }

    #[test]
    fn backup_copy_is_used_only_when_the_main_one_is_damaged() {
        let k = fake_keys();
        let old = fake_save(&k, 1, "SARC0000", "cópia", 5);
        let main = fake_save(&k, 1, "SARC0000", "principal", 3);
        let mut broken = main.clone();
        broken[0x180] ^= 1;
        let pick = |m: Vec<u8>| {
            let files = [
                file("sdimg_sce_bu_x/SARC0000", old.clone()),
                file("x/SARC0000", m),
            ];
            find_saves(&files, Some(&k)).unwrap().saves["SARC0000"]
                .header
                .title
                .clone()
        };
        assert_eq!(pick(main), "principal");
        assert_eq!(pick(broken), "cópia");
    }

    #[test]
    fn one_damaged_save_is_marked_and_all_damaged_means_wrong_keys() {
        let k = fake_keys();
        let good = fake_save(&k, 1, "SARC0000", "a", 5);
        let mut bad = fake_save(&k, 1, "SARC0001", "b", 5);
        bad[0x180] ^= 1;
        let f = find_saves(&[file("a", good), file("b", bad.clone())], Some(&k)).unwrap();
        assert!(!f.saves["SARC0000"].damaged && f.saves["SARC0001"].damaged);
        assert!(matches!(
            find_saves(&[file("b", bad)], Some(&k)),
            Err(SaveError::WrongKeys)
        ));
    }

    #[test]
    fn without_keys_the_list_still_shows_the_header() {
        let s = fake_save(&fake_keys(), 1, "SARC0002", "Sem chave", 5);
        let f = find_saves(&[file("SARC0002", s)], None).unwrap();
        let v = views(&f, &["SARC0002".into()]);
        assert_eq!(v[0].title, "Sem chave");
        assert!(v[0].replaces && !v[0].damaged);
    }

    #[test]
    fn each_kind_of_nothing_has_its_own_error() {
        let k = fake_keys();
        let one = |d: Vec<u8>| find_saves(&[file("x", d)], None).unwrap_err();
        assert!(matches!(one(b"oi".to_vec()), SaveError::NoSaves));
        assert!(matches!(
            one(fake_save(&k, 1, "Player", "", 5)),
            SaveError::NoSaves
        ));
        assert!(matches!(
            one(fake_save(&k, 2, "SARC0000", "", 5)),
            SaveError::UnknownFormat
        ));
        assert!(matches!(
            one(fake_save(&k, 1, "SARC0000", "", 5)[..300].to_vec()),
            SaveError::Damaged
        ));
    }
}
