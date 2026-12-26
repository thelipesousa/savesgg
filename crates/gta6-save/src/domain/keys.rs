//! Os dois estados secretos do selo. O valor nunca aparece em log nem em mensagem.

use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealKeys {
    pub inner: [u32; 8],
    pub outer: [u32; 8],
}

impl std::fmt::Debug for SealKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SealKeys(***)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_values() {
        let k = SealKeys {
            inner: [123_456; 8],
            outer: [654_321; 8],
        };
        assert_eq!(format!("{k:?}"), "SealKeys(***)");
    }
}
