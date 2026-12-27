//! Manifesto de locais de save: os dados e a leitura do YAML.

pub use crate::scan::domain::manifest::*;
pub use crate::scan::infrastructure::manifest_yaml::parse;

#[cfg(test)]
mod tests {
    use super::*;

    fn mini() -> Manifest {
        parse(include_str!("../tests/fixtures/manifest-mini.yaml")).unwrap()
    }

    #[test]
    fn parse_mini() {
        let m = mini();
        assert_eq!(m.games.len(), 5);
        let er = &m.games["Elden Ring"];
        assert_eq!(er.steam_id, Some(1245620));
        assert!(er.cloud.steam);
        assert_eq!(er.install_dir, vec!["ELDEN RING".to_string()]);
        assert_eq!(m.games["Hollow Knight"].gog_id, Some(1308320804));
    }

    #[test]
    fn skips_linux_and_config() {
        let m = mini();
        let p = m.games["Hollow Knight"].save_paths_for(Some(Store::Steam));
        assert!(p.contains(&"<home>/AppData/LocalLow/Team Cherry/Hollow Knight/*.dat"));
        assert!(!p.iter().any(|x| x.contains("xdgConfig")), "{p:?}");
        assert!(!p.iter().any(|x| x.ends_with("Config.ini")), "{p:?}");
    }

    #[test]
    fn filters_by_store() {
        let m = mini();
        let hk = &m.games["Hollow Knight"];
        let steam = hk.save_paths_for(Some(Store::Steam));
        assert!(!steam.iter().any(|x| x.contains("wgs")), "{steam:?}");
        let xbox = hk.save_paths_for(Some(Store::Xbox));
        assert!(xbox.iter().any(|x| x.contains("wgs")), "{xbox:?}");
    }

    #[test]
    fn no_store_accepts_rules_of_any_store() {
        let m = mini();
        let p = m.games["Hollow Knight"].save_paths_for(None);
        assert!(p.iter().any(|x| x.contains("wgs")), "{p:?}");
        assert!(p.iter().any(|x| x.ends_with("*.dat")), "{p:?}");
    }

    #[test]
    fn ignores_unknown_fields() {
        let y = "Jogo:\n  registry:\n    HKEY_CURRENT_USER/X: {}\n  qualquer: 1\n  files:\n    \"<base>/s.sav\":\n      tags: [save]\n";
        let m = parse(y).unwrap();
        assert_eq!(m.games["Jogo"].save_paths_for(None), vec!["<base>/s.sav"]);
    }

    /// Lê o manifesto completo: `SAVESGG_MANIFEST=<arquivo> cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn parses_the_real_manifest() {
        let path = std::env::var("SAVESGG_MANIFEST").expect("defina SAVESGG_MANIFEST");
        let t = std::time::Instant::now();
        let m = parse(&std::fs::read_to_string(path).unwrap()).unwrap();
        eprintln!("{} jogos em {:?}", m.games.len(), t.elapsed());
        assert!(m.games.len() > 10_000);
    }

    #[test]
    fn invalid_yaml_is_an_error() {
        assert!(parse("isso: [nao fecha").is_err());
    }
}
