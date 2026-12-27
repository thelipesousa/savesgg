//! Sugestões para saves de jogos que o manifesto não conhece.

use std::path::PathBuf;

use super::ports::Disk;
use crate::paths::PathContext;
use crate::scan::domain::suggestions::{is_ignored, looks_like_save};

/// Um candidato: (nome sugerido, pasta).
pub struct Candidate {
    pub name: String,
    pub dir: PathBuf,
}

/// Pastas com cara de save nos lugares típicos.
pub fn candidates(disk: &dyn Disk, ctx: &PathContext) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut push = |dir: PathBuf, strict: bool| {
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !is_ignored(&name) && disk.any_file(&dir, 4, &|file| looks_like_save(file, strict)) {
            out.push(Candidate { name, dir });
        }
    };
    for d in disk.sub_dirs(&ctx.documents.join("My Games")) {
        push(d, false);
    }
    for d in disk.sub_dirs(&ctx.home.join("Saved Games")) {
        push(d, false);
    }
    for company in disk.sub_dirs(&ctx.local_app_data_low) {
        let cname = company
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if is_ignored(&cname) {
            continue;
        }
        for d in disk.sub_dirs(&company) {
            push(d, false);
        }
    }
    for d in disk.sub_dirs(&ctx.app_data) {
        push(d, true);
    }
    out
}
