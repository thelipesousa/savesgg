//! O que já protege cada jogo e qual a prioridade de backup.

pub use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::manifest::Store;
use crate::paths::norm;
use crate::scan::DetectedGame;
use crate::sync_folders::{SyncProvider, SyncRoot};

/// Backup mais recente que o próprio app fez de um jogo.
pub trait BackupHistory {
    fn last_backup(&self, game_id: &str) -> Option<DateTime<Utc>>;
}

/// Dias até um backup do app deixar de contar como "recente".
pub const RECENT_BACKUP_DAYS: i64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "tipo", content = "valor", rename_all = "snake_case")]
pub enum Protection {
    #[serde(rename = "nuvem_da_loja")]
    StoreCloud(Store),
    /// O manifesto diz que o jogo tem nuvem, mas em outra loja (ou sem loja).
    #[serde(rename = "nuvem_nao_confirmada")]
    UnconfirmedCloud,
    #[serde(rename = "pasta_sincronizada")]
    SyncedFolder(SyncProvider),
    #[serde(rename = "backup_do_app")]
    AppBackup(DateTime<Utc>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    #[serde(rename = "alta")]
    High,
    #[serde(rename = "media")]
    Medium,
    #[serde(rename = "baixa")]
    Low,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Assessment {
    pub priority: Priority,
    pub protections: Vec<Protection>,
}

fn inside(path: &std::path::Path, root: &std::path::Path) -> bool {
    let p = norm(path).to_lowercase();
    let r = norm(root).to_lowercase();
    !r.is_empty() && (p == r || p.starts_with(&format!("{r}/")))
}

pub fn assess(
    game: &DetectedGame,
    sync_roots: &[SyncRoot],
    history: &dyn BackupHistory,
    now: DateTime<Utc>,
) -> Assessment {
    let c = game.cloud;
    let any_cloud = c.steam || c.epic || c.gog || c.origin || c.uplay;
    let confirmed = match game.store {
        Store::Steam => c.steam,
        Store::Epic => c.epic,
        Store::Gog => c.gog,
        Store::Xbox => true,
        Store::Emulator | Store::NoStore => false,
    };
    let mut protections = Vec::new();
    let mut low = false;
    let mut medium = false;
    if confirmed {
        protections.push(Protection::StoreCloud(game.store));
        low = true;
    } else if any_cloud {
        protections.push(Protection::UnconfirmedCloud);
        medium = true;
    }
    if !game.save_roots.is_empty()
        && let Some(sr) = sync_roots
            .iter()
            .find(|sr| game.save_roots.iter().all(|r| inside(r, &sr.path)))
    {
        protections.push(Protection::SyncedFolder(sr.provider));
        low = true;
    }
    if let Some(last) = history.last_backup(&game.id) {
        protections.push(Protection::AppBackup(last));
        if now - last <= chrono::Duration::days(RECENT_BACKUP_DAYS) {
            low = true;
        } else {
            medium = true;
        }
    }
    let priority = if low {
        Priority::Low
    } else if medium {
        Priority::Medium
    } else {
        Priority::High
    };
    Assessment {
        priority,
        protections,
    }
}

/// Alta → Média → Baixa; dentro de cada uma, o jogado mais recentemente primeiro
/// (sem data vai para o fim) e depois por nome.
pub fn sort_for_display(items: &mut [(DetectedGame, Assessment)]) {
    items.sort_by_key(|(g, a)| {
        (
            a.priority,
            std::cmp::Reverse(g.last_modified),
            g.name.to_lowercase(),
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{CloudFlags, Store};
    use crate::scan::{DetectedGame, Source};
    use crate::sync_folders::{SyncProvider, SyncRoot};
    use chrono::{Duration, TimeZone, Utc};
    use std::collections::HashMap;
    use std::path::PathBuf;

    struct FakeHistory(HashMap<String, DateTime<Utc>>);
    impl BackupHistory for FakeHistory {
        fn last_backup(&self, game_id: &str) -> Option<DateTime<Utc>> {
            self.0.get(game_id).copied()
        }
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 12, 0, 0).unwrap()
    }

    fn game(store: Store, cloud: CloudFlags, root: &str) -> DetectedGame {
        DetectedGame {
            id: "jogo".into(),
            name: "Jogo".into(),
            store,
            save_roots: vec![PathBuf::from(root)],
            files: vec![PathBuf::from(root).join("a.sav")],
            total_bytes: 1,
            cloud,
            source: Source::Manifest,
            exe_hint: None,
            base: None,
            root: None,
            store_game_id: None,
            patterns: Vec::new(),
            steam_app_id: None,
            last_modified: None,
        }
    }

    fn no_backups() -> FakeHistory {
        FakeHistory(HashMap::new())
    }

    const ROOT: &str = r"C:\Users\João\Saved Games\Jogo";

    #[test]
    fn nothing_protecting_is_high() {
        let a = assess(
            &game(Store::NoStore, CloudFlags::default(), ROOT),
            &[],
            &no_backups(),
            now(),
        );
        assert_eq!(a.priority, Priority::High);
        assert!(a.protections.is_empty());
    }

    #[test]
    fn steam_with_cloud_is_low() {
        let cloud = CloudFlags {
            steam: true,
            ..Default::default()
        };
        let a = assess(&game(Store::Steam, cloud, ROOT), &[], &no_backups(), now());
        assert_eq!(a.priority, Priority::Low);
        assert_eq!(a.protections, vec![Protection::StoreCloud(Store::Steam)]);
    }

    #[test]
    fn gog_with_only_the_steam_flag_is_medium() {
        let cloud = CloudFlags {
            steam: true,
            ..Default::default()
        };
        let a = assess(&game(Store::Gog, cloud, ROOT), &[], &no_backups(), now());
        assert_eq!(a.priority, Priority::Medium);
        assert_eq!(a.protections, vec![Protection::UnconfirmedCloud]);
    }

    #[test]
    fn no_store_with_a_flag_is_medium() {
        let cloud = CloudFlags {
            epic: true,
            ..Default::default()
        };
        let a = assess(
            &game(Store::NoStore, cloud, ROOT),
            &[],
            &no_backups(),
            now(),
        );
        assert_eq!(a.priority, Priority::Medium);
    }

    #[test]
    fn xbox_is_always_confirmed() {
        let a = assess(
            &game(Store::Xbox, CloudFlags::default(), ROOT),
            &[],
            &no_backups(),
            now(),
        );
        assert_eq!(a.priority, Priority::Low);
    }

    #[test]
    fn inside_onedrive_is_low() {
        let g = game(
            Store::NoStore,
            CloudFlags::default(),
            r"C:\Users\João\OneDrive\Documentos\My Games\X",
        );
        let roots = [SyncRoot {
            provider: SyncProvider::OneDrive,
            path: PathBuf::from(r"c:\users\joão\onedrive"),
        }];
        let a = assess(&g, &roots, &no_backups(), now());
        assert_eq!(a.priority, Priority::Low);
        assert_eq!(
            a.protections,
            vec![Protection::SyncedFolder(SyncProvider::OneDrive)]
        );
    }

    #[test]
    fn similar_prefix_does_not_count() {
        let g = game(
            Store::NoStore,
            CloudFlags::default(),
            r"C:\Users\João\OneDrive2\X",
        );
        let roots = [SyncRoot {
            provider: SyncProvider::OneDrive,
            path: PathBuf::from(r"C:\Users\João\OneDrive"),
        }];
        assert_eq!(
            assess(&g, &roots, &no_backups(), now()).priority,
            Priority::High
        );
    }

    #[test]
    fn backup_8_days_old_is_medium() {
        let h = FakeHistory(HashMap::from([(
            "jogo".to_string(),
            now() - Duration::days(8),
        )]));
        let a = assess(
            &game(Store::NoStore, CloudFlags::default(), ROOT),
            &[],
            &h,
            now(),
        );
        assert_eq!(a.priority, Priority::Medium);
    }

    #[test]
    fn backup_6_days_old_is_low() {
        let h = FakeHistory(HashMap::from([(
            "jogo".to_string(),
            now() - Duration::days(6),
        )]));
        let a = assess(
            &game(Store::NoStore, CloudFlags::default(), ROOT),
            &[],
            &h,
            now(),
        );
        assert_eq!(a.priority, Priority::Low);
        assert_eq!(
            a.protections,
            vec![Protection::AppBackup(now() - Duration::days(6))]
        );
    }

    #[test]
    fn high_comes_first() {
        let make = |name: &str, p: Priority| {
            let mut g = game(Store::NoStore, CloudFlags::default(), ROOT);
            g.name = name.into();
            (
                g,
                Assessment {
                    priority: p,
                    protections: vec![],
                },
            )
        };
        let mut v = vec![
            make("b", Priority::Low),
            make("Zeta", Priority::High),
            make("m", Priority::Medium),
            make("alfa", Priority::High),
        ];
        sort_for_display(&mut v);
        let names: Vec<_> = v.iter().map(|(g, _)| g.name.as_str()).collect();
        assert_eq!(names, ["alfa", "Zeta", "m", "b"]);
    }

    #[test]
    fn sorts_by_priority_then_last_played() {
        let make = |name: &str, hours: Option<i64>| {
            let mut g = game(Store::NoStore, CloudFlags::default(), ROOT);
            g.name = name.into();
            g.last_modified = hours.map(|h| now() - Duration::hours(h));
            (
                g,
                Assessment {
                    priority: Priority::High,
                    protections: vec![],
                },
            )
        };
        let mut v = vec![
            make("antigo", Some(48)),
            make("sem data", None),
            make("recente", Some(1)),
        ];
        sort_for_display(&mut v);
        let names: Vec<_> = v.iter().map(|(g, _)| g.name.as_str()).collect();
        assert_eq!(names, ["recente", "antigo", "sem data"]);
    }
}
