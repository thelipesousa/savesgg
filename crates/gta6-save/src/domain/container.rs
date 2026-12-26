//! Como o save fica guardado no PC: `<nome>~<hash>/v<N>/{0,1,manifest}`.

use std::collections::BTreeMap;

use super::asav::{HEADER_LEN, jenkins_signed, put_u32};

pub const TITLE_DIR: &str = "7952987A";
pub const USER_DIR: &str = "0009000000000001";
pub const GAME_DIR: &str = "00000000-0000-0000-0000-00007952987a";

/// `SARC0000` → `SARC0000~f3a9b4e1a0576c96` (FNV-1a de 64 bits do nome).
pub fn folder_name(name: &str) -> String {
    let hash = name.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, c| {
        (h ^ u64::from(c)).wrapping_mul(0x0000_0100_0000_01B3)
    });
    format!("{name}~{hash:016x}")
}

/// `v12` → 12.
pub fn version_number(dir: &str) -> Option<u64> {
    let digits = dir.strip_prefix('v')?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

fn manifest(name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for s in [name, name, "Save Game Data", "Save Game Header"] {
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    out
}

/// O arquivo `1`: resumo do save que o jogo mostra na lista.
fn summary(save: &[u8]) -> Vec<u8> {
    let mut s = vec![0u8; 0x128];
    put_u32(&mut s, 0x00, 6);
    put_u32(&mut s, 0x04, save.len() as u32);
    put_u32(&mut s, 0x08, jenkins_signed(save, 0));
    s[0x10..0x18].copy_from_slice(&save[0x20..0x28]); // data
    s[0x18..0x1C].copy_from_slice(&save[0x154..0x158]); // dados do espaço
    s[0x1C..0x24].copy_from_slice(&save[0x18..0x20]); // tamanhos
    s[0x24..0x124].copy_from_slice(&save[0x28..0x128]); // título
    let order = [
        0x10..0x18,
        0x24..0x124,
        0x18..0x1C,
        0x1C..0x20,
        0x20..0x24,
        0x08..0x0C,
    ];
    let sum = order
        .into_iter()
        .fold(0, |h, range| jenkins_signed(&s[range], h));
    put_u32(&mut s, 0x0C, sum);
    s
}

/// Os arquivos de uma versão. `save` precisa ter passado por `parse_header`.
pub fn version_files(name: &str, save: &[u8]) -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([
        ("0".into(), save.to_vec()),
        ("1".into(), summary(save)),
        ("manifest".into(), manifest(name)),
    ])
}

/// A versão está completa e no formato que conhecemos?
pub fn is_complete(name: &str, files: &BTreeMap<String, Vec<u8>>) -> bool {
    let Some(save) = files.get("0").filter(|s| s.len() >= HEADER_LEN) else {
        return false;
    };
    version_files(name, save)
        .iter()
        .all(|(file, data)| files.get(file) == Some(data))
}

#[cfg(test)]
mod tests {
    use super::super::asav::fixtures::*;
    use super::*;

    #[test]
    fn folder_name_matches_what_the_game_creates() {
        assert_eq!(folder_name("SARC0000"), "SARC0000~f3a9b4e1a0576c96");
        assert_eq!(folder_name("SARC0015"), "SARC0015~f3ad35e1a05a7da0");
    }

    #[test]
    fn only_v_and_digits_is_a_version() {
        assert_eq!(version_number("v12"), Some(12));
        for bad in ["v", "v1.new", "x1", "v+1", "v99999999999999999999999"] {
            assert_eq!(version_number(bad), None, "{bad}");
        }
    }

    #[test]
    fn version_files_have_the_known_sizes_and_are_complete() {
        let save = fake_save(&fake_keys(), 2, "SARC0000", "t", 5);
        let mut files = version_files("SARC0000", &save);
        assert_eq!((files["1"].len(), files["manifest"].len()), (296, 62));
        assert!(is_complete("SARC0000", &files));
        files.get_mut("0").unwrap()[0x180] ^= 1;
        assert!(!is_complete("SARC0000", &files));
        assert!(!is_complete("SARC0000", &BTreeMap::new()));
    }
}
