//! `chives.dat` (`SLAYER1`): o save original guardado ao lado de uma cópia aberta.

/// Nome e conteúdo do primeiro save `ASAV` de dentro, se este arquivo for um `chives.dat`.
///
/// Formato: `SLAYER1\0`, versão (u32) e entradas de tamanho do nome (u32), nome,
/// tamanho dos dados (u64) e dados.
pub fn unwrap_save(data: &[u8]) -> Option<(String, &[u8])> {
    let mut rest = data.strip_prefix(b"SLAYER1\0")?.get(4..)?;
    while !rest.is_empty() {
        let (len, r) = rest.split_first_chunk::<4>()?;
        let (name, r) = r.split_at_checked(u32::from_le_bytes(*len) as usize)?;
        let (len, r) = r.split_first_chunk::<8>()?;
        let (body, r) = r.split_at_checked(usize::try_from(u64::from_le_bytes(*len)).ok()?)?;
        if body.starts_with(b"ASAV") {
            return Some((String::from_utf8_lossy(name).into_owned(), body));
        }
        rest = r;
    }
    None
}

#[cfg(test)]
pub(crate) fn wrap(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = b"SLAYER1\0\x01\0\0\0".to_vec();
    for (name, body) in entries {
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(body.len() as u64).to_le_bytes());
        out.extend_from_slice(body);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_save_after_other_entries() {
        let w = wrap(&[("x", b"nada"), ("SARC0000", b"ASAV123")]);
        assert_eq!(unwrap_save(&w), Some(("SARC0000".into(), &b"ASAV123"[..])));
    }

    #[test]
    fn cut_or_lying_sizes_give_nothing() {
        let w = wrap(&[("SARC0000", b"ASAV123")]);
        for n in 0..w.len() {
            assert_eq!(unwrap_save(&w[..n]), None);
        }
        let mut huge = w;
        huge[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(unwrap_save(&huge), None);
    }
}
