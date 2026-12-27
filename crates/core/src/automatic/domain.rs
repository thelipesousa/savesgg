//! Quais jogos entram no backup automático e o que cada resultado quer dizer.

use std::collections::BTreeSet;

use crate::config::Config;
use crate::destinations::{Destination, DestinationKind, counts_as_off_pc};
use crate::scan::{DetectedGame, ScanData, Source};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoOutcome {
    Copied {
        game_id: String,
        destination_id: String,
    },
    Unchanged {
        game_id: String,
        destination_id: String,
    },
    Queued {
        game_id: String,
        destination_id: String,
    },
    Failed {
        game_id: String,
        message: String,
        /// Vale tentar de novo daqui a pouco (arquivo em uso, save sumindo/mudando).
        retry: bool,
    },
}

/// O jogo pode ser copiado sem perguntar? Ignorados nunca; possíveis saves e jogos
/// grandes demais só depois de o usuário confirmar.
pub fn can_copy(g: &DetectedGame, scan: &ScanData, cfg: &Config) -> bool {
    let large = scan.result.over_limit.iter().any(|o| o.id == g.id);
    let needs_confirmation = g.source == Source::Heuristic || large;
    !cfg.ignored_games.contains(&g.id)
        && (!needs_confirmation || cfg.confirmed_games.contains(&g.id))
}

/// Jogos que entram em "copiar tudo".
pub fn all_backup_ids(scan: &ScanData, cfg: &Config) -> Vec<String> {
    scan.games()
        .filter(|g| can_copy(g, scan, cfg))
        .map(|g| g.id.clone())
        .collect()
}

/// Refazer a lista de destinos (registro, unidades, IOCTL USB) só quando um disco
/// entrou/saiu, a configuração mudou ou a cada 60 s — não a cada volta de 5 s.
pub fn needs_dest_refresh(
    prev_mask: Option<u32>,
    mask: u32,
    last_refresh: u64,
    now: u64,
    cfg_changed: bool,
) -> bool {
    prev_mask != Some(mask) || cfg_changed || now >= last_refresh + 60
}

/// Jogo copiado para um destino fora do PC deixa de estar em risco.
pub fn clear_protected(at_risk: &mut BTreeSet<String>, out: &[AutoOutcome], dests: &[Destination]) {
    for o in out {
        if let AutoOutcome::Copied {
            game_id,
            destination_id,
        }
        | AutoOutcome::Unchanged {
            game_id,
            destination_id,
        } = o
            && dests.iter().any(|d| {
                &d.id == destination_id
                        && counts_as_off_pc(d)
                        // na nuvem, só protege depois de subir (ver history/indice_enviado)
                        && !matches!(d.kind, DestinationKind::Cloud(_))
            })
        {
            at_risk.remove(game_id);
        }
    }
}
