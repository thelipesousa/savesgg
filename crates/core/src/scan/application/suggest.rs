//! Sugestões para saves de jogos que o manifesto não conhece.

use std::path::PathBuf;

use super::ports::Disk;
use crate::paths::PathContext;
use crate::scan::domain::game::{game_id, repeated_id};
use crate::scan::domain::suggestions::{
    Evidence, has_embedded_browser, is_ignored, looks_like_save,
};

/// Um candidato: (nome sugerido, pasta).
pub struct Candidate {
    pub name: String,
    pub dir: PathBuf,
}

/// Pastas com cara de save nos lugares típicos.
pub fn candidates(disk: &dyn Disk, ctx: &PathContext, confirmed: &[String]) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut push = |dir: PathBuf, evidence: Evidence| {
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !is_ignored(&name)
            && disk.any_file(&dir, 4, &|file| {
                looks_like_save(file.strip_prefix(&dir).unwrap_or(file), evidence)
            })
        {
            out.push(Candidate { name, dir });
        }
    };
    for d in disk.sub_dirs(&ctx.documents.join("My Games")) {
        push(d, Evidence::Any);
    }
    for d in disk.sub_dirs(&ctx.home.join("Saved Games")) {
        push(d, Evidence::Any);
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
            push(d, Evidence::Any);
        }
    }
    for d in disk.sub_dirs(&ctx.app_data) {
        let name = d
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let id = game_id(&name);
        let is_confirmed = confirmed.contains(&id) || confirmed.contains(&repeated_id(&id, &name));
        let evidence = if !is_confirmed && has_embedded_browser(&disk.sub_dirs(&d)) {
            Evidence::Strong
        } else {
            Evidence::Name
        };
        push(d, evidence);
    }
    out
}
