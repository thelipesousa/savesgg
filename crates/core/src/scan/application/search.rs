//! Cruza o manifesto, as lojas, os emuladores, os jogos manuais e as sugestões.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::ports::{Disk, Found};
use super::suggest::candidates;
use crate::paths::{GameVars, PathContext, expand, norm};
use crate::scan::domain::emulators::EMULATORS;
use crate::scan::domain::game::{
    DetectedGame, ScanOptions, ScanResult, Source, dedupe_ids, game_id,
};
use crate::scan::domain::installed::{InstalledGame, InstalledIndex};
use crate::scan::domain::manifest::{CloudFlags, Manifest, Store};

/// Uma pasta inteira como save.
fn folder(disk: &dyn Disk, dir: &Path) -> Found {
    Found {
        files: disk.files_under(dir),
        roots: BTreeSet::from([dir.to_path_buf()]),
    }
}

fn build_game(
    disk: &dyn Disk,
    id: String,
    name: String,
    store: Store,
    source: Source,
    cloud: CloudFlags,
    found: Found,
) -> Option<DetectedGame> {
    if found.files.is_empty() {
        return None;
    }
    let (total_bytes, last_modified) = disk.size_and_newest(&found.files);
    Some(DetectedGame {
        id,
        name,
        store,
        save_roots: found.roots.into_iter().collect(),
        files: found.files.into_iter().collect(),
        total_bytes,
        cloud,
        source,
        exe_hint: None,
        base: None,
        root: None,
        store_game_id: None,
        patterns: Vec::new(),
        steam_app_id: None,
        last_modified,
    })
}

/// Refaz a lista de arquivos de um jogo a partir dos padrões que o acharam
/// (saves criados ou apagados depois da varredura). Sem padrões, devolve igual.
pub fn refresh(disk: &mut dyn Disk, g: &DetectedGame) -> DetectedGame {
    if g.patterns.is_empty() {
        return g.clone();
    }
    let mut found = Found::default();
    for p in &g.patterns {
        disk.collect(p, &mut found);
    }
    let mut n = g.clone();
    (n.total_bytes, n.last_modified) = disk.size_and_newest(&found.files);
    n.files = found.files.into_iter().collect();
    if !found.roots.is_empty() {
        n.save_roots = found.roots.into_iter().collect();
    }
    n
}

pub fn search(
    disk: &mut dyn Disk,
    ctx: &PathContext,
    manifest: &Manifest,
    installed: &[InstalledGame],
    opts: &ScanOptions,
    limit: u64,
) -> ScanResult {
    let mut games: Vec<DetectedGame> = Vec::new();
    let index = InstalledIndex::new(installed);
    let mut matched_installed: BTreeSet<PathBuf> = BTreeSet::new();

    // 1. Manifesto. `<storeUserId>` desconhecido vira `*`, como no Ludusavi.
    for (name, entry) in &manifest.games {
        let inst = index.find(name, entry);
        let store = inst.map(|i| i.store);
        let mut c = ctx.clone();
        c.store_user_id = Some("*".into());
        let vars = GameVars {
            base: inst.map(|i| i.install_dir.clone()),
            root: inst.and_then(|i| i.store_root.clone()),
            game: Some(name.clone()),
            store_game_id: inst.and_then(|i| i.store_game_id.clone()),
        };
        let mut found = Found::default();
        let mut pats = Vec::new();
        for pattern in entry.save_paths_for(store) {
            if let Some(p) = expand(pattern, &c, &vars) {
                disk.collect(&p, &mut found);
                pats.push(p);
            }
        }
        if let Some(mut g) = build_game(
            disk,
            game_id(name),
            name.clone(),
            store.unwrap_or(Store::NoStore),
            Source::Manifest,
            entry.cloud,
            found,
        ) {
            g.patterns = pats;
            g.steam_app_id = entry.steam_id.or_else(|| {
                inst.filter(|i| i.store == Store::Steam)
                    .and_then(|i| i.store_game_id.as_deref()?.parse().ok())
            });
            if let Some(i) = inst {
                matched_installed.insert(i.install_dir.clone());
                g.base = Some(i.install_dir.clone());
                g.root = i.store_root.clone();
                g.store_game_id = i.store_game_id.clone();
            }
            games.push(g);
        }
    }

    // 2. Pacotes Xbox sem entrada no manifesto: backup bruto da pasta wgs.
    for i in installed.iter().filter(|i| i.store == Store::Xbox) {
        if matched_installed.contains(&i.install_dir) {
            continue;
        }
        let found = folder(disk, &i.install_dir);
        let cloud = CloudFlags::default();
        if let Some(g) = build_game(
            disk,
            game_id(&i.name),
            i.name.clone(),
            Store::Xbox,
            Source::Heuristic,
            cloud,
            found,
        ) {
            let mut g = g;
            g.patterns = vec![norm(&i.install_dir)];
            games.push(g);
        }
    }

    // 3. Emuladores (instalados no perfil ou portáteis em `extra_roots`).
    for emu in EMULATORS {
        let mut found = Found::default();
        let mut pats = Vec::new();
        let bases: Vec<&PathBuf> = opts
            .extra_roots
            .iter()
            .filter(|r| emu.exes.iter().any(|x| disk.is_file(&r.join(x))))
            .collect();
        for pattern in emu.patterns {
            if pattern.contains("<base>") {
                for base in &bases {
                    let vars = GameVars {
                        base: Some((*base).clone()),
                        ..Default::default()
                    };
                    if let Some(p) = expand(pattern, ctx, &vars) {
                        disk.collect(&p, &mut found);
                        pats.push(p);
                    }
                }
            } else if let Some(p) = expand(pattern, ctx, &GameVars::default()) {
                disk.collect(&p, &mut found);
                pats.push(p);
            }
        }
        if let Some(mut g) = build_game(
            disk,
            emu.id.to_string(),
            emu.name.to_string(),
            Store::Emulator,
            Source::Emulator,
            CloudFlags::default(),
            found,
        ) {
            g.exe_hint = bases.first().map(|b| b.join(emu.exes[0]));
            g.patterns = pats;
            games.push(g);
        }
    }

    // 4. Jogos adicionados à mão.
    for m in &opts.manual {
        let found = folder(disk, &m.save_dir);
        if let Some(mut g) = build_game(
            disk,
            game_id(&m.name),
            m.name.clone(),
            Store::NoStore,
            Source::Manual,
            CloudFlags::default(),
            found,
        ) {
            g.exe_hint = m.exe.clone();
            g.patterns = vec![norm(&m.save_dir)];
            games.push(g);
        }
    }

    // 5. Heurística: pastas com cara de save que nada acima cobriu.
    let covered: Vec<String> = games
        .iter()
        .flat_map(|g| g.save_roots.iter().map(|r| norm(r).to_lowercase()))
        .collect();
    for cand in candidates(disk, ctx, &opts.confirmed) {
        let d = norm(&cand.dir).to_lowercase();
        let overlaps = covered
            .iter()
            .any(|r| r == &d || r.starts_with(&format!("{d}/")) || d.starts_with(&format!("{r}/")));
        if overlaps {
            continue;
        }
        let found = folder(disk, &cand.dir);
        if let Some(g) = build_game(
            disk,
            game_id(&cand.name),
            cand.name,
            Store::NoStore,
            Source::Heuristic,
            CloudFlags::default(),
            found,
        ) {
            let mut g = g;
            g.patterns = vec![norm(&cand.dir)];
            games.push(g);
        }
    }

    dedupe_ids(&mut games);
    games.sort_by_key(|g| g.name.to_lowercase());
    let (games, over_limit) = games.into_iter().partition(|g| g.total_bytes <= limit);
    ScanResult { games, over_limit }
}
