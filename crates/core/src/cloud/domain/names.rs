//! Validação dos nomes que vêm da nuvem, antes de virarem caminho no PC
//! (protege contra travessia de caminho e arquivos estranhos).

/// Id de jogo: `[a-z0-9-]`, de 1 a 100 caracteres.
pub fn is_valid_game(s: &str) -> bool {
    (1..=100).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Nome de versão: `AAAA-MM-DD_HH-MM-SS`, com sufixo opcional `_N` (o que o motor de
/// backup usa quando duas versões caem no mesmo segundo) ou `-N`.
pub fn is_valid_version(stem: &str) -> bool {
    let b = stem.as_bytes();
    if b.len() < 19 {
        return false;
    }
    let base_ok = b[..19].iter().enumerate().all(|(i, c)| match i {
        4 | 7 | 13 | 16 => *c == b'-',
        10 => *c == b'_',
        _ => c.is_ascii_digit(),
    });
    let suffix = &b[19..];
    base_ok
        && (suffix.is_empty()
            || (suffix.len() >= 2
                && (suffix[0] == b'-' || suffix[0] == b'_')
                && suffix[1..].iter().all(u8::is_ascii_digit)))
}

/// Arquivo de versão vindo da nuvem: devolve o nome da versão e a extensão.
pub fn parse_remote_file(name: &str) -> Option<(String, &'static str)> {
    let (stem, ext) = name.rsplit_once('.')?;
    let ext = match ext {
        "zip" => "zip",
        "json" => "json",
        _ => return None,
    };
    is_valid_version(stem).then(|| (stem.to_string(), ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_game_accepts_slug() {
        assert!(is_valid_game("elden-ring"));
        assert!(is_valid_game("hades-ii-1a2b"));
        assert!(!is_valid_game("../x"));
        assert!(!is_valid_game("Jogo X"));
        assert!(!is_valid_game(""));
        assert!(!is_valid_game(&"a".repeat(101)));
    }

    #[test]
    fn valid_version_format() {
        assert!(is_valid_version("2026-11-20_21-40-05"));
        assert!(is_valid_version("2026-11-20_21-40-05-2"));
        // o motor de backup usa `_N` quando duas versões caem no mesmo segundo
        assert!(is_valid_version("2026-11-20_21-40-05_2"));
        assert!(!is_valid_version("2026-11-20_21-40-05_"));
        assert!(!is_valid_version("2026-11-20"));
        assert!(!is_valid_version("../a"));
        assert!(!is_valid_version("2026-11-20_21-40-05-"));
    }

    #[test]
    fn remote_file_is_only_zip_or_json() {
        assert_eq!(
            parse_remote_file("2026-11-20_21-40-05.zip"),
            Some(("2026-11-20_21-40-05".to_string(), "zip"))
        );
        assert_eq!(
            parse_remote_file("2026-11-20_21-40-05.json"),
            Some(("2026-11-20_21-40-05".to_string(), "json"))
        );
        assert_eq!(parse_remote_file("a.exe"), None);
        assert_eq!(parse_remote_file("../2026-11-20_21-40-05.json"), None);
    }
}
