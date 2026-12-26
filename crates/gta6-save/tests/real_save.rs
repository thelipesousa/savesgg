//! Conferência com um save de verdade, só no PC de quem desenvolve: os caminhos vêm de
//! variáveis de ambiente e nada disso entra no repositório.
//!
//! `GTA6_SAVE`: zip do PS5. `GTA6_EXPECTED`: pasta `data` já convertida por outro
//! programa. `GTA6_KEYS` (opcional): arquivo de chaves; sem ele, o selo não é conferido.

use std::path::PathBuf;

use gta6_save::application::convert::{Request, convert_into_folder};
use gta6_save::application::export_ps5::{ExportStatus, build, compare};
use gta6_save::application::inspect::find_saves;
use gta6_save::application::ports::{ProcessProbe, SafetyStore, SaveSource, SlotStore};
use gta6_save::application::undo::{find_record, undo};
use gta6_save::domain::asav::{HEADER_LEN, convert_to_pc};
use gta6_save::infrastructure::folder::{FolderStore, resolve};
use gta6_save::infrastructure::key_file::read_key_file;
use gta6_save::infrastructure::safety::DiskSafety;
use gta6_save::infrastructure::source::FileSource;

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("defina {name}")))
}

#[test]
#[ignore = "precisa de um save de verdade (variáveis GTA6_*)"]
fn matches_the_reference_conversion() {
    let keys = std::env::var_os("GTA6_KEYS").map(|p| read_key_file(p.as_ref()).unwrap());
    let files = FileSource::default().read(&env_path("GTA6_SAVE")).unwrap();
    let found = find_saves(&files, keys.as_ref()).unwrap();
    // `containers` também confere o resumo, o manifesto e os nomes de pasta.
    let expected = FolderStore::new(resolve(&env_path("GTA6_EXPECTED")).unwrap())
        .containers()
        .unwrap();
    assert_eq!(found.saves.len(), expected.len());
    for e in &expected {
        let save = &found.saves[&e.name];
        let want = &e.files["0"];
        // Comparações com assert!: um assert_eq! despejaria o save na tela.
        assert!(save.data.len() == want.len(), "{}: tamanho", e.name);
        let body = HEADER_LEN..want.len() - 32;
        assert!(save.data[body.clone()] == want[body], "{}: dados", e.name);
        if let Some(k) = &keys {
            assert!(convert_to_pc(k, &save.data).unwrap() == *want, "{}", e.name);
        }
        println!("{} confere (com chaves: {})", e.name, keys.is_some());
    }
}

struct NothingOpen;

impl ProcessProbe for NothingOpen {
    fn running(&self, _: &[&str]) -> Option<String> {
        None
    }
}

/// O caminho inteiro em disco, numa pasta temporária: converter duas vezes e desfazer.
#[test]
#[ignore = "precisa de um save e das chaves de verdade (variáveis GTA6_*)"]
fn converts_and_undoes_on_disk() {
    let keys = read_key_file(&env_path("GTA6_KEYS")).unwrap();
    let files = FileSource::default().read(&env_path("GTA6_SAVE")).unwrap();
    let found = find_saves(&files, Some(&keys)).unwrap();
    let slots: Vec<String> = found.saves.keys().cloned().collect();
    let expected = FolderStore::new(resolve(&env_path("GTA6_EXPECTED")).unwrap())
        .containers()
        .unwrap();

    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(t.path().join("data/7952987A")).unwrap();
    let root = resolve(t.path()).unwrap();
    let store = FolderStore::new(root.clone());
    let safety = DiskSafety::new(t.path().join("backups"));
    let convert = |slots: &[String]| {
        let req = Request {
            found: &found,
            slots,
            keys: &keys,
            now: chrono::Utc::now(),
        };
        convert_into_folder(&req, &root, &store, &safety, &NothingOpen).unwrap();
        safety.records().remove(0).id
    };

    convert(&slots[..1]);
    let second = convert(&slots);
    for (got, want) in store.containers().unwrap().iter().zip(&expected) {
        assert!(got.name == want.name && got.files == want.files);
    }
    let record = find_record(&safety, &second).unwrap();
    undo(record, &store, &safety, &NothingOpen).unwrap();
    let left = store.containers().unwrap();
    assert!(left.len() == 1 && left[0].name == slots[0]);
    assert!(left[0].files == expected[0].files);
    println!("{} saves convertidos e desfeitos", slots.len());
}

/// PC → PS5 com o save de verdade como modelo: volta idêntico ao original do console.
#[test]
#[ignore = "precisa de um save e das chaves de verdade (variáveis GTA6_*)"]
fn returns_to_the_ps5_unchanged() {
    let keys = read_key_file(&env_path("GTA6_KEYS")).unwrap();
    let template = FileSource::default().read(&env_path("GTA6_SAVE")).unwrap();
    let found = find_saves(&template, Some(&keys)).unwrap();
    let pc = FolderStore::new(resolve(&env_path("GTA6_EXPECTED")).unwrap())
        .containers()
        .unwrap();
    let rows = compare(&pc, &found, &keys);
    assert!(rows.iter().all(|r| r.status == ExportStatus::Ready));
    let slots: Vec<String> = rows.iter().map(|r| r.slot.clone()).collect();
    for p in build(&pc, &template, &slots, false, &keys).unwrap() {
        let original = &found.saves[&p.slot];
        let full = [original.data.as_slice(), &original.tail].concat();
        for f in &p.files {
            let before = template.iter().find(|t| t.name == f.name).unwrap();
            // O save é comparado com o original; o resto sai como entrou, até o
            // param.sfo, porque o save é o mesmo.
            let same = if before.data.starts_with(b"JSAV") {
                f.data == full
            } else {
                f.data == before.data
            };
            assert!(same, "{}", f.name);
        }
        println!("{}: {} arquivos conferem", p.slot, p.files.len());
    }
}
