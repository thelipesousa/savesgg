//! Configuração do app em `%APPDATA%\SavesGG\config.json`.

pub mod domain;
pub mod infrastructure;
pub mod manual_games;

pub use domain::{
    Config, GAME_VIEWS, KEEP_MAX, KEEP_MIN, ManualGame, THEMES, validate_choice, validate_keep,
};
pub use manual_games::{add_manual, is_name_taken, remove_manual};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn default_config() {
        let t = tempfile::tempdir().unwrap();
        let c = Config::load_or_default(&t.path().join("config.json"));
        assert_eq!(c.version, 1);
        assert_eq!(c.keep_versions, 10);
        assert_eq!(c.theme, "gamer");
        assert!(c.auto_destinations.is_empty());
    }

    #[test]
    fn config_round_trip() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("sub/config.json");
        let mut c = Config::default();
        c.auto_destinations
            .push("sync:c:/users/ana/onedrive".into());
        c.per_game_keep.insert("elden-ring".into(), 3);
        c.ignored_games.push("ebwebview".into());
        c.manual_games.push(ManualGame {
            name: "Meu Jogo".into(),
            save_dir: "D:/Jogos/Meu".into(),
            exe: None,
        });
        c.save(&p).unwrap();
        assert_eq!(Config::load_or_default(&p), c);
    }

    #[test]
    fn corrupted_config_uses_defaults_and_keeps_a_copy() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.json");
        fs::write(&p, "{ isso não é json").unwrap();
        let c = Config::load_or_default(&p);
        assert_eq!(c, Config::default());
        assert!(t.path().join("config.json.corrompido").is_file());
    }

    #[test]
    fn old_config_gets_defaults() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.json");
        fs::write(&p, r#"{"version":1,"keep_versions":7,"theme":"gamer"}"#).unwrap();
        let c = Config::load_or_default(&p);
        assert_eq!(c.keep_versions, 7);
        assert!(c.autostart);
        assert!(!c.auto_paused);
    }

    #[test]
    fn config_with_bom_is_read() {
        // Bloco de Notas e PowerShell 5.1 gravam UTF-8 com BOM.
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.json");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(br#"{"version":1,"keep_versions":4,"theme":"gamer"}"#);
        fs::write(&p, bytes).unwrap();
        let c = Config::load_or_default(&p);
        assert_eq!(c.keep_versions, 4);
        assert!(!t.path().join("config.json.corrompido").exists());
    }

    #[test]
    fn invalid_theme_uses_the_default() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.json");
        fs::write(&p, r#"{"version":1,"theme":"azul","game_view":"mosaico"}"#).unwrap();
        let c = Config::load_or_default(&p);
        assert_eq!(c.theme_or_default(), "gamer");
        assert_eq!(c.game_view_or_default(), "lista");
        let ok = Config {
            theme: "pastel".into(),
            game_view: "grade".into(),
            ..Default::default()
        };
        assert_eq!(ok.theme_or_default(), "pastel");
        assert_eq!(ok.game_view_or_default(), "grade");
    }

    #[test]
    fn old_config_shows_the_wizard() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.json");
        fs::write(&p, r#"{"version":1}"#).unwrap();
        let c = Config::load_or_default(&p);
        assert!(!c.wizard_done);
        assert_eq!(c.game_view, "lista");
    }

    #[test]
    fn keep_out_of_range_is_clamped() {
        let mut c = Config::default();
        c.per_game_keep.insert("zero".into(), 0);
        c.per_game_keep.insert("mil".into(), 1000);
        assert_eq!(c.keep_for("zero"), 1);
        assert_eq!(c.keep_for("mil"), 100);
        c.keep_versions = 0;
        assert_eq!(c.keep_for("outro"), 1);
    }

    #[test]
    fn validate_keep_rejects_0_and_101() {
        assert!(validate_keep(0).is_err());
        assert!(validate_keep(101).is_err());
        assert_eq!(validate_keep(1), Ok(1));
        assert_eq!(validate_keep(100), Ok(100));
    }

    #[test]
    fn old_config_without_cloud_accounts() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("config.json");
        fs::write(&p, r#"{"version":1}"#).unwrap();
        assert!(Config::load_or_default(&p).cloud_accounts.is_empty());
    }

    #[test]
    fn keep_per_game() {
        let mut c = Config::default();
        c.per_game_keep.insert("hades-ii".into(), 3);
        assert_eq!(c.keep_for("hades-ii"), 3);
        assert_eq!(c.keep_for("outro"), 10);
    }

    #[test]
    fn validates_theme_and_game_view() {
        assert!(validate_choice("pastel", &THEMES).is_ok());
        assert!(validate_choice("azul", &THEMES).is_err());
        assert!(validate_choice("grade", &GAME_VIEWS).is_ok());
        assert!(validate_choice("", &GAME_VIEWS).is_err());
    }
}
