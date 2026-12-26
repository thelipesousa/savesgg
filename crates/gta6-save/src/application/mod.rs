//! Casos de uso: conferir, converter e desfazer.

pub mod convert;
pub mod export_ps5;
pub mod inspect;
pub mod ports;
pub mod undo;

#[cfg(test)]
pub(crate) mod fakes;
