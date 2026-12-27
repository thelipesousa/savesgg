//! Decide quando fazer o backup automático de cada jogo.
//!
//! O tempo é sempre em segundos monotônicos (`Instant`), nunca a hora do relógio:
//! suspender o PC ou ajustar o relógio não pode adiantar nem atrasar backups.

use std::collections::{BTreeMap, BTreeSet};

/// Espera depois de o jogo fechar (o jogo pode gravar ao sair).
pub const WAIT_AFTER_CLOSE: u64 = 10;
/// Silêncio da pasta de save antes de copiar (jogos sem processo conhecido).
pub const FOLDER_QUIET_TIME: u64 = 120;
/// Esperas entre tentativas quando o save ainda está em uso depois de fechar
/// (Steam Cloud, launcher, relatório de erro segurando o arquivo).
pub const RETRY_WAITS: [u64; 3] = [30, 120, 600];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    GameOpened(String),
    GameClosed(String),
    FolderChanged(String),
}

#[derive(Debug, Default)]
pub struct Scheduler {
    /// jogo → quando o backup vence
    deadlines: BTreeMap<String, u64>,
    running: BTreeSet<String>,
    /// Pasta mudou com o jogo aberto: copia ao fechar.
    dirty: BTreeSet<String>,
    /// Tentativas já feitas desde o último fechamento/mudança.
    attempts: BTreeMap<String, usize>,
    last_now: u64,
}

impl Scheduler {
    pub fn new() -> Self {
        Self::default()
    }

    fn clock(&mut self, now: u64) -> u64 {
        self.last_now = self.last_now.max(now);
        self.last_now
    }

    pub fn on_event(&mut self, ev: WatchEvent, now: u64) {
        let now = self.clock(now);
        match ev {
            WatchEvent::GameOpened(id) => {
                self.deadlines.remove(&id);
                self.running.insert(id);
            }
            WatchEvent::GameClosed(id) => {
                self.running.remove(&id);
                self.dirty.remove(&id);
                self.attempts.remove(&id);
                self.deadlines.insert(id, now + WAIT_AFTER_CLOSE);
            }
            WatchEvent::FolderChanged(id) => {
                if self.running.contains(&id) {
                    self.dirty.insert(id);
                } else {
                    self.deadlines.insert(id, now + FOLDER_QUIET_TIME);
                }
            }
        }
    }

    /// Agenda nova tentativa com espera crescente. Devolve `false` quando já
    /// esgotou as tentativas (o próximo fechamento do jogo recomeça).
    pub fn retry(&mut self, id: &str, now: u64) -> bool {
        let now = self.clock(now);
        let n = self.attempts.entry(id.to_string()).or_default();
        let Some(wait) = RETRY_WAITS.get(*n) else {
            return false;
        };
        *n += 1;
        self.deadlines.insert(id.to_string(), now + wait);
        true
    }

    /// Backup deu certo: zera as tentativas.
    pub fn succeeded(&mut self, id: &str) {
        self.attempts.remove(id);
    }

    /// Jogos cujo backup venceu (em ordem de id); já saem da agenda.
    pub fn due(&mut self, now: u64) -> Vec<String> {
        let now = self.clock(now);
        let ready: Vec<String> = self
            .deadlines
            .iter()
            .filter(|(_, t)| **t <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in &ready {
            self.deadlines.remove(id);
        }
        ready
    }

    /// Jogos abertos agora.
    pub fn running(&self) -> Vec<String> {
        self.running.iter().cloned().collect()
    }

    /// Backups agendados que ainda não venceram.
    pub fn pending_count(&self) -> usize {
        self.deadlines.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn closing_schedules_in_10s() {
        let mut sc = Scheduler::new();
        sc.on_event(WatchEvent::GameClosed("a".into()), 100);
        assert!(sc.due(109).is_empty());
        assert_eq!(sc.due(110), s(&["a"]));
        assert!(sc.due(111).is_empty(), "não repete");
    }

    #[test]
    fn folder_changes_push_the_deadline() {
        let mut sc = Scheduler::new();
        sc.on_event(WatchEvent::FolderChanged("a".into()), 0);
        sc.on_event(WatchEvent::FolderChanged("a".into()), 60);
        assert!(sc.due(150).is_empty());
        assert_eq!(sc.due(180), s(&["a"]));
    }

    #[test]
    fn folder_change_while_playing_only_marks() {
        let mut sc = Scheduler::new();
        sc.on_event(WatchEvent::GameOpened("a".into()), 0);
        sc.on_event(WatchEvent::FolderChanged("a".into()), 10);
        assert!(sc.due(500).is_empty());
        sc.on_event(WatchEvent::GameClosed("a".into()), 600);
        assert_eq!(sc.due(610), s(&["a"]));
    }

    #[test]
    fn opening_cancels_the_folder_schedule() {
        let mut sc = Scheduler::new();
        sc.on_event(WatchEvent::FolderChanged("a".into()), 0);
        sc.on_event(WatchEvent::GameOpened("a".into()), 30);
        assert!(sc.due(200).is_empty());
    }

    #[test]
    fn stopping_without_an_exit_event_also_schedules() {
        // Crash: o jogo abre e o processo some sem nada no meio.
        let mut sc = Scheduler::new();
        sc.on_event(WatchEvent::GameOpened("a".into()), 0);
        sc.on_event(WatchEvent::GameClosed("a".into()), 5);
        assert_eq!(sc.due(15), s(&["a"]));
        assert!(sc.running().is_empty());
    }

    #[test]
    fn monotonic_time_does_not_go_back() {
        let mut sc = Scheduler::new();
        sc.on_event(WatchEvent::GameClosed("a".into()), 100);
        assert!(sc.due(50).is_empty());
        assert_eq!(sc.due(110), s(&["a"]));
    }

    #[test]
    fn running_and_pending() {
        let mut sc = Scheduler::new();
        sc.on_event(WatchEvent::GameOpened("a".into()), 0);
        sc.on_event(WatchEvent::FolderChanged("b".into()), 0);
        assert_eq!(sc.running(), s(&["a"]));
        assert_eq!(sc.pending_count(), 1);
    }

    #[test]
    fn retry_waits_grow() {
        let mut sc = Scheduler::new();
        assert!(sc.retry("a", 100));
        assert!(sc.due(129).is_empty());
        assert_eq!(sc.due(130), s(&["a"]));
        assert!(sc.retry("a", 130));
        assert!(sc.due(249).is_empty());
        assert_eq!(sc.due(250), s(&["a"]));
        assert!(sc.retry("a", 250));
        assert_eq!(sc.due(850), s(&["a"]));
        assert!(!sc.retry("a", 850), "depois de 3 tentativas desiste");
        assert!(sc.due(5000).is_empty());
    }

    #[test]
    fn closing_again_resets_retries() {
        let mut sc = Scheduler::new();
        for t in [0, 30, 150] {
            sc.retry("a", t);
        }
        sc.on_event(WatchEvent::GameClosed("a".into()), 1000);
        assert!(sc.retry("a", 1010));
    }

    #[test]
    fn games_are_due_in_order() {
        let mut sc = Scheduler::new();
        sc.on_event(WatchEvent::GameClosed("b".into()), 0);
        sc.on_event(WatchEvent::GameClosed("a".into()), 0);
        assert_eq!(sc.due(10), s(&["a", "b"]));
    }
}
