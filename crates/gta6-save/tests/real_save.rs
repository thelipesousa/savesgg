//! Conferência com um save de verdade, só no PC de quem desenvolve: os caminhos vêm de
//! variáveis de ambiente e nada disso entra no repositório.
//!
//! `GTA6_SAVE`: zip do PS5. `GTA6_EXPECTED`: pasta `data` já convertida por outro
//! programa. `GTA6_KEYS` (opcional): arquivo de chaves; sem ele, o selo não é conferido.

use std::path::PathBuf;

use gta6_save::application::inspect::find_saves;
use gta6_save::application::ports::{SaveSource, SlotStore};
use gta6_save::domain::asav::{HEADER_LEN, convert_to_pc};
use gta6_save::infrastructure::folder::{FolderStore, resolve};
use gta6_save::infrastructure::key_file::read_key_file;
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
