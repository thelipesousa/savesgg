//! Quando uma pasta desconhecida tem cara de guardar saves.

use std::path::Path;

/// Pastas de primeiro nível que nunca são jogos.
const IGNORED: &[&str] = &[
    "microsoft",
    "google",
    "mozilla",
    "nvidia corporation",
    "packages",
    "temp",
    "intel",
    "amd",
    "adobe",
    "apple",
    "discord",
    "code",
    "npm",
    "nodejs",
    "python",
    "jetbrains",
    "spotify",
    "steam",
    "epic",
    "gog.com",
    "obs-studio",
    "zoom",
    "slack",
    "whatsapp",
    "telegram desktop",
    "ebwebview",
    "webview",
    "cache",
    "gpucache",
    "crashdumps",
    "crashes",
    "logs",
    "unity",
];

pub fn is_ignored(name: &str) -> bool {
    let n = name.to_lowercase();
    IGNORED.iter().any(|i| *i == n)
}

/// `strict` = só arquivos com "save" no nome ou extensões fortes (sem `.dat`).
pub fn looks_like_save(file: &Path, strict: bool) -> bool {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let strong = matches!(ext.as_str(), "sav" | "save" | "sl2" | "ess") || name.contains("save");
    strong || (!strict && ext == "dat")
}
