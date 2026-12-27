//! Porta: o que a busca precisa saber do disco.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

/// Arquivos de save achados e as pastas-raiz deles.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub files: BTreeSet<PathBuf>,
    pub roots: BTreeSet<PathBuf>,
}

pub trait Disk {
    /// Resolve um padrão já expandido (com `*` e `?`) e junta o que achou em `found`.
    fn collect(&mut self, pattern: &str, found: &mut Found);
    /// Todos os arquivos de uma pasta e das subpastas.
    fn files_under(&self, dir: &Path) -> BTreeSet<PathBuf>;
    /// Soma dos tamanhos e data de modificação mais nova.
    fn size_and_newest(&self, files: &BTreeSet<PathBuf>) -> (u64, Option<DateTime<Utc>>);
    fn is_file(&self, path: &Path) -> bool;
    /// Subpastas diretas, em ordem.
    fn sub_dirs(&self, dir: &Path) -> Vec<PathBuf>;
    /// Algum arquivo, até `depth` níveis abaixo, serve?
    fn any_file(&self, dir: &Path, depth: usize, wanted: &dyn Fn(&Path) -> bool) -> bool;
}
