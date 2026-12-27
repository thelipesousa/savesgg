//! Travas dos destinos.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Uma trava por destino: nunca dois backups gravando no mesmo destino ao mesmo tempo.
#[derive(Default)]
pub struct DestLocks(Mutex<HashMap<String, Arc<Mutex<()>>>>);

impl DestLocks {
    pub fn lock(&self, id: &str) -> Arc<Mutex<()>> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(id.to_string())
            .or_default()
            .clone()
    }
}
