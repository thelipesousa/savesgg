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

/// Quanto um arquivo precisa parecer save, conforme o lugar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    /// Pastas quase só de jogos (`My Games`, `Saved Games`): até `.dat` serve.
    Any,
    /// Pastas de programas em geral: "save" no nome do arquivo.
    Name,
    /// Programa com navegador embutido (Electron), que guarda todo tipo de arquivo:
    /// extensão de save ou pasta de saves.
    Strong,
}

/// Extensões usadas só para saves.
const SAVE_EXTENSIONS: &[&str] = &["sav", "save", "sl2", "ess"];
const SAVE_FOLDERS: &[&str] = &["save", "saves", "savedata", "savegame", "savegames"];

fn lower(name: Option<&std::ffi::OsStr>) -> String {
    name.map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// `file`: caminho a partir da pasta do possível jogo.
pub fn looks_like_save(file: &Path, evidence: Evidence) -> bool {
    let ext = lower(file.extension());
    if SAVE_EXTENSIONS.contains(&ext.as_str()) {
        return true;
    }
    let named = lower(file.file_name()).contains("save");
    match evidence {
        Evidence::Any => named || ext == "dat",
        Evidence::Name => named,
        Evidence::Strong => file
            .ancestors()
            .skip(1)
            .any(|dir| SAVE_FOLDERS.contains(&lower(dir.file_name()).as_str())),
    }
}

/// Pelas subpastas, é um programa com navegador embutido?
pub fn has_embedded_browser(sub_dirs: &[std::path::PathBuf]) -> bool {
    let has = |name: &str| sub_dirs.iter().any(|d| lower(d.file_name()) == name);
    has("local storage") && (has("gpucache") || has("code cache"))
}
