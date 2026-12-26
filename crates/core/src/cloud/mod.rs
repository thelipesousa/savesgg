//! Contas de nuvem (Google Drive): a conta vira um destino com uma pasta local de
//! preparação no formato de sempre, e o enviador sincroniza essa pasta com a nuvem.
//!
//! Camadas: `domain` (regras), `application` (sincronizar, por portas) e
//! `infrastructure` (disco, HTTP e Google Drive). As dependências só apontam para dentro.
//!
//! Alguns nomes continuam em português porque já estão gravados nos PCs: a pasta
//! `nuvem`, o `estado.json` e os campos da conta (ver `tests/cloud_compat.rs`).

pub mod application;
pub mod domain;
pub mod infrastructure;

#[cfg(test)]
mod fake;
#[cfg(test)]
mod sync_tests;

pub use application::ports::{CloudStorage, RemoteItem, StagingArea};
pub use application::sync;
pub use domain::account::{CloudAccount, CloudProvider, staging_folder};
pub use domain::error::CloudError;
pub use infrastructure::staging::FsStaging;
