//! Regras puras do formato do save: nada de arquivos, rede ou relógio.

pub mod asav;
pub mod container;
pub mod error;
pub mod keys;
pub mod param_sfo;
pub mod slayer;

pub use error::SaveError;
pub use keys::SealKeys;
