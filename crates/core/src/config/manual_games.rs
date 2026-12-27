//! Regras dos jogos adicionados à mão.

use super::{Config, ManualGame};
use crate::scan::{DetectedGame, game_id};

/// Acrescenta um jogo manual, recusando nome que gera o mesmo id de outro.
pub fn add_manual(c: &mut Config, m: ManualGame) -> Result<(), String> {
    let id = game_id(&m.name);
    if c.manual_games.iter().any(|g| game_id(&g.name) == id) {
        return Err("Já existe um jogo com esse nome".into());
    }
    c.manual_games.push(m);
    Ok(())
}

/// O nome gera o id de um jogo manual ou de um jogo já detectado na varredura?
/// (Ids iguais seriam trocados por `dedupe_ids` e o jogo detectado perderia o histórico.)
pub fn is_name_taken(name: &str, manual_games: &[ManualGame], scanned: &[&DetectedGame]) -> bool {
    let id = game_id(name);
    manual_games.iter().any(|g| game_id(&g.name) == id)
        || scanned.iter().any(|g| g.id == id || game_id(&g.name) == id)
}

/// Tira um jogo manual da configuração (os backups continuam). Procura pelo nome que
/// a varredura mostrou (o id pode ter sido trocado por `dedupe_ids`); sem ele, pelo id.
pub fn remove_manual(c: &mut Config, game_id: &str, scanned_name: Option<&str>) -> bool {
    let before = c.manual_games.len();
    c.manual_games.retain(|g| match scanned_name {
        Some(name) => g.name != name,
        None => crate::scan::game_id(&g.name) != game_id,
    });
    c.manual_games.len() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manual(name: &str) -> ManualGame {
        ManualGame {
            name: name.into(),
            save_dir: "D:/Jogos/X".into(),
            exe: None,
        }
    }

    #[test]
    fn add_manual_refuses_a_repeated_name() {
        let mut c = Config::default();
        add_manual(&mut c, manual("Meu Jogo")).unwrap();
        assert!(add_manual(&mut c, manual("meu jogo!")).is_err());
        assert_eq!(c.manual_games.len(), 1);
    }

    #[test]
    fn remove_manual_drops_it_from_the_config() {
        let mut c = Config::default();
        add_manual(&mut c, manual("Meu Jogo")).unwrap();
        add_manual(&mut c, manual("Outro")).unwrap();
        assert!(remove_manual(&mut c, "meu-jogo", None));
        assert_eq!(c.manual_games.len(), 1);
        assert_eq!(c.manual_games[0].name, "Outro");
        assert!(!remove_manual(&mut c, "meu-jogo", None));
    }

    #[test]
    fn remove_manual_uses_the_scanned_name_when_the_id_changed() {
        // dedupe_ids pode trocar o id ("hades" vira "hades-1a2b"); o nome continua o mesmo.
        let mut c = Config::default();
        add_manual(&mut c, manual("Hades")).unwrap();
        assert!(remove_manual(&mut c, "hades-1a2b", Some("Hades")));
        assert!(c.manual_games.is_empty());
    }

    #[test]
    fn name_of_a_detected_game_is_taken() {
        let c = Config::default();
        let mut detected = crate::watch::process::tests::game("hades", None, None, "C:/s");
        detected.name = "Hades".into();
        assert!(is_name_taken("hades", &c.manual_games, &[&detected]));
        assert!(!is_name_taken("Celeste", &c.manual_games, &[&detected]));
    }
}
