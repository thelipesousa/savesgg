//! O save `ASAV`: cabeçalho, soma do cabeçalho e selo de integridade.
//!
//! PS5 e PC guardam os mesmos dados criptografados. Converter é trocar a versão no
//! cabeçalho, refazer a soma e refazer o selo; os dados são copiados sem mudança.
//! Formato aprendido com o gta6-save-to-anything (Noamb15, MIT; ver LICENSE-THIRD-PARTY).

use chrono::{DateTime, Utc};
use sha2::digest::generic_array::GenericArray;

use super::{SaveError, SealKeys};

pub const HEADER_LEN: usize = 0x170;
const SEAL_LEN: usize = 32;
const CHECKSUM_AT: usize = 0x160;
const CHECKSUM_SEED: u32 = 0x4BF6_72ED;
/// Criptografado e com selo: o único tipo de save de história conhecido.
const STORY_FLAGS: u32 = 0x180;

pub const PS5_VERSION: u32 = 1;
pub const PC_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub version: u32,
    pub flags: u32,
    pub saved_at: DateTime<Utc>,
    pub title: String,
    pub slot: String,
    /// Tamanho do save no arquivo (o `memory.dat` tem sobra depois dele).
    pub stored: usize,
}

pub(crate) fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let bytes = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

pub(crate) fn put_u32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// Jenkins "one at a time" com os bytes tratados como números com sinal.
pub(crate) fn jenkins_signed(data: &[u8], seed: u32) -> u32 {
    let mut x = seed;
    for &c in data {
        x = x.wrapping_add(c as i8 as i32 as u32);
        x = x.wrapping_add(x << 10);
        x ^= x >> 6;
    }
    x = x.wrapping_add(x << 3);
    x ^= x >> 11;
    x.wrapping_add(x << 15)
}

fn header_checksum(header: &[u8]) -> u32 {
    let mut h = header[..HEADER_LEN].to_vec();
    h[CHECKSUM_AT..CHECKSUM_AT + 4].fill(0);
    jenkins_signed(&h, CHECKSUM_SEED)
}

/// `SARC` + 4 dígitos. Qualquer outro nome é recusado: ele vira nome de pasta.
pub fn is_story_slot(name: &str) -> bool {
    name.strip_prefix("SARC")
        .is_some_and(|d| d.len() == 4 && d.bytes().all(|b| b.is_ascii_digit()))
}

/// Lê o cabeçalho sem precisar de chave. Confere tamanho e soma.
pub fn parse_header(raw: &[u8]) -> Result<Header, SaveError> {
    if !raw.starts_with(b"ASAV") {
        return Err(SaveError::UnknownFormat);
    }
    if raw.len() < HEADER_LEN + SEAL_LEN {
        return Err(SaveError::Damaged);
    }
    let field = |at| u32_at(raw, at).ok_or(SaveError::Damaged);
    if field(0x14)? as usize != HEADER_LEN {
        return Err(SaveError::UnknownFormat);
    }
    if field(CHECKSUM_AT)? != header_checksum(raw) {
        return Err(SaveError::Damaged);
    }
    let stored = field(0x168)? as usize;
    if stored > raw.len() || stored < HEADER_LEN + SEAL_LEN {
        return Err(SaveError::Damaged);
    }
    let seconds = u64::from(field(0x20)?) | (u64::from(field(0x24)?) << 32);
    let saved_at = i64::try_from(seconds)
        .ok()
        .and_then(|s| DateTime::from_timestamp(s, 0))
        .ok_or(SaveError::Damaged)?;
    let units: Vec<u16> = raw[0x28..0x128]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| u != 0)
        .collect();
    let slot = raw[0x128..CHECKSUM_AT]
        .split(|&b| b == 0)
        .next()
        .unwrap_or_default();
    Ok(Header {
        version: field(0x04)?,
        flags: field(0x10)?,
        saved_at,
        title: String::from_utf16_lossy(&units),
        slot: String::from_utf8_lossy(slot).into_owned(),
        stored,
    })
}

/// SHA-256 continuado de um estado que já absorveu um bloco de 64 bytes.
fn sha256_resume(state: &[u32; 8], message: &[u8]) -> [u8; 32] {
    let mut state = *state;
    let (blocks, rest) = message.as_chunks::<64>();
    for b in blocks {
        sha2::compress256(&mut state, &[*GenericArray::from_slice(b)]);
    }
    let mut tail = rest.to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    let bits = (64 + message.len() as u64).wrapping_mul(8);
    tail.extend_from_slice(&bits.to_be_bytes());
    for b in tail.as_chunks::<64>().0 {
        sha2::compress256(&mut state, &[*GenericArray::from_slice(b)]);
    }
    let mut out = [0u8; 32];
    for (chunk, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *chunk = word.to_be_bytes();
    }
    out
}

fn seal(keys: &SealKeys, covered: &[u8]) -> [u8; SEAL_LEN] {
    sha256_resume(&keys.outer, &sha256_resume(&keys.inner, covered))
}

/// O selo confere? Prova ao mesmo tempo que o save está inteiro e que as chaves servem.
pub fn seal_matches(keys: &SealKeys, raw: &[u8]) -> bool {
    let Ok(h) = parse_header(raw) else {
        return false;
    };
    let (covered, tail) = raw[..h.stored].split_at(h.stored - SEAL_LEN);
    seal(keys, covered) == *tail
}

fn check_story(raw: &[u8], version: u32) -> Result<Header, SaveError> {
    let h = parse_header(raw)?;
    if h.version != version || h.flags != STORY_FLAGS || !is_story_slot(&h.slot) {
        return Err(SaveError::UnknownFormat);
    }
    Ok(h)
}

/// Um save de história do PS5 que sabemos converter?
pub fn check_ps5_story(raw: &[u8]) -> Result<Header, SaveError> {
    check_story(raw, PS5_VERSION)
}

/// Um save de história do PC que sabemos converter?
pub fn check_pc_story(raw: &[u8]) -> Result<Header, SaveError> {
    check_story(raw, PC_VERSION)
}

/// Dados do espaço, que o PS5 repete no `param.sfo` (de onde sai a porcentagem do menu).
pub fn list_param(raw: &[u8]) -> Option<[u8; 4]> {
    raw.get(0x154..0x158)?.try_into().ok()
}

pub fn convert_to_pc(keys: &SealKeys, raw: &[u8]) -> Result<Vec<u8>, SaveError> {
    convert(keys, raw, PS5_VERSION, PC_VERSION)
}

pub fn convert_to_ps5(keys: &SealKeys, raw: &[u8]) -> Result<Vec<u8>, SaveError> {
    convert(keys, raw, PC_VERSION, PS5_VERSION)
}

/// Só muda versão, soma e selo. O resultado é conferido antes de sair daqui.
fn convert(keys: &SealKeys, raw: &[u8], from: u32, to: u32) -> Result<Vec<u8>, SaveError> {
    let h = check_story(raw, from)?;
    if !seal_matches(keys, raw) {
        return Err(SaveError::WrongKeys);
    }
    let end = h.stored - SEAL_LEN;
    let mut out = raw[..end].to_vec();
    put_u32(&mut out, 0x04, to);
    let sum = header_checksum(&out);
    put_u32(&mut out, CHECKSUM_AT, sum);
    let tag = seal(keys, &out);
    out.extend_from_slice(&tag);
    if !seal_matches(keys, &out) || out[HEADER_LEN..end] != raw[HEADER_LEN..end] {
        return Err(SaveError::VerifyFailed);
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    /// Chaves inventadas: nada a ver com as do jogo.
    pub fn fake_keys() -> SealKeys {
        SealKeys {
            inner: [1, 2, 3, 4, 5, 6, 7, 8],
            outer: [9, 10, 11, 12, 13, 14, 15, 16],
        }
    }

    pub fn fake_save(keys: &SealKeys, version: u32, slot: &str, title: &str, at: u64) -> Vec<u8> {
        let body: Vec<u8> = (0..160u32).map(|i| (i * 7 + at as u32) as u8).collect();
        let mut raw = vec![0u8; HEADER_LEN];
        raw[..4].copy_from_slice(b"ASAV");
        put_u32(&mut raw, 0x04, version);
        put_u32(&mut raw, 0x10, STORY_FLAGS);
        put_u32(&mut raw, 0x14, HEADER_LEN as u32);
        raw[0x20..0x28].copy_from_slice(&at.to_le_bytes());
        for (i, u) in title.encode_utf16().enumerate() {
            raw[0x28 + i * 2..0x2A + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        raw[0x128..0x128 + slot.len()].copy_from_slice(slot.as_bytes());
        put_u32(&mut raw, 0x168, (HEADER_LEN + body.len() + SEAL_LEN) as u32);
        let sum = header_checksum(&raw);
        put_u32(&mut raw, CHECKSUM_AT, sum);
        raw.extend_from_slice(&body);
        let tag = seal(keys, &raw);
        raw.extend_from_slice(&tag);
        raw
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    const INITIAL: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    /// O selo é um HMAC-SHA256 com os estados já iniciados: confere com a RFC 4231, caso 2.
    #[test]
    fn seal_matches_the_published_hmac_vector() {
        let state = |pad: u8| {
            let mut block = [pad; 64];
            for (b, k) in block.iter_mut().zip(b"Jefe") {
                *b ^= k;
            }
            let mut s = INITIAL;
            sha2::compress256(&mut s, &[*GenericArray::from_slice(&block)]);
            s
        };
        let keys = SealKeys {
            inner: state(0x36),
            outer: state(0x5c),
        };
        let hex: String = seal(&keys, b"what do ya want for nothing?")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            hex,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn header_gives_title_slot_and_date() {
        let raw = fake_save(&fake_keys(), 1, "SARC0003", "Missão é", 1_797_785_281);
        let h = parse_header(&raw).unwrap();
        assert_eq!(
            (h.title.as_str(), h.slot.as_str()),
            ("Missão é", "SARC0003")
        );
        assert_eq!(h.saved_at.timestamp(), 1_797_785_281);
    }

    #[test]
    fn conversion_changes_only_version_checksum_and_seal() {
        let k = fake_keys();
        let raw = fake_save(&k, 1, "SARC0000", "t", 5);
        let out = convert_to_pc(&k, &raw).unwrap();
        assert_eq!(parse_header(&out).unwrap().version, PC_VERSION);
        assert!(seal_matches(&k, &out));
        let changed: Vec<usize> = (0..raw.len() - SEAL_LEN)
            .filter(|&i| raw[i] != out[i])
            .collect();
        assert!(
            changed
                .iter()
                .all(|&i| (4..8).contains(&i) || (CHECKSUM_AT..CHECKSUM_AT + 4).contains(&i))
        );
    }

    #[test]
    fn going_back_to_the_ps5_restores_the_original() {
        let k = fake_keys();
        let raw = fake_save(&k, 1, "SARC0000", "t", 5);
        let pc = convert_to_pc(&k, &raw).unwrap();
        assert_eq!(convert_to_ps5(&k, &pc).unwrap(), raw);
        assert!(convert_to_ps5(&k, &raw).is_err());
    }

    #[test]
    fn padding_after_the_save_is_dropped() {
        let k = fake_keys();
        let raw = fake_save(&k, 1, "SARC0015", "auto", 5);
        let mut padded = raw.clone();
        padded.resize(raw.len() + 4096, 0);
        assert_eq!(
            convert_to_pc(&k, &padded).unwrap(),
            convert_to_pc(&k, &raw).unwrap()
        );
    }

    #[test]
    fn wrong_keys_and_changed_data_are_refused() {
        let k = fake_keys();
        let mut raw = fake_save(&k, 1, "SARC0000", "t", 5);
        let other = SealKeys {
            inner: [0; 8],
            outer: [0; 8],
        };
        assert!(matches!(
            convert_to_pc(&other, &raw),
            Err(SaveError::WrongKeys)
        ));
        raw[HEADER_LEN + 3] ^= 1;
        assert!(matches!(convert_to_pc(&k, &raw), Err(SaveError::WrongKeys)));
    }

    #[test]
    fn truncated_or_edited_header_is_damaged_and_never_panics() {
        let raw = fake_save(&fake_keys(), 1, "SARC0000", "t", 5);
        for n in 0..raw.len() {
            assert!(parse_header(&raw[..n]).is_err(), "{n}");
        }
        let mut edited = raw;
        edited[0x30] ^= 1;
        assert!(matches!(parse_header(&edited), Err(SaveError::Damaged)));
    }

    #[test]
    fn other_versions_and_slot_names_are_refused() {
        let k = fake_keys();
        for (version, slot) in [
            (2, "SARC0000"),
            (3, "SARC0000"),
            (1, "Player"),
            (1, "SARC..\\x"),
        ] {
            let raw = fake_save(&k, version, slot, "t", 5);
            assert!(matches!(
                check_ps5_story(&raw),
                Err(SaveError::UnknownFormat)
            ));
        }
        assert!(!is_story_slot("SARC00000") && !is_story_slot("sarc0000"));
    }
}
