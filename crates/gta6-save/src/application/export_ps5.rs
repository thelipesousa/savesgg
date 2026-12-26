//! PC → PS5: o save do PC entra no lugar do antigo, dentro do save do próprio PS5.
//!
//! Um save do PS5 tem arquivos que só a conta da pessoa gera. Por isso o save dela serve
//! de modelo, e tudo o que não é a história sai como entrou. Nada no PC é alterado.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::inspect::{Found, Ps5Save, find_saves};
use super::ports::{Container, ProcessProbe, RawFile, Res, SlotStore, Target};
use crate::domain::asav::{
    Header, check_pc_story, convert_to_pc, convert_to_ps5, is_story_slot, list_param, seal_matches,
};
use crate::domain::param_sfo::{MenuInfo, write_menu};
use crate::domain::{SaveError, SealKeys};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportStatus {
    Ready,
    /// O save do PS5 é mais novo: trocar perderia progresso.
    OlderThanPs5,
    /// O PS5 precisa ter um save neste espaço para servir de modelo.
    NotOnPs5,
    Damaged,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExportRow {
    pub slot: String,
    pub title: String,
    pub saved_at: Option<DateTime<Utc>>,
    pub ps5_saved_at: Option<DateTime<Utc>>,
    pub autosave: bool,
    pub status: ExportStatus,
}

/// Os arquivos de um save, prontos para um zip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ps5Package {
    pub slot: String,
    pub autosave: bool,
    pub files: Vec<RawFile>,
}

/// O save do PC, se estiver inteiro.
fn pc_save<'a>(c: &'a Container, keys: &SealKeys) -> Option<(Header, &'a [u8])> {
    let data = c.files.get("0")?;
    let header = check_pc_story(data).ok()?;
    let ok = header.slot == c.name && seal_matches(keys, data);
    // O que vier depois do save não faz parte dele.
    let save = data.get(..header.stored)?;
    ok.then_some((header, save))
}

/// Compara os saves do PC com os do PS5, para a pessoa escolher.
pub fn compare(pc: &[Container], template: &Found, keys: &SealKeys) -> Vec<ExportRow> {
    pc.iter()
        .filter(|c| is_story_slot(&c.name))
        .map(|c| {
            let save = pc_save(c, keys).map(|(h, _)| h);
            let ps5 = template.saves.get(&c.name);
            let status = match (&save, ps5) {
                (None, _) => ExportStatus::Damaged,
                (_, None) => ExportStatus::NotOnPs5,
                (_, Some(p)) if p.damaged || p.backup_copy => ExportStatus::Damaged,
                (Some(h), Some(p)) if h.saved_at < p.header.saved_at => ExportStatus::OlderThanPs5,
                _ => ExportStatus::Ready,
            };
            ExportRow {
                slot: c.name.clone(),
                title: save.as_ref().map(|h| h.title.clone()).unwrap_or_default(),
                saved_at: save.map(|h| h.saved_at),
                ps5_saved_at: ps5.map(|p| p.header.saved_at),
                autosave: ps5.is_some_and(|p| p.autosave),
                status,
            }
        })
        .collect()
}

/// Lê os saves do PC. O programa precisa estar fechado, para não pegar um save pela metade.
pub fn read_pc(
    target: Target,
    store: &dyn SlotStore,
    probe: &dyn ProcessProbe,
) -> Res<Vec<Container>> {
    target.ensure_closed(probe)?;
    let mut found = store.containers()?;
    found.retain(|c| is_story_slot(&c.name));
    if found.is_empty() {
        return Err(SaveError::NoPcSaves);
    }
    Ok(found)
}

/// Monta os saves escolhidos. Um problema em qualquer um para tudo.
///
/// `allow_older`: a pessoa confirmou trocar um save mais novo do PS5 por um mais antigo.
/// Sem isso é recusado aqui também, porque o save do PC pode mudar depois da comparação.
pub fn build(
    pc: &[Container],
    template_files: &[RawFile],
    slots: &[String],
    allow_older: bool,
    keys: &SealKeys,
) -> Res<Vec<Ps5Package>> {
    if slots.is_empty() {
        return Err(SaveError::NothingSelected);
    }
    let template = find_saves(template_files, Some(keys))?;
    // O mapa tira repetidos e deixa a ordem fixa.
    let wanted: BTreeMap<&str, ()> = slots.iter().map(|s| (s.as_str(), ())).collect();
    wanted
        .into_keys()
        .map(|slot| {
            let container = pc
                .iter()
                .find(|c| c.name == slot)
                .ok_or(SaveError::NoPcSaves)?;
            let (header, data) = pc_save(container, keys).ok_or(SaveError::Damaged)?;
            let ps5 = template
                .saves
                .get(slot)
                .ok_or_else(|| SaveError::NotOnPs5(slot.into()))?;
            if !allow_older && header.saved_at < ps5.header.saved_at {
                return Err(SaveError::NewerOnPs5(slot.into()));
            }
            let files = package(ps5, &header, data, template_files, keys)?;
            verify(&files, slot, data, keys)?;
            Ok(Ps5Package {
                slot: slot.into(),
                autosave: ps5.autosave,
                files,
            })
        })
        .collect()
}

fn package(
    ps5: &Ps5Save,
    header: &Header,
    data: &[u8],
    template_files: &[RawFile],
    keys: &SealKeys,
) -> Res<Vec<RawFile>> {
    // A cópia `sce_bu` aponta para o mesmo espaço, mas não é a que o jogo abre.
    if ps5.damaged || ps5.backup_copy {
        return Err(SaveError::Damaged);
    }
    let mut save = convert_to_ps5(keys, data)?;
    if ps5.autosave {
        // O memory.dat tem tamanho fixo: a sobra fica como o PS5 deixou.
        let old: Vec<u8> = [ps5.data.as_slice(), &ps5.tail].concat();
        if save.len() > old.len() {
            return Err(SaveError::AutosaveTooBig);
        }
        save.extend_from_slice(&old[save.len()..]);
    }
    let menu = MenuInfo {
        title: header.title.clone(),
        list_param: list_param(data).ok_or(SaveError::Damaged)?,
    };

    let save_name = if ps5.autosave {
        "memory.dat"
    } else {
        header.slot.as_str()
    };
    // O nome da pasta diz ao PS5 qual espaço será trocado: tem que ser o deste save.
    let folder = if ps5.autosave {
        "sdimg_sce_sdmemory".to_string()
    } else {
        format!("sdimg_SAVEDATA{}", header.slot)
    };
    if ps5.folder.rsplit('/').next() != Some(folder.as_str()) {
        return Err(SaveError::BadTemplate);
    }
    let prefix = format!("{}/", ps5.folder);
    let mut out: BTreeMap<String, Vec<u8>> =
        BTreeMap::from([(format!("{folder}/{save_name}"), save)]);
    for f in template_files {
        let Some(inner) = f.name.strip_prefix(&prefix) else {
            continue;
        };
        // O save antigo sai: a cópia aberta e o original guardado no chives.dat.
        if inner.eq_ignore_ascii_case("chives.dat") || inner.eq_ignore_ascii_case(save_name) {
            continue;
        }
        if inner.contains('\\') || inner.split('/').any(|p| matches!(p, "" | "." | "..")) {
            return Err(SaveError::BadTemplate);
        }
        let content = match inner {
            "sce_sys/param.sfo" => write_menu(&f.data, &menu).ok_or(SaveError::BadTemplate)?,
            _ => f.data.clone(),
        };
        // Arquivo repetido no zip: não dá para saber qual vale.
        if out.insert(format!("{folder}/{inner}"), content).is_some() {
            return Err(SaveError::BadTemplate);
        }
    }
    let has = |n: &str| out.contains_key(&format!("{folder}/{n}"));
    if !has("sce_sys/param.sfo") || !has("sce_sys/keystone") {
        return Err(SaveError::BadTemplate);
    }
    Ok(out
        .into_iter()
        .map(|(name, data)| RawFile { name, data })
        .collect())
}

/// Faz o caminho de volta: o que saiu precisa virar de novo o save do PC, igual.
fn verify(files: &[RawFile], slot: &str, pc: &[u8], keys: &SealKeys) -> Res<()> {
    let back = find_saves(files, Some(keys))
        .ok()
        // Outro save no mesmo pacote trocaria também o espaço dele.
        .filter(|f| f.saves.len() == 1)
        .and_then(|f| f.saves.get(slot).map(|s| s.data.clone()))
        .and_then(|d| convert_to_pc(keys, &d).ok());
    match back {
        Some(b) if b == pc => Ok(()),
        _ => Err(SaveError::VerifyFailed),
    }
}

#[cfg(test)]
mod tests {
    use super::super::fakes::*;
    use super::*;
    use crate::domain::asav::fixtures::*;
    use crate::domain::container::version_files;
    use crate::domain::param_sfo::{fixtures::fake_sfo, read_menu};
    use crate::domain::slayer;

    fn file(name: &str, data: Vec<u8>) -> RawFile {
        RawFile {
            name: name.into(),
            data,
        }
    }

    fn pc(slot: &str, title: &str, at: u64) -> Container {
        Container {
            name: slot.into(),
            version: 3,
            files: version_files(slot, &fake_save(&fake_keys(), 2, slot, title, at)),
        }
    }

    /// Como o GarlicTransfer exporta: cópia aberta ao lado do original.
    fn template(at: u64) -> Vec<RawFile> {
        let k = fake_keys();
        let story = fake_save(&k, 1, "SARC0000", "velho", at);
        let mut auto = fake_save(&k, 1, "SARC0015", "auto velho", at);
        auto.extend_from_slice(&[0xAB; 500]);
        let mut out = Vec::new();
        for (dir, name, save) in [
            ("sdimg_SAVEDATASARC0000", "SARC0000", story),
            ("sdimg_sce_sdmemory", "memory.dat", auto),
        ] {
            out.push(file(&format!("{dir}/{name}"), b"JSAV aberto".to_vec()));
            out.push(file(
                &format!("{dir}/chives.dat"),
                slayer::wrap(&[(name, &save)]),
            ));
            out.push(file(&format!("{dir}/chives.json"), b"{}".to_vec()));
            out.push(file(&format!("{dir}/sce_sys/keystone"), b"conta".to_vec()));
            out.push(file(
                &format!("{dir}/sce_sys/param.sfo"),
                fake_sfo("velho", [1, 0, 0, 0]),
            ));
        }
        out
    }

    fn get<'a>(p: &'a Ps5Package, end: &str) -> &'a [u8] {
        &p.files.iter().find(|f| f.name.ends_with(end)).unwrap().data
    }

    #[test]
    fn story_save_goes_into_the_folder_of_the_ps5_save() {
        let pc = [pc("SARC0000", "Missão nova", 90)];
        let made = build(&pc, &template(5), &["SARC0000".into()], false, &fake_keys()).unwrap();
        let names: Vec<&str> = made[0].files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "sdimg_SAVEDATASARC0000/SARC0000",
                "sdimg_SAVEDATASARC0000/chives.json",
                "sdimg_SAVEDATASARC0000/sce_sys/keystone",
                "sdimg_SAVEDATASARC0000/sce_sys/param.sfo",
            ]
        );
        assert_eq!(get(&made[0], "keystone"), b"conta");
        assert_eq!(
            read_menu(get(&made[0], "param.sfo")).unwrap().title,
            "Missão nova"
        );
        assert_eq!(
            convert_to_pc(&fake_keys(), get(&made[0], "/SARC0000")).unwrap(),
            pc[0].files["0"]
        );
    }

    #[test]
    fn autosave_keeps_the_fixed_size_and_what_the_ps5_left_after_it() {
        let pc = [pc("SARC0015", "auto novo", 90)];
        let made = build(&pc, &template(5), &["SARC0015".into()], false, &fake_keys()).unwrap();
        let memory = get(&made[0], "memory.dat");
        let save_len = pc[0].files["0"].len();
        assert_eq!(memory.len(), save_len + 500);
        assert!(memory[save_len..].iter().all(|&b| b == 0xAB));
    }

    #[test]
    fn rows_tell_what_can_go_and_what_would_lose_progress() {
        let k = fake_keys();
        let mut broken = pc("SARC0002", "ruim", 90);
        broken.files.get_mut("0").unwrap()[0x180] ^= 1;
        let pc = [
            pc("SARC0000", "novo", 90),
            pc("SARC0001", "sem par", 90),
            broken,
            pc("SARC0015", "antigo", 2),
        ];
        let found = find_saves(&template(5), Some(&k)).unwrap();
        let status: Vec<ExportStatus> = compare(&pc, &found, &k).iter().map(|r| r.status).collect();
        assert_eq!(
            status,
            [
                ExportStatus::Ready,
                ExportStatus::NotOnPs5,
                ExportStatus::Damaged,
                ExportStatus::OlderThanPs5,
            ]
        );
    }

    #[test]
    fn slot_missing_on_the_ps5_or_nothing_chosen_is_refused() {
        let pc = [pc("SARC0001", "x", 90)];
        let k = fake_keys();
        assert!(matches!(
            build(&pc, &template(5), &["SARC0001".into()], false, &k),
            Err(SaveError::NotOnPs5(_))
        ));
        assert!(matches!(
            build(&pc, &template(5), &[], false, &k),
            Err(SaveError::NothingSelected)
        ));
    }

    #[test]
    fn template_without_account_files_or_with_repeated_ones_is_refused() {
        let pc = [pc("SARC0000", "x", 90)];
        let k = fake_keys();
        let slots = ["SARC0000".to_string()];
        for missing in ["sce_sys/keystone", "sce_sys/param.sfo"] {
            let mut t = template(5);
            t.retain(|f| f.name != format!("sdimg_SAVEDATASARC0000/{missing}"));
            assert!(matches!(
                build(&pc, &t, &slots, false, &k),
                Err(SaveError::BadTemplate)
            ));
        }
        let mut t = template(5);
        t.push(file("sdimg_SAVEDATASARC0000/sce_sys/keystone", vec![1]));
        assert!(matches!(
            build(&pc, &t, &slots, false, &k),
            Err(SaveError::BadTemplate)
        ));
    }

    #[test]
    fn backup_copy_of_the_ps5_is_never_the_template() {
        let k = fake_keys();
        let mut t = template(5);
        for f in &mut t {
            f.name = f.name.replace("sdimg_SAVE", "sdimg_sce_bu_SAVE");
        }
        let pc = [pc("SARC0000", "x", 90)];
        assert!(build(&pc, &t, &["SARC0000".into()], false, &k).is_err());
        let found = find_saves(&t, Some(&k)).unwrap();
        assert_eq!(compare(&pc, &found, &k)[0].status, ExportStatus::Damaged);
    }

    #[test]
    fn open_program_stops_the_reading() {
        let store = FakeStore::with(&Log::default(), &[("SARC0000", 1), ("Player", 1)]);
        assert!(matches!(
            read_pc(Target::Vodka, &store, &FakeProbe(true)),
            Err(SaveError::Running(_))
        ));
        let read = read_pc(Target::Vodka, &store, &FakeProbe(false)).unwrap();
        assert_eq!(read.len(), 1);
    }

    #[test]
    fn folder_of_another_slot_is_refused() {
        let k = fake_keys();
        let mut t = template(5);
        t.push(file(
            "sdimg_SAVEDATASARC0000/SARC0001",
            fake_save(&k, 1, "SARC0001", "intruso", 5),
        ));
        let pc = [pc("SARC0000", "x", 90), pc("SARC0001", "y", 90)];
        assert!(matches!(
            build(&pc, &t, &["SARC0001".into()], false, &k),
            Err(SaveError::BadTemplate)
        ));
        assert!(matches!(
            build(&pc, &t, &["SARC0000".into()], false, &k),
            Err(SaveError::VerifyFailed)
        ));
    }

    #[test]
    fn paths_that_leave_the_folder_are_refused() {
        let k = fake_keys();
        let pc = [pc("SARC0000", "x", 90)];
        for bad in ["../x", "sce_sys//x", "a\\b"] {
            let mut t = template(5);
            t.push(file(&format!("sdimg_SAVEDATASARC0000/{bad}"), vec![1]));
            assert!(matches!(
                build(&pc, &t, &["SARC0000".into()], false, &k),
                Err(SaveError::BadTemplate)
            ));
        }
    }

    #[test]
    fn works_when_only_the_wrapped_original_was_exported() {
        let k = fake_keys();
        let mut t = template(5);
        t.retain(|f| !f.name.ends_with("/SARC0000"));
        let pc = [pc("SARC0000", "x", 90)];
        let made = build(&pc, &t, &["SARC0000".into()], false, &k).unwrap();
        assert!(!get(&made[0], "/SARC0000").is_empty());
    }

    #[test]
    fn bytes_after_the_pc_save_are_ignored() {
        let k = fake_keys();
        let mut c = pc("SARC0000", "x", 90);
        c.files.get_mut("0").unwrap().extend_from_slice(&[0; 64]);
        assert!(build(&[c], &template(5), &["SARC0000".into()], false, &k).is_ok());
    }

    #[test]
    fn older_save_needs_to_be_allowed() {
        let k = fake_keys();
        let pc = [pc("SARC0000", "antigo", 2)];
        let slots = ["SARC0000".to_string()];
        assert!(matches!(
            build(&pc, &template(5), &slots, false, &k),
            Err(SaveError::NewerOnPs5(_))
        ));
        assert!(build(&pc, &template(5), &slots, true, &k).is_ok());
    }
}
