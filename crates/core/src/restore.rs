//! Restauração: devolve cada save ao lugar certo, no PC atual.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::CoreError;
use crate::backup::SnapshotMeta;
use crate::backup::{
    BackupOutcome, LibraryIndex, SnapshotRef, backup_game, latest_restorable, load_meta,
    set_pinned, set_safety, snapshot_paths,
};
use crate::paths::expand;
pub use crate::paths::{GameVars, PathContext};
use crate::scan::{DetectedGame, Source};
use crate::stores::InstalledGame;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestoreItem {
    pub zip_path: String,
    pub template: String,
    /// `None` = não deu para resolver neste PC (o usuário escolhe a pasta).
    pub target: Option<PathBuf>,
    pub exists: bool,
    pub existing_modified: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestorePlan {
    pub game_id: String,
    pub game_name: String,
    pub stem: String,
    pub items: Vec<RestoreItem>,
    pub unresolved: usize,
    pub conflicts: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RestoreReport {
    pub restored: usize,
    pub safety_snapshot: Option<SnapshotRef>,
}

fn unsafe_path(s: &str) -> CoreError {
    CoreError::UnsafePath(s.to_string())
}

/// Caminho dentro do zip: relativo, sem `..`, sem unidade.
fn check_zip_path(p: &str) -> Result<(), CoreError> {
    let bad = p.is_empty()
        || p.starts_with('/')
        || p.starts_with('\\')
        || p.contains(':')
        || p.split(['/', '\\']).any(|seg| seg == "..");
    if bad { Err(unsafe_path(p)) } else { Ok(()) }
}

/// Template sem `..` (não pode escapar da pasta do marcador).
fn check_template(t: &str) -> Result<(), CoreError> {
    if t.split(['/', '\\']).any(|seg| seg == "..") {
        Err(unsafe_path(t))
    } else {
        Ok(())
    }
}

/// A unidade do caminho existe neste PC?
fn drive_exists(p: &Path) -> bool {
    let s = p.to_string_lossy().replace('\\', "/");
    match s.split_once('/') {
        Some((drive, _)) if !drive.is_empty() => Path::new(&format!("{drive}/")).exists(),
        _ => false,
    }
}

fn modified(p: &Path) -> Option<DateTime<Utc>> {
    p.metadata()
        .ok()?
        .modified()
        .ok()
        .map(DateTime::<Utc>::from)
}

/// `<base>`/`<root>` do jogo no PC atual: o mesmo jogo (loja + ID) instalado aqui.
/// Sem correspondência, os arquivos de `<base>`/`<root>` ficam como não resolvidos.
pub fn vars_for(meta: &SnapshotMeta, installed: &[InstalledGame]) -> GameVars {
    let Some(id) = meta.store_game_id.as_deref() else {
        return GameVars::default();
    };
    installed
        .iter()
        .find(|i| i.store == meta.store && i.store_game_id.as_deref() == Some(id))
        .map(|i| GameVars {
            base: Some(i.install_dir.clone()),
            root: i.store_root.clone(),
            game: Some(i.name.clone()),
            store_game_id: Some(id.to_string()),
        })
        .unwrap_or_default()
}

/// Monta o plano: para onde vai cada arquivo e o que já existe lá.
pub fn plan_restore(
    dest_root: &Path,
    game_id: &str,
    stem: &str,
    ctx: &PathContext,
    vars: &GameVars,
) -> Result<RestorePlan, CoreError> {
    let meta = load_meta(dest_root, game_id, stem)?;
    let mut c = ctx.clone();
    if c.store_user_id.is_none() {
        c.store_user_id = meta.store_user_id.clone();
    }
    let mut items = Vec::new();
    for f in &meta.files {
        check_zip_path(&f.zip_path)?;
        check_template(&f.template)?;
        let target = expand(&f.template, &c, vars)
            .filter(|s| !s.contains(['*', '?']))
            .map(PathBuf::from)
            .filter(|p| drive_exists(p))
            // Caminho absoluto (fora das pastas conhecidas): só vale se a pasta já existe
            // aqui; senão é uma pasta fantasma que o jogo não lê, e o usuário escolhe.
            .filter(|p| f.template.starts_with('<') || p.parent().is_some_and(Path::is_dir));
        let exists = target.as_deref().is_some_and(Path::is_file);
        items.push(RestoreItem {
            zip_path: f.zip_path.clone(),
            template: f.template.clone(),
            existing_modified: if exists {
                target.as_deref().and_then(modified)
            } else {
                None
            },
            exists,
            target,
        });
    }
    Ok(RestorePlan {
        game_id: game_id.to_string(),
        game_name: meta.game_name,
        stem: stem.to_string(),
        unresolved: items.iter().filter(|i| i.target.is_none()).count(),
        conflicts: items.iter().filter(|i| i.exists).count(),
        items,
    })
}

/// Valida as pastas escolhidas pelo usuário para itens sem destino (zip_path → pasta) e
/// devolve zip_path → arquivo final. Recusa pasta relativa/inexistente e dois arquivos
/// indo para o mesmo lugar; ignora override de item que já tem destino.
pub fn resolve_overrides(
    plan: &RestorePlan,
    folders: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, PathBuf>, CoreError> {
    let mut out = BTreeMap::new();
    for item in plan.items.iter().filter(|i| i.target.is_none()) {
        let Some(folder) = folders.get(&item.zip_path) else {
            continue;
        };
        let dir = PathBuf::from(folder);
        if !dir.is_absolute() || !dir.is_dir() {
            return Err(unsafe_path(folder));
        }
        let name = Path::new(&item.zip_path)
            .file_name()
            .ok_or_else(|| unsafe_path(&item.zip_path))?;
        out.insert(item.zip_path.clone(), dir.join(name));
    }
    let mut all_targets: Vec<String> = plan
        .items
        .iter()
        .filter_map(|i| i.target.as_ref())
        .chain(out.values())
        .map(|p| crate::paths::norm(p).to_lowercase())
        .collect();
    let n = all_targets.len();
    all_targets.sort();
    all_targets.dedup();
    if all_targets.len() != n {
        return Err(CoreError::Format(
            "dois arquivos iriam para o mesmo lugar; escolha pastas diferentes".into(),
        ));
    }
    Ok(out)
}

/// Executa o plano. `overrides` (zip_path → arquivo final) resolve itens sem destino.
/// Antes de sobrescrever, guarda os saves atuais como uma versão fixada.
pub fn apply_restore(
    plan: &RestorePlan,
    dest_root: &Path,
    ctx: &PathContext,
    overrides: &BTreeMap<String, PathBuf>,
    now: DateTime<Utc>,
) -> Result<RestoreReport, CoreError> {
    let meta = load_meta(dest_root, &plan.game_id, &plan.stem)?;
    let (zip_file, _) = snapshot_paths(dest_root, &plan.game_id, &plan.stem);
    let mut zip = zip::ZipArchive::new(fs::File::open(&zip_file)?)
        .map_err(|e| CoreError::Format(e.to_string()))?;

    // 1. Lê e confere tudo antes de escrever qualquer coisa.
    let mut writes: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    for item in &plan.items {
        check_zip_path(&item.zip_path)?;
        let Some(target) = overrides.get(&item.zip_path).or(item.target.as_ref()) else {
            continue;
        };
        let expected = meta
            .files
            .iter()
            .find(|f| f.zip_path == item.zip_path)
            .ok_or_else(|| unsafe_path(&item.zip_path))?;
        let mut entry = zip
            .by_name(&item.zip_path)
            .map_err(|e| CoreError::Format(e.to_string()))?;
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        if blake3::hash(&bytes).to_hex().as_str() != expected.blake3 {
            return Err(CoreError::Format(format!(
                "conteúdo de {} não confere com o backup",
                item.zip_path
            )));
        }
        writes.push((target.clone(), bytes));
    }

    // 2. Todo destino existente precisa aceitar escrita (jogo aberto costuma deixar
    //    ler mas não escrever): melhor falhar antes do que restaurar pela metade.
    for (target, _) in &writes {
        if target.is_file()
            && let Err(e) = fs::OpenOptions::new().write(true).open(target)
        {
            return Err(if matches!(e.raw_os_error(), Some(32) | Some(33)) {
                CoreError::FileLocked(target.clone())
            } else {
                e.into()
            });
        }
    }

    // 3. Backup de segurança do que vai ser sobrescrito.
    let existing: Vec<PathBuf> = writes
        .iter()
        .map(|(t, _)| t.clone())
        .filter(|t| t.is_file())
        .collect();
    let mut safety_snapshot = None;
    if !existing.is_empty() {
        let game = DetectedGame {
            id: plan.game_id.clone(),
            name: meta.game_name.clone(),
            store: meta.store,
            save_roots: existing
                .iter()
                .filter_map(|p| p.parent().map(Path::to_path_buf))
                .collect(),
            total_bytes: 0,
            files: existing,
            cloud: Default::default(),
            source: Source::Manifesto,
            exe_hint: None,
            base: None,
            root: None,
            store_game_id: None,
            patterns: Vec::new(),
            steam_app_id: None,
            last_modified: None,
        };
        // `SemMudanca`: o que está no PC já é igual à versão mais recente guardada, então
        // não há o que proteger e nenhuma versão normal é marcada como de segurança.
        if let BackupOutcome::Created(r) = backup_game(&game, ctx, dest_root, usize::MAX, now)? {
            set_pinned(dest_root, &plan.game_id, &r.stem, true)?;
            set_safety(dest_root, &plan.game_id, &r.stem)?;
            safety_snapshot = Some(SnapshotRef {
                pinned: true,
                safety: true,
                ..r
            });
        }
    }

    // 4. Escreve. Se algo falhar no meio, diz qual versão guarda o estado anterior.
    for (i, (target, bytes)) in writes.iter().enumerate() {
        let r = target
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .map_err(CoreError::from)
            .and_then(|_| crate::backup_write_atomic(target, bytes));
        if let Err(e) = r {
            if i == 0 {
                return Err(e);
            }
            let seg = safety_snapshot
                .as_ref()
                .map_or("nenhuma".to_string(), |s| s.stem.clone());
            return Err(CoreError::Format(format!(
                "restauração parcial ({i} de {} arquivos); a versão de segurança é {seg}: {e}",
                writes.len()
            )));
        }
    }
    Ok(RestoreReport {
        restored: writes.len(),
        safety_snapshot,
    })
}

/// Resultado da restauração de um jogo dentro de um lote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum BatchResult {
    /// `safety`: versão criada com o que estava no PC antes (se havia algo).
    #[serde(rename = "restaurado")]
    Restored {
        #[serde(rename = "arquivos")]
        files: usize,
        #[serde(rename = "seguranca")]
        safety: Option<String>,
    },
    /// Algum arquivo não tem destino neste PC; o usuário escolhe a pasta pelo fluxo de um jogo.
    #[serde(rename = "precisa_de_pasta")]
    NeedsFolder {
        #[serde(rename = "faltando")]
        missing: usize,
    },
    #[serde(rename = "erro")]
    Error {
        #[serde(rename = "mensagem")]
        message: String,
    },
}

/// Restaura a versão mais recente (que não seja de segurança) de um jogo, só se todos os
/// arquivos tiverem destino resolvido. Erros viram `Erro`, para o lote seguir.
pub fn restore_latest(
    dest_root: &Path,
    game_id: &str,
    ctx: &PathContext,
    installed: &[InstalledGame],
    now: DateTime<Utc>,
) -> BatchResult {
    let error = |e: CoreError| BatchResult::Error {
        message: e.to_string(),
    };
    let idx = match LibraryIndex::load(dest_root) {
        Ok(i) => i,
        Err(e) => return error(e),
    };
    let Some(refs) = idx.games.get(game_id).filter(|v| !v.is_empty()) else {
        return BatchResult::Error {
            message: "jogo não encontrado neste backup".into(),
        };
    };
    let Some(r) = latest_restorable(refs) else {
        return BatchResult::Error {
            message: "só há versões de segurança deste jogo".into(),
        };
    };
    let meta = match load_meta(dest_root, game_id, &r.stem) {
        Ok(m) => m,
        Err(e) => return error(e),
    };
    let plan = match plan_restore(
        dest_root,
        game_id,
        &r.stem,
        ctx,
        &vars_for(&meta, installed),
    ) {
        Ok(p) => p,
        Err(e) => return error(e),
    };
    if plan.unresolved > 0 {
        return BatchResult::NeedsFolder {
            missing: plan.unresolved,
        };
    }
    match apply_restore(&plan, dest_root, ctx, &BTreeMap::new(), now) {
        Ok(rep) => BatchResult::Restored {
            files: rep.restored,
            safety: rep.safety_snapshot.map(|s| s.stem),
        },
        Err(e) => error(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{BackupOutcome, LibraryIndex, backup_game, load_meta, snapshot_paths};
    use crate::manifest::{CloudFlags, Store};
    use crate::scan::{DetectedGame, Source};
    use chrono::{Duration, TimeZone, Utc};
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};

    fn ctx(root: &Path, user: &str, sid: &str) -> PathContext {
        let home = root.join("Users").join(user);
        PathContext {
            app_data: home.join("AppData/Roaming"),
            local_app_data: home.join("AppData/Local"),
            local_app_data_low: home.join("AppData/LocalLow"),
            documents: home.join("Documents"),
            public: root.join("Users/Public"),
            program_data: root.join("ProgramData"),
            os_user_name: user.into(),
            store_user_id: Some(sid.into()),
            home,
        }
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 10, 0, 0).unwrap()
    }

    /// Faz um backup do "Elden Ring" no PC da Ana e devolve (tempdir, destino, stem).
    fn ana_backup() -> (tempfile::TempDir, PathBuf, String) {
        let t = tempfile::tempdir().unwrap();
        let a = ctx(t.path(), "Ana", "111");
        let save = a.app_data.join("EldenRing/111");
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("ER0000.sl2"), b"progresso da ana").unwrap();
        let dest = t.path().join("Pendrive");
        fs::create_dir_all(&dest).unwrap();
        let game = DetectedGame {
            id: "elden-ring".into(),
            name: "Elden Ring".into(),
            store: Store::Steam,
            save_roots: vec![save.clone()],
            files: vec![save.join("ER0000.sl2")],
            total_bytes: 16,
            cloud: CloudFlags::default(),
            source: Source::Manifesto,
            exe_hint: None,
            base: None,
            root: None,
            store_game_id: None,
            patterns: Vec::new(),
            steam_app_id: None,
            last_modified: None,
        };
        let BackupOutcome::Created(r) = backup_game(&game, &a, &dest, 10, now()).unwrap() else {
            panic!()
        };
        (t, dest, r.stem)
    }

    /// Faz outra versão do save da Ana com `content`, `hours` depois de `now()`.
    fn another_ana_version(root: &Path, dest: &Path, content: &[u8], hours: i64) -> String {
        let a = ctx(root, "Ana", "111");
        let save = a.app_data.join("EldenRing/111");
        fs::write(save.join("ER0000.sl2"), content).unwrap();
        let game = DetectedGame {
            id: "elden-ring".into(),
            name: "Elden Ring".into(),
            store: Store::Steam,
            save_roots: vec![save.clone()],
            files: vec![save.join("ER0000.sl2")],
            total_bytes: content.len() as u64,
            cloud: CloudFlags::default(),
            source: Source::Manifesto,
            exe_hint: None,
            base: None,
            root: None,
            store_game_id: None,
            patterns: Vec::new(),
            steam_app_id: None,
            last_modified: None,
        };
        match backup_game(&game, &a, dest, 10, now() + Duration::hours(hours)).unwrap() {
            BackupOutcome::Created(r) => r.stem,
            BackupOutcome::Unchanged => panic!("sem mudança"),
        }
    }

    #[test]
    fn batch_restores_the_latest() {
        let (t, dest, _) = ana_backup();
        another_ana_version(t.path(), &dest, b"chefe final", 1);
        let b = ctx(t.path(), "Bruno", "222");
        let r = restore_latest(&dest, "elden-ring", &b, &[], now() + Duration::hours(2));
        assert_eq!(
            r,
            BatchResult::Restored {
                files: 1,
                safety: None
            }
        );
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        assert_eq!(fs::read(target).unwrap(), b"chefe final");
    }

    #[test]
    fn batch_skips_safety_versions() {
        let (t, dest, _) = ana_backup();
        let newer = another_ana_version(t.path(), &dest, b"estado antigo do pc", 1);
        set_safety(&dest, "elden-ring", &newer).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        restore_latest(&dest, "elden-ring", &b, &[], now() + Duration::hours(2));
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        assert_eq!(fs::read(target).unwrap(), b"progresso da ana");
    }

    #[test]
    fn batch_with_only_safety_versions_is_an_error() {
        let (t, dest, stem) = ana_backup();
        set_safety(&dest, "elden-ring", &stem).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        match restore_latest(&dest, "elden-ring", &b, &[], now()) {
            BatchResult::Error { message } => {
                assert!(message.contains("só há versões de segurança"), "{message}")
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn batch_asks_for_a_folder_when_unresolved() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].template = "Q:/Jogos/Elden/ER0000.sl2".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        assert_eq!(
            restore_latest(&dest, "elden-ring", &b, &[], now()),
            BatchResult::NeedsFolder { missing: 1 }
        );
    }

    #[cfg(windows)]
    #[test]
    fn batch_locked_file_is_an_error() {
        use std::os::windows::fs::OpenOptionsExt;
        let (t, dest, _) = ana_backup();
        let b = ctx(t.path(), "Bruno", "222");
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"progresso do bruno").unwrap();
        let _game = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&target)
            .unwrap();
        assert!(matches!(
            restore_latest(&dest, "elden-ring", &b, &[], now() + Duration::hours(1)),
            BatchResult::Error { .. }
        ));
    }

    #[test]
    fn restoring_on_the_same_pc_keeps_normal_versions() {
        // O save do PC já é igual ao backup (ex.: a Steam Cloud devolveu antes).
        let (t, dest, stem) = ana_backup();
        let a = ctx(t.path(), "Ana", "111");
        let r = restore_latest(&dest, "elden-ring", &a, &[], now() + Duration::hours(1));
        assert_eq!(
            r,
            BatchResult::Restored {
                files: 1,
                safety: None
            }
        );
        let idx = LibraryIndex::load(&dest).unwrap();
        assert!(idx.games["elden-ring"].iter().all(|r| !r.safety));
        // De novo: continua restaurando a mesma versão (não vira "só há versões de segurança").
        let r2 = restore_latest(&dest, "elden-ring", &a, &[], now() + Duration::hours(2));
        assert!(matches!(r2, BatchResult::Restored { .. }), "{r2:?}");
        assert_eq!(
            latest_restorable(&LibraryIndex::load(&dest).unwrap().games["elden-ring"])
                .unwrap()
                .stem,
            stem
        );
    }

    #[test]
    fn batch_missing_game_is_an_error() {
        let (t, dest, _) = ana_backup();
        let b = ctx(t.path(), "Bruno", "222");
        assert!(matches!(
            restore_latest(&dest, "nao-existe", &b, &[], now()),
            BatchResult::Error { .. }
        ));
    }

    #[test]
    fn restores_on_a_new_pc() {
        let (t, dest, stem) = ana_backup();
        let b = ctx(t.path(), "Bruno", "222");
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert_eq!(plan.unresolved, 0);
        assert_eq!(plan.conflicts, 0);
        let rep = apply_restore(&plan, &dest, &b, &BTreeMap::new(), now()).unwrap();
        assert_eq!(rep.restored, 1);
        assert!(rep.safety_snapshot.is_none());
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        assert_eq!(fs::read(target).unwrap(), b"progresso da ana");
    }

    #[test]
    fn absolute_path_on_missing_drive_is_unresolved() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].template = "Q:/Jogos/Elden/ER0000.sl2".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert_eq!(plan.unresolved, 1);
        assert!(plan.items[0].target.is_none());
    }

    #[test]
    fn absolute_path_without_parent_is_unresolved() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        let phantom = t
            .path()
            .join("SteamLibrary/steamapps/common/Jogo/ER0000.sl2");
        meta.files[0].template = phantom.to_string_lossy().replace('\\', "/");
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert_eq!(
            plan.unresolved, 1,
            "pasta do jogo não existe neste PC: precisa perguntar"
        );
    }

    #[test]
    fn base_resolves_only_when_installed() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].template = "<base>/Saves/ER0000.sl2".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let without = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert_eq!(without.unresolved, 1);
        let base = t.path().join("Jogos/Elden");
        let vars = GameVars {
            base: Some(base.clone()),
            ..Default::default()
        };
        let with = plan_restore(&dest, "elden-ring", &stem, &b, &vars).unwrap();
        assert_eq!(with.unresolved, 0);
        assert_eq!(
            with.items[0].target.as_deref(),
            Some(base.join("Saves/ER0000.sl2").as_path())
        );
    }

    #[test]
    fn vars_come_from_the_game_installed_here() {
        use crate::stores::InstalledGame;
        let (_t, dest, stem) = ana_backup();
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.store_game_id = Some("1245620".into());
        let inst = vec![
            InstalledGame {
                name: "Outro".into(),
                store: Store::Steam,
                install_dir: PathBuf::from("E:/Outro"),
                store_game_id: Some("999".into()),
                store_user_id: None,
                store_root: None,
            },
            InstalledGame {
                name: "ELDEN RING".into(),
                store: Store::Steam,
                install_dir: PathBuf::from("E:/Steam/steamapps/common/ELDEN RING"),
                store_game_id: Some("1245620".into()),
                store_user_id: None,
                store_root: Some(PathBuf::from("C:/Steam")),
            },
        ];
        let v = vars_for(&meta, &inst);
        assert_eq!(
            v.base,
            Some(PathBuf::from("E:/Steam/steamapps/common/ELDEN RING"))
        );
        assert_eq!(v.root, Some(PathBuf::from("C:/Steam")));
        meta.store_game_id = None;
        assert_eq!(vars_for(&meta, &inst), GameVars::default());
    }

    fn plan_with_two_unresolved(t: &Path) -> RestorePlan {
        let item = |zip: &str| RestoreItem {
            zip_path: zip.into(),
            template: format!("Q:/{zip}"),
            target: None,
            exists: false,
            existing_modified: None,
        };
        let mut ok = item("pronto/c.sav");
        ok.target = Some(t.join("ja/c.sav"));
        RestorePlan {
            game_id: "x".into(),
            game_name: "X".into(),
            stem: "s".into(),
            items: vec![item("slot1/save.dat"), item("slot2/save.dat"), ok],
            unresolved: 2,
            conflicts: 0,
        }
    }

    #[test]
    fn overrides_check_folder_and_duplicates() {
        let t = tempfile::tempdir().unwrap();
        let plan = plan_with_two_unresolved(t.path());
        let folder = t.path().to_string_lossy().into_owned();
        // mesma pasta para os dois save.dat → iriam para o mesmo arquivo
        let dup = BTreeMap::from([
            ("slot1/save.dat".to_string(), folder.clone()),
            ("slot2/save.dat".to_string(), folder.clone()),
        ]);
        assert!(resolve_overrides(&plan, &dup).is_err());
        // pasta relativa ou vazia
        let rel = BTreeMap::from([("slot1/save.dat".to_string(), String::new())]);
        assert!(resolve_overrides(&plan, &rel).is_err());
        // item que já tem destino não aceita override
        let resolved = BTreeMap::from([("pronto/c.sav".to_string(), folder.clone())]);
        assert!(resolve_overrides(&plan, &resolved).unwrap().is_empty());
        // válido
        let one = BTreeMap::from([("slot1/save.dat".to_string(), folder.clone())]);
        let r = resolve_overrides(&plan, &one).unwrap();
        assert_eq!(r["slot1/save.dat"], t.path().join("save.dat"));
    }

    #[test]
    fn override_resolves_the_item() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].template = "Q:/Jogos/Elden/ER0000.sl2".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        let chosen = t.path().join("Escolhida/ER0000.sl2");
        let ov = BTreeMap::from([(plan.items[0].zip_path.clone(), chosen.clone())]);
        let rep = apply_restore(&plan, &dest, &b, &ov, now()).unwrap();
        assert_eq!(rep.restored, 1);
        assert_eq!(fs::read(chosen).unwrap(), b"progresso da ana");
    }

    #[test]
    fn conflict_creates_a_pinned_backup() {
        let (t, dest, stem) = ana_backup();
        let b = ctx(t.path(), "Bruno", "222");
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"progresso do bruno").unwrap();
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert_eq!(plan.conflicts, 1);
        assert!(plan.items[0].existing_modified.is_some());
        let rep = apply_restore(
            &plan,
            &dest,
            &b,
            &BTreeMap::new(),
            now() + Duration::hours(1),
        )
        .unwrap();
        let safety = rep.safety_snapshot.expect("backup de segurança");
        let idx = LibraryIndex::load(&dest).unwrap();
        let r = idx.games["elden-ring"]
            .iter()
            .find(|r| r.stem == safety.stem)
            .unwrap();
        assert!(r.pinned);
        assert!(r.safety, "marcada como versão de segurança");
        assert!(safety.safety);
        assert_eq!(fs::read(&target).unwrap(), b"progresso da ana");
        let meta = load_meta(&dest, "elden-ring", &safety.stem).unwrap();
        assert_eq!(meta.files.len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn file_in_use_restores_nothing() {
        use std::os::windows::fs::OpenOptionsExt;
        let (t, dest, stem) = ana_backup();
        let b = ctx(t.path(), "Bruno", "222");
        let target = b.app_data.join("EldenRing/222/ER0000.sl2");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"progresso do bruno").unwrap();
        // O jogo aberto deixa ler, mas não escrever (FILE_SHARE_READ = 1).
        let _game = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&target)
            .unwrap();
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        let err = apply_restore(&plan, &dest, &b, &BTreeMap::new(), now()).unwrap_err();
        assert!(matches!(err, CoreError::FileLocked(_)), "{err:?}");
        drop(_game);
        assert_eq!(fs::read(&target).unwrap(), b"progresso do bruno");
        let idx = LibraryIndex::load(&dest).unwrap();
        assert_eq!(
            idx.games["elden-ring"].len(),
            1,
            "não deve criar versão de segurança à toa"
        );
    }

    #[test]
    fn zip_slip_is_rejected() {
        let (t, dest, stem) = ana_backup();
        let (zip_path, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut zw = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
        zw.start_file("../../evil.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        zw.write_all(b"mal").unwrap();
        zw.finish().unwrap();
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].zip_path = "../../evil.txt".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let err = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap_err();
        assert!(matches!(err, CoreError::UnsafePath(_)), "{err:?}");
        assert!(!t.path().join("evil.txt").exists());
    }

    #[test]
    fn template_with_dot_dot_is_rejected() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].template = "<winAppData>/../../../Windows/x.dll".into();
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let err = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap_err();
        assert!(matches!(err, CoreError::UnsafePath(_)), "{err:?}");
    }

    #[test]
    fn tampered_content_is_an_error() {
        let (t, dest, stem) = ana_backup();
        let (_, json) = snapshot_paths(&dest, "elden-ring", &stem);
        let mut meta = load_meta(&dest, "elden-ring", &stem).unwrap();
        meta.files[0].blake3 = "0".repeat(64);
        fs::write(&json, serde_json::to_vec(&meta).unwrap()).unwrap();
        let b = ctx(t.path(), "Bruno", "222");
        let plan = plan_restore(&dest, "elden-ring", &stem, &b, &GameVars::default()).unwrap();
        assert!(apply_restore(&plan, &dest, &b, &BTreeMap::new(), now()).is_err());
        assert!(!b.app_data.join("EldenRing/222/ER0000.sl2").exists());
    }
}
