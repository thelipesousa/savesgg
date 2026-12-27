//! Comandos da tela "Converter save" (GTA 6). A lógica fica no crate `gta6-save`.
//!
//! A interface nunca manda caminhos: só o destino, os espaços e o id da conversão. Os
//! arquivos vêm dos seletores do Windows, abertos aqui.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{DateTime, Utc};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use gta6_save::application::convert::{Request, convert_for_victory, convert_into_folder};
use gta6_save::application::export_ps5::{ExportRow, build, compare, read_pc};
use gta6_save::application::inspect::{SaveView, find_saves, views};
use gta6_save::application::ports::{
    Container, KeyStore, ProcessProbe, RawFile, Record, SafetyStore, SaveSource, SlotStore, Target,
};
use gta6_save::application::undo::{self, UndoPreview};
use gta6_save::domain::SaveError;
use gta6_save::infrastructure::folder::{FolderStore, resolve};
use gta6_save::infrastructure::key_file::read_key_file;
use gta6_save::infrastructure::ps5_out::write_packages;
use gta6_save::infrastructure::safety::DiskSafety;
use gta6_save::infrastructure::source::FileSource;
use gta6_save::infrastructure::store::{ChosenFolders, FileKeyStore};
use gta6_save::infrastructure::zip_out::write_zip;

use crate::commands::blocking;
use crate::commands::destinations::process_names;

type Res<T> = Result<T, String>;

/// O zip ou a pasta que o usuário escolheu, já lido.
struct Source {
    name: String,
    files: Vec<RawFile>,
}

pub struct Gta6State {
    /// Pasta do conversor nos dados do SavesGG.
    dir: PathBuf,
    source: Mutex<Option<Arc<Source>>>,
    /// Uma conversão, desfazer ou troca de chaves por vez.
    busy: Arc<Mutex<()>>,
}

impl Gta6State {
    pub fn new(dir: PathBuf) -> Self {
        Gta6State {
            dir,
            source: Mutex::new(None),
            busy: Arc::default(),
        }
    }

    fn files(&self) -> Files {
        Files(self.dir.clone())
    }

    fn source(&self) -> Option<Arc<Source>> {
        lock(&self.source).clone()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Onde cada coisa do conversor fica gravada.
#[derive(Clone)]
struct Files(PathBuf);

impl Files {
    fn keys(&self) -> FileKeyStore {
        FileKeyStore::new(self.0.join("keys.json"))
    }
    fn safety(&self) -> DiskSafety {
        DiskSafety::new(self.0.join("backups"))
    }
    fn chosen(&self) -> PathBuf {
        self.0.join("folders.json")
    }

    /// A pasta escolhida pelo usuário ou, sem ela, a padrão do programa.
    fn folder(&self, target: Target) -> Option<PathBuf> {
        let chosen = ChosenFolders::load(&self.chosen());
        // Pasta escolhida que sumiu (HD desligado) não vira a padrão: seria outra instalação.
        if let Some(picked) = chosen.get(target) {
            return resolve(picked);
        }
        let default = match target {
            Target::Vodka => dirs::data_dir()?.join("app.skuza.vodka").join("data"),
            Target::Victory => dirs::data_local_dir()?.join("victory").join("data"),
        };
        resolve(&default)
    }
}

struct SystemProbe;

impl ProcessProbe for SystemProbe {
    fn running(&self, exes: &[&str]) -> Option<String> {
        let names = process_names();
        // Sem a lista não dá para saber: melhor parar do que gravar com o jogo aberto.
        if names.is_empty() {
            return Some("?".into());
        }
        names
            .into_iter()
            .find(|n| exes.iter().any(|e| n.eq_ignore_ascii_case(e)))
    }
}

#[derive(Serialize)]
pub struct TargetView {
    target: Target,
    folder: Option<String>,
}

#[derive(Serialize)]
pub struct ConversionView {
    id: String,
    created_at: DateTime<Utc>,
    target: Target,
    slots: Vec<String>,
}

#[derive(Serialize)]
pub struct StatusView {
    keys_ready: bool,
    targets: Vec<TargetView>,
    conversions: Vec<ConversionView>,
}

#[derive(Serialize)]
pub struct InspectionView {
    source_name: String,
    saves: Vec<SaveView>,
    notes: Vec<String>,
}

#[derive(Serialize)]
pub struct ResultView {
    converted: Vec<String>,
    zip_name: Option<String>,
}

fn message(e: SaveError) -> String {
    // Só o tipo do erro vai para o log: nunca o conteúdo do save nem as chaves.
    log::warn!("conversor do GTA 6: {e}");
    e.to_string()
}

fn target_view(files: &Files, target: Target) -> TargetView {
    TargetView {
        target,
        // Mostra a pasta `data`, que a pessoa reconhece, e não o caminho interno inteiro.
        folder: files
            .folder(target)
            .and_then(|p| Some(p.ancestors().nth(4)?.to_string_lossy().into())),
    }
}

fn conversion_view(r: Record) -> ConversionView {
    ConversionView {
        id: r.id,
        created_at: r.created_at,
        target: r.target,
        slots: r.slots.into_iter().map(|s| s.name).collect(),
    }
}

fn inspect(files: &Files, source: &Source, target: Target) -> Result<InspectionView, SaveError> {
    let found = find_saves(&source.files, files.keys().load().as_ref())?;
    let existing: Vec<String> = match files.folder(target) {
        Some(root) => FolderStore::new(root)
            .containers()?
            .into_iter()
            .map(|c| c.name)
            .collect(),
        None => Vec::new(),
    };
    Ok(InspectionView {
        source_name: source.name.clone(),
        saves: views(&found, &existing),
        notes: found.notes,
    })
}

#[tauri::command]
pub async fn gta6_status(state: State<'_, Gta6State>) -> Res<StatusView> {
    let files = state.files();
    blocking(move || {
        Ok(StatusView {
            keys_ready: files.keys().load().is_some(),
            targets: [Target::Vodka, Target::Victory]
                .map(|t| target_view(&files, t))
                .into(),
            conversions: files
                .safety()
                .records()
                .into_iter()
                .filter(|r| !r.undone)
                .map(conversion_view)
                .collect(),
        })
    })
    .await
}

#[tauri::command]
pub async fn gta6_pick_source(
    app: AppHandle,
    state: State<'_, Gta6State>,
    target: Target,
    folder: bool,
) -> Res<Option<InspectionView>> {
    let dialog = app.dialog().file();
    let picked = if folder {
        dialog.blocking_pick_folder()
    } else {
        dialog.add_filter("Zip", &["zip"]).blocking_pick_file()
    };
    let Some(path) = picked else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|_| "caminho inválido")?;
    let files = state.files();
    let (source, view) = blocking(move || {
        let source = Source {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            files: FileSource::default().read(&path).map_err(message)?,
        };
        let view = inspect(&files, &source, target).map_err(message)?;
        Ok((source, view))
    })
    .await?;
    // Só troca a origem se ela serviu: a tela continua mostrando a anterior.
    *lock(&state.source) = Some(Arc::new(source));
    Ok(Some(view))
}

#[tauri::command]
pub async fn gta6_inspect(
    state: State<'_, Gta6State>,
    target: Target,
) -> Res<Option<InspectionView>> {
    let Some(source) = state.source() else {
        return Ok(None);
    };
    let files = state.files();
    blocking(move || inspect(&files, &source, target).map(Some).map_err(message)).await
}

#[tauri::command]
pub async fn gta6_pick_keys(app: AppHandle, state: State<'_, Gta6State>) -> Res<bool> {
    let Some(path) = app
        .dialog()
        .file()
        .add_filter("gta6_save_tool.py", &["py"])
        .blocking_pick_file()
    else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|_| "caminho inválido")?;
    let (files, source, busy) = (state.files(), state.source(), state.busy.clone());
    blocking(move || {
        let _one = lock(&busy);
        let keys = read_key_file(&path).map_err(message)?;
        // Com um save aberto, já dá para saber se as chaves servem.
        if let Some(s) = source {
            find_saves(&s.files, Some(&keys)).map_err(message)?;
        }
        files.keys().save(&keys).map_err(message)?;
        Ok(true)
    })
    .await
}

#[tauri::command]
pub async fn gta6_forget_keys(state: State<'_, Gta6State>) -> Res<()> {
    let (files, busy) = (state.files(), state.busy.clone());
    blocking(move || {
        let _one = lock(&busy);
        files.keys().clear().map_err(message)
    })
    .await
}

#[tauri::command]
pub async fn gta6_pick_target_folder(
    app: AppHandle,
    state: State<'_, Gta6State>,
    target: Target,
) -> Res<Option<TargetView>> {
    let Some(path) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|_| "pasta inválida")?;
    let (files, busy) = (state.files(), state.busy.clone());
    blocking(move || {
        let _one = lock(&busy);
        if resolve(&path).is_none() {
            return Err(message(SaveError::TargetNotFound));
        }
        let mut chosen = ChosenFolders::load(&files.chosen());
        chosen.set(target, path);
        chosen.save(&files.chosen()).map_err(message)?;
        Ok(Some(target_view(&files, target)))
    })
    .await
}

#[tauri::command]
pub async fn gta6_convert(
    app: AppHandle,
    state: State<'_, Gta6State>,
    target: Target,
    slots: Vec<String>,
) -> Res<Option<ResultView>> {
    let source = state
        .source()
        .ok_or_else(|| message(SaveError::NothingSelected))?;
    let zip = match target {
        Target::Vodka => None,
        Target::Victory => {
            let Some(p) = app
                .dialog()
                .file()
                .add_filter("Zip", &["zip"])
                .set_file_name("gta6-victory.zip")
                .blocking_save_file()
            else {
                return Ok(None);
            };
            Some(p.into_path().map_err(|_| "caminho inválido")?)
        }
    };
    let (files, busy) = (state.files(), state.busy.clone());
    blocking(move || {
        let _one = lock(&busy);
        convert(&files, &source, &slots, target, zip)
            .map(Some)
            .map_err(message)
    })
    .await
}

fn convert(
    files: &Files,
    source: &Source,
    slots: &[String],
    target: Target,
    zip: Option<PathBuf>,
) -> Result<ResultView, SaveError> {
    let keys = files.keys().load().ok_or(SaveError::MissingKeys)?;
    let found = find_saves(&source.files, Some(&keys))?;
    let req = Request {
        found: &found,
        slots,
        keys: &keys,
        now: Utc::now(),
    };
    let safety = files.safety();
    let folder = files.folder(target);
    let converted = match zip {
        None => {
            let root = folder.ok_or(SaveError::TargetNotFound)?;
            let store = FolderStore::new(root.clone());
            convert_into_folder(&req, &root, &store, &safety, &SystemProbe)?
        }
        Some(ref path) => {
            let store = folder.map(|root| (root.clone(), FolderStore::new(root)));
            let victory = store
                .as_ref()
                .map(|(root, s)| (root.as_path(), s as &dyn SlotStore));
            convert_for_victory(&req, victory, &safety, &SystemProbe, &|f| {
                write_zip(path, f)
            })?
        }
    };
    log::info!(
        "conversor do GTA 6: {} save(s) para {}",
        converted.len(),
        target.label()
    );
    Ok(ResultView {
        converted,
        zip_name: zip.and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned())),
    })
}

#[derive(Serialize)]
pub struct ExportView {
    folder: String,
    files: Vec<String>,
}

/// Os saves do PC, com o programa fechado.
fn pc_containers(files: &Files, target: Target) -> Result<Vec<Container>, SaveError> {
    let root = files.folder(target).ok_or(SaveError::TargetNotFound)?;
    read_pc(target, &FolderStore::new(root), &SystemProbe)
}

#[tauri::command]
pub async fn gta6_export_preview(
    state: State<'_, Gta6State>,
    target: Target,
) -> Res<Vec<ExportRow>> {
    let source = state.source().ok_or_else(|| message(SaveError::NoSaves))?;
    let files = state.files();
    blocking(move || {
        let run = || {
            let keys = files.keys().load().ok_or(SaveError::MissingKeys)?;
            let template = find_saves(&source.files, Some(&keys))?;
            Ok(compare(&pc_containers(&files, target)?, &template, &keys))
        };
        run().map_err(message)
    })
    .await
}

#[tauri::command]
pub async fn gta6_export(
    app: AppHandle,
    state: State<'_, Gta6State>,
    target: Target,
    slots: Vec<String>,
    allow_older: bool,
) -> Res<Option<ExportView>> {
    let source = state.source().ok_or_else(|| message(SaveError::NoSaves))?;
    let Some(parent) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let parent = parent.into_path().map_err(|_| "pasta inválida")?;
    let (files, busy) = (state.files(), state.busy.clone());
    blocking(move || {
        let _one = lock(&busy);
        let run = || {
            let keys = files.keys().load().ok_or(SaveError::MissingKeys)?;
            let pc = pc_containers(&files, target)?;
            write_packages(
                &parent,
                &build(&pc, &source.files, &slots, allow_older, &keys)?,
            )
        };
        let done = run().map_err(message)?;
        log::info!(
            "conversor do GTA 6: {} save(s) para o PS5",
            done.files.len()
        );
        Ok(Some(ExportView {
            folder: done.folder.to_string_lossy().into(),
            files: done.files,
        }))
    })
    .await
}

#[tauri::command]
pub async fn gta6_undo_preview(state: State<'_, Gta6State>, id: String) -> Res<UndoPreview> {
    let files = state.files();
    blocking(move || {
        let record = undo::find_record(&files.safety(), &id).map_err(message)?;
        let store = FolderStore::new(record.folder.clone());
        undo::preview(&record, &store, &files.safety()).map_err(message)
    })
    .await
}

#[tauri::command]
pub async fn gta6_undo(state: State<'_, Gta6State>, id: String) -> Res<()> {
    let (files, busy) = (state.files(), state.busy.clone());
    blocking(move || {
        let _one = lock(&busy);
        let safety = files.safety();
        let record = undo::find_record(&safety, &id).map_err(message)?;
        let store = FolderStore::new(record.folder.clone());
        undo::undo(record, &store, &safety, &SystemProbe).map_err(message)
    })
    .await
}
