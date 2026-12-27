//! Backup automático: copiar os jogos vencidos e esvaziar a fila de pendentes.

use std::path::Path;

use chrono::{DateTime, Utc};

use super::domain::{AutoOutcome, can_copy};
use super::locks::DestLocks;
use crate::CoreError;
use crate::backup::BackupOutcome;
use crate::config::Config;
use crate::destinations::{Destination, auto_targets};
use crate::paths::PathContext;
use crate::scan::{DetectedGame, ScanData};

/// O que o backup automático precisa do disco.
pub trait BackupStore {
    /// O jogo com os arquivos de agora (saves criados ou apagados desde a varredura).
    fn refresh(&self, game: &DetectedGame) -> DetectedGame;
    /// Limpa restos de uma cópia interrompida e cria a pasta do destino, se for o caso.
    fn prepare(&self, dest: &Destination);
    fn is_present(&self, root: &Path) -> bool;
    fn backup(
        &self,
        game: &DetectedGame,
        ctx: &PathContext,
        root: &Path,
        keep: usize,
        now: DateTime<Utc>,
    ) -> Result<BackupOutcome, CoreError>;
    /// Guarda o backup na fila de um destino que está fora.
    fn enqueue(
        &self,
        game: &DetectedGame,
        ctx: &PathContext,
        destination_id: &str,
        keep: usize,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError>;
    /// Versões na fila de um destino.
    fn queued(&self, destination_id: &str) -> usize;
    /// Envia a fila para o destino que voltou. Devolve quantas versões.
    fn flush(&self, dest: &Destination) -> Result<usize, CoreError>;
}

fn queue_lock_id(destination_id: &str) -> String {
    format!("pendente:{destination_id}")
}

/// Uma rodada do backup automático.
pub struct AutoBackup<'a> {
    pub store: &'a dyn BackupStore,
    pub cfg: &'a Config,
    pub dests: &'a [Destination],
    pub locks: &'a DestLocks,
}

impl AutoBackup<'_> {
    fn to_queue(
        &self,
        g: &DetectedGame,
        scan: &ScanData,
        destination_id: &str,
        now: DateTime<Utc>,
    ) -> AutoOutcome {
        let lock = self.locks.lock(&queue_lock_id(destination_id));
        let _g = lock.lock().unwrap_or_else(|e| e.into_inner());
        let keep = self.cfg.keep_for(&g.id);
        match self.store.enqueue(g, &scan.ctx, destination_id, keep, now) {
            Ok(()) => AutoOutcome::Queued {
                game_id: g.id.clone(),
                destination_id: destination_id.to_string(),
            },
            Err(e) => AutoOutcome::Failed {
                game_id: g.id.clone(),
                message: e.to_string(),
                retry: false,
            },
        }
    }

    fn to_destination(
        &self,
        g: &DetectedGame,
        scan: &ScanData,
        d: &Destination,
        now: DateTime<Utc>,
    ) -> AutoOutcome {
        let res = {
            let lock = self.locks.lock(&d.id);
            let _g = lock.lock().unwrap_or_else(|e| e.into_inner());
            self.store.prepare(d);
            let keep = self.cfg.keep_for(&g.id);
            self.store.backup(g, &scan.ctx, &d.root, keep, now)
        };
        let failed = |e: CoreError, retry| AutoOutcome::Failed {
            game_id: g.id.clone(),
            message: e.to_string(),
            retry,
        };
        match res {
            Ok(BackupOutcome::Created(_)) => AutoOutcome::Copied {
                game_id: g.id.clone(),
                destination_id: d.id.clone(),
            },
            Ok(BackupOutcome::Unchanged) => AutoOutcome::Unchanged {
                game_id: g.id.clone(),
                destination_id: d.id.clone(),
            },
            // Destino sumiu no meio (pendrive arrancado): vai para a fila.
            Err(CoreError::DestinationUnavailable(_)) => self.to_queue(g, scan, &d.id, now),
            Err(CoreError::Io(_)) if !self.store.is_present(&d.root) => {
                self.to_queue(g, scan, &d.id, now)
            }
            // O problema é na origem (save em uso, sumiu, mudando): tenta de novo.
            Err(e @ (CoreError::Io(_) | CoreError::FileLocked(_) | CoreError::FileChanged(_))) => {
                failed(e, true)
            }
            Err(e) => failed(e, false),
        }
    }

    /// Executa os backups vencidos.
    pub fn execute_due(
        &self,
        ids: &[String],
        scan: &ScanData,
        now: DateTime<Utc>,
    ) -> Vec<AutoOutcome> {
        let targets = auto_targets(self.cfg, self.dests);
        let mut out = Vec::new();
        for id in ids {
            let Some(g) = scan.find(id).filter(|g| can_copy(g, scan, self.cfg)) else {
                continue;
            };
            let g = self.store.refresh(g);
            if g.files.is_empty() {
                continue;
            }
            for d in &targets.available {
                out.push(self.to_destination(&g, scan, d, now));
            }
            for id in &targets.unavailable {
                out.push(self.to_queue(&g, scan, id, now));
            }
        }
        out
    }

    /// Envia os pendentes dos destinos que estão disponíveis. Devolve quantas versões.
    pub fn flush_all(&self) -> usize {
        let mut sent = 0;
        for d in auto_targets(self.cfg, self.dests).available {
            if self.store.queued(&d.id) == 0 {
                continue;
            }
            // Ordem fixa das travas (destino, depois a fila) para não haver impasse.
            let lock = self.locks.lock(&d.id);
            let _g = lock.lock().unwrap_or_else(|e| e.into_inner());
            let queue_lock = self.locks.lock(&queue_lock_id(&d.id));
            let _q = queue_lock.lock().unwrap_or_else(|e| e.into_inner());
            sent += self.store.flush(&d).unwrap_or(0);
        }
        sent
    }
}
