//! Provedor Google Drive (API v3, escopo `drive.file`).
//!
//! A raiz é a pasta "SavesGG Backups" na raiz do Drive. O app só enxerga o que ele
//! criou, por isso resolve cada pasta pelo nome e guarda os ids em `ids.json` (caminho
//! → id). Um id que sumiu (404) limpa o cache e a pasta é procurada de novo.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Deserialize;

use super::http::{AccessToken, Http, Request, Response, encode};
use crate::cloud::{CloudError, CloudStorage, RemoteItem};

pub const API: &str = "https://www.googleapis.com/drive/v3/files";
pub const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
pub const ROOT_FOLDER: &str = "SavesGG Backups";
const FOLDER_TYPE: &str = "application/vnd.google-apps.folder";
/// Até aqui vai num envio só; acima, upload "resumable" em pedaços.
const SIMPLE_LIMIT: usize = 5 * 1024 * 1024;
/// Pedaço do upload "resumable" (múltiplo de 256 KiB, como a API exige). Cada pedaço
/// tem o próprio prazo, então um zip grande em internet lenta termina de subir.
pub const CHUNK: usize = 8 * 1024 * 1024;
/// Marca interna de "não achou" (404), para refazer com o cache limpo.
const NOT_FOUND: &str = "HTTP 404";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileList {
    #[serde(default)]
    files: Vec<DriveFile>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveFile {
    id: String,
    name: String,
    mime_type: Option<String>,
    size: Option<String>,
}

#[derive(Deserialize)]
struct CreatedFile {
    id: String,
}

/// Escapa um valor para ir entre aspas simples na `q` da API.
pub fn escape_query(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

pub struct GoogleDrive<H: Http, T: AccessToken> {
    http: H,
    token: T,
    ids_file: PathBuf,
    ids: Mutex<BTreeMap<String, String>>,
    /// A pasta raiz do cache já foi conferida nesta instância (uma vez por passada).
    root_checked: Mutex<bool>,
}

impl<H: Http, T: AccessToken> GoogleDrive<H, T> {
    /// `ids_file`: o `ids.json` dentro da pasta de preparação da conta.
    pub fn new(http: H, token: T, ids_file: PathBuf) -> Self {
        let ids = std::fs::read_to_string(&ids_file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        GoogleDrive {
            http,
            token,
            ids_file,
            ids: Mutex::new(ids),
            root_checked: Mutex::new(false),
        }
    }

    fn save_ids(&self, ids: &BTreeMap<String, String>) {
        if let Ok(json) = serde_json::to_string(ids) {
            if let Some(d) = self.ids_file.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = crate::backup_write_atomic(&self.ids_file, json.as_bytes());
        }
    }

    fn clear_ids(&self) {
        let mut ids = self.ids.lock().unwrap_or_else(|e| e.into_inner());
        ids.clear();
        self.save_ids(&ids);
    }

    /// Faz a requisição com o token; num 401 renova e tenta de novo uma vez.
    fn call(&self, p: Request) -> Result<Response, CloudError> {
        let with_token = |t: String| {
            let mut q = p.clone();
            q.headers
                .push(("Authorization".into(), format!("Bearer {t}")));
            q
        };
        let r = self.http.send(with_token(self.token.current()?))?;
        if r.status != 401 {
            return Ok(r);
        }
        let r = self.http.send(with_token(self.token.refresh()?))?;
        if r.status == 401 {
            return Err(CloudError::Login);
        }
        Ok(r)
    }

    fn check(r: Response) -> Result<Response, CloudError> {
        match r.status {
            s if (200..300).contains(&s) => Ok(r),
            404 => Err(CloudError::Server(NOT_FOUND.into())),
            // A pessoa desmarcou a permissão do Drive no login: só entrando de novo.
            403 if {
                let body = String::from_utf8_lossy(&r.body);
                body.contains("insufficientPermissions")
                    || body.contains("ACCESS_TOKEN_SCOPE_INSUFFICIENT")
            } =>
            {
                Err(CloudError::Login)
            }
            s => Err(CloudError::Server(format!("HTTP {s}"))),
        }
    }

    fn json<D: for<'a> Deserialize<'a>>(r: &Response) -> Result<D, CloudError> {
        serde_json::from_slice(&r.body)
            .map_err(|e| CloudError::Server(format!("resposta inesperada do Drive: {e}")))
    }

    /// Lista os itens que casam com `q` (todas as páginas).
    fn query(&self, q: &str) -> Result<Vec<DriveFile>, CloudError> {
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut url = format!(
                "{API}?q={}&fields={}&pageSize=1000&spaces=drive",
                encode(q),
                encode("nextPageToken,files(id,name,mimeType,size)")
            );
            if let Some(p) = &page {
                url.push_str(&format!("&pageToken={}", encode(p)));
            }
            let r = Self::check(self.call(Request::new("GET", url))?)?;
            let list: FileList = Self::json(&r)?;
            out.extend(list.files);
            match list.next_page_token {
                Some(p) => page = Some(p),
                None => return Ok(out),
            }
        }
    }

    fn create_folder(&self, name: &str, parent: &str) -> Result<String, CloudError> {
        let meta =
            serde_json::json!({ "name": name, "mimeType": FOLDER_TYPE, "parents": [parent] });
        let r = Self::check(
            self.call(
                Request::new("POST", format!("{API}?fields=id"))
                    .header("Content-Type", "application/json; charset=UTF-8")
                    .body(meta.to_string().into_bytes()),
            )?,
        )?;
        Ok(Self::json::<CreatedFile>(&r)?.id)
    }

    /// Id da pasta `path` (relativo à raiz do app). Com `create`, cria o que faltar;
    /// sem, devolve `None` se alguma parte não existir.
    fn folder_id(&self, path: &str, create: bool) -> Result<Option<String>, CloudError> {
        let mut key = String::new();
        let mut parent = "root".to_string();
        let segments =
            std::iter::once(ROOT_FOLDER).chain(path.split('/').filter(|s| !s.is_empty()));
        for (i, seg) in segments.enumerate() {
            let k = if i == 0 {
                "/".to_string()
            } else {
                if !key.is_empty() {
                    key.push('/');
                }
                key.push_str(seg);
                key.clone()
            };
            if i == 0 {
                self.check_root()?;
            }
            let cache = self
                .ids
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&k)
                .cloned();
            let id = match cache {
                Some(id) => id,
                None => {
                    let q = format!(
                        "name='{}' and '{}' in parents and mimeType='{FOLDER_TYPE}' and trashed=false",
                        escape_query(seg),
                        escape_query(&parent)
                    );
                    let found = self.query(&q)?.into_iter().next().map(|a| a.id);
                    let id = match found {
                        Some(id) => id,
                        None if create => self.create_folder(seg, &parent)?,
                        None => return Ok(None),
                    };
                    let mut ids = self.ids.lock().unwrap_or_else(|e| e.into_inner());
                    ids.insert(k, id.clone());
                    self.save_ids(&ids);
                    id
                }
            };
            parent = id;
        }
        Ok(Some(parent))
    }

    /// Uma vez por instância: se a pasta raiz guardada no cache foi para a lixeira ou
    /// sumiu, esquece o cache (senão os backups iriam para a lixeira e se perderiam).
    fn check_root(&self) -> Result<(), CloudError> {
        let mut checked = self.root_checked.lock().unwrap_or_else(|e| e.into_inner());
        if *checked {
            return Ok(());
        }
        let root = self
            .ids
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get("/")
            .cloned();
        if let Some(id) = root {
            #[derive(Deserialize)]
            struct TrashState {
                #[serde(default)]
                trashed: bool,
            }
            let r = self.call(Request::new("GET", format!("{API}/{id}?fields=trashed")))?;
            let lost = match r.status {
                404 => true,
                s if (200..300).contains(&s) => Self::json::<TrashState>(&r)?.trashed,
                _ => Self::check(r).map(|_| false)?,
            };
            if lost {
                self.clear_ids();
            }
        }
        *checked = true;
        Ok(())
    }

    fn file_id(&self, folder: &str, name: &str) -> Result<Option<String>, CloudError> {
        let q = format!(
            "name='{}' and '{}' in parents and trashed=false",
            escape_query(name),
            escape_query(folder)
        );
        Ok(self
            .query(&q)?
            .into_iter()
            .find(|a| a.mime_type.as_deref() != Some(FOLDER_TYPE))
            .map(|a| a.id))
    }

    /// Roda a operação; se um id do cache sumiu (404), limpa o cache e tenta de novo.
    fn with_cache<R>(&self, op: impl Fn() -> Result<R, CloudError>) -> Result<R, CloudError> {
        match op() {
            Err(CloudError::Server(m)) if m == NOT_FOUND => {
                self.clear_ids();
                op()
            }
            r => r,
        }
    }
}

impl<H: Http, T: AccessToken> GoogleDrive<H, T> {
    /// Manda o arquivo na sessão "resumable", um pedaço por vez (308 = continue).
    fn upload_in_chunks(
        &self,
        session: &str,
        source: &Path,
        size: usize,
    ) -> Result<(), CloudError> {
        use std::io::Read;
        let mut f = std::fs::File::open(source).map_err(|e| CloudError::Local(e.to_string()))?;
        let mut start = 0usize;
        loop {
            let n = CHUNK.min(size - start);
            let mut buf = vec![0u8; n];
            f.read_exact(&mut buf)
                .map_err(|e| CloudError::Local(e.to_string()))?;
            let r = self.call(
                Request::new("PUT", session)
                    .header(
                        "Content-Range",
                        format!("bytes {start}-{}/{size}", start + n - 1),
                    )
                    .body(buf),
            )?;
            start += n;
            if r.status == 308 && start < size {
                continue;
            }
            Self::check(r)?;
            if start < size {
                return Err(CloudError::Server(
                    "o Drive encerrou o envio antes do fim".into(),
                ));
            }
            return Ok(());
        }
    }
}

fn split_path(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

impl<H: Http, T: AccessToken> CloudStorage for GoogleDrive<H, T> {
    fn list(&self, folder: &str) -> Result<Vec<RemoteItem>, CloudError> {
        self.with_cache(|| {
            let Some(id) = self.folder_id(folder, false)? else {
                return Ok(Vec::new());
            };
            let q = format!("'{}' in parents and trashed=false", escape_query(&id));
            Ok(self
                .query(&q)?
                .into_iter()
                .map(|a| RemoteItem {
                    is_folder: a.mime_type.as_deref() == Some(FOLDER_TYPE),
                    size: a.size.and_then(|s| s.parse().ok()).unwrap_or(0),
                    name: a.name,
                })
                .collect())
        })
    }

    fn upload(&self, path: &str, source: &Path) -> Result<(), CloudError> {
        let size = std::fs::metadata(source)
            .map_err(|e| CloudError::Local(e.to_string()))?
            .len() as usize;
        let (dir, name) = split_path(path);
        self.with_cache(|| {
            let parent = self
                .folder_id(dir, true)?
                .ok_or_else(|| CloudError::Server("pasta não criada".into()))?;
            let existing = self.file_id(&parent, name)?;
            if size <= SIMPLE_LIMIT {
                let data = std::fs::read(source).map_err(|e| CloudError::Local(e.to_string()))?;
                let request = match &existing {
                    Some(id) => Request::new("PATCH", format!("{UPLOAD}/{id}?uploadType=media"))
                        .header("Content-Type", "application/octet-stream")
                        .body(data),
                    None => {
                        let meta = serde_json::json!({ "name": name, "parents": [parent] });
                        let boundary = "savesgg_fronteira_7f3a";
                        let mut body = format!(
                            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n"
                        )
                        .into_bytes();
                        body.extend_from_slice(&data);
                        body.extend_from_slice(format!("\r\n--{boundary}--").as_bytes());
                        Request::new("POST", format!("{UPLOAD}?uploadType=multipart&fields=id"))
                            .header(
                                "Content-Type",
                                format!("multipart/related; boundary={boundary}"),
                            )
                            .body(body)
                    }
                };
                Self::check(self.call(request)?)?;
                return Ok(());
            }
            // Arquivo grande: abre uma sessão "resumable" e manda o conteúdo nela.
            let start = match &existing {
                Some(id) => Request::new("PATCH", format!("{UPLOAD}/{id}?uploadType=resumable")),
                None => Request::new("POST", format!("{UPLOAD}?uploadType=resumable"))
                    .body(serde_json::json!({ "name": name, "parents": [parent] }).to_string().into_bytes()),
            }
            .header("Content-Type", "application/json; charset=UTF-8")
            .header("X-Upload-Content-Length", size.to_string());
            let r = Self::check(self.call(start)?)?;
            let session = r
                .header("Location")
                .ok_or_else(|| CloudError::Server("o Drive não abriu a sessão de envio".into()))?
                .to_string();
            self.upload_in_chunks(&session, source, size)
        })
    }

    fn download(&self, path: &str, dest: &Path) -> Result<(), CloudError> {
        let (dir, name) = split_path(path);
        let r = self.with_cache(|| {
            let parent = self
                .folder_id(dir, false)?
                .ok_or_else(|| CloudError::Server(format!("não existe na nuvem: {path}")))?;
            let id = self
                .file_id(&parent, name)?
                .ok_or_else(|| CloudError::Server(format!("não existe na nuvem: {path}")))?;
            Self::check(self.call(Request::new("GET", format!("{API}/{id}?alt=media")))?)
        })?;
        std::fs::write(dest, &r.body).map_err(|e| CloudError::Local(e.to_string()))
    }

    fn delete(&self, path: &str) -> Result<(), CloudError> {
        let (dir, name) = split_path(path);
        let Some(parent) = self.folder_id(dir, false)? else {
            return Ok(());
        };
        let Some(id) = self.file_id(&parent, name)? else {
            return Ok(());
        };
        let r = self.call(Request::new("DELETE", format!("{API}/{id}")))?;
        if r.ok() || r.status == 404 {
            Ok(())
        } else {
            Err(CloudError::Server(format!("HTTP {}", r.status)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::infrastructure::http::{Request, Response};
    use std::collections::VecDeque;
    use std::sync::Mutex;

    #[derive(Default)]
    struct RecordedHttp {
        responses: Mutex<VecDeque<Response>>,
        requests: Mutex<Vec<Request>>,
    }

    impl RecordedHttp {
        fn with(responses: Vec<(u16, &str)>) -> Self {
            let h = RecordedHttp::default();
            for (s, c) in responses {
                h.respond(s, c, vec![]);
            }
            h
        }
        fn respond(&self, status: u16, body: &str, headers: Vec<(&str, &str)>) {
            self.responses.lock().unwrap().push_back(Response {
                status,
                headers: headers
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                body: body.as_bytes().to_vec(),
            });
        }
        fn requests(&self) -> Vec<Request> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Http for &RecordedHttp {
        fn send(&self, p: Request) -> Result<Response, CloudError> {
            self.requests.lock().unwrap().push(p);
            self.responses
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| CloudError::Network("sem resposta gravada".into()))
        }
    }

    #[derive(Default)]
    struct FakeToken {
        refreshed: Mutex<bool>,
    }
    impl AccessToken for &FakeToken {
        fn current(&self) -> Result<String, CloudError> {
            Ok(if *self.refreshed.lock().unwrap() {
                "t2"
            } else {
                "t1"
            }
            .into())
        }
        fn refresh(&self) -> Result<String, CloudError> {
            *self.refreshed.lock().unwrap() = true;
            Ok("t2".into())
        }
    }

    fn file(dir: &std::path::Path, name: &str, size: usize) -> std::path::PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, vec![7u8; size]).unwrap();
        p
    }

    fn is_create_folder(p: &Request) -> bool {
        p.method == "POST"
            && p.url.starts_with(API)
            && String::from_utf8_lossy(&p.body).contains("application/vnd.google-apps.folder")
    }

    const EMPTY: &str = r#"{"files":[]}"#;

    #[test]
    fn creates_missing_folders_and_keeps_ids() {
        let t = tempfile::tempdir().unwrap();
        let ids = t.path().join("ids.json");
        let a = file(t.path(), "a.json", 10);
        let http = RecordedHttp::with(vec![
            (200, EMPTY),           // procura "SavesGG Backups"
            (200, r#"{"id":"r"}"#), // cria
            (200, EMPTY),           // procura "SavesGG"
            (200, r#"{"id":"s"}"#),
            (200, EMPTY), // procura "jogo"
            (200, r#"{"id":"j"}"#),
            (200, EMPTY),           // a.json já existe?
            (200, r#"{"id":"f"}"#), // envio multipart
        ]);
        let tok = FakeToken::default();
        let g = GoogleDrive::new(&http, &tok, ids.clone());
        g.upload("SavesGG/jogo/a.json", &a).unwrap();
        let p = http.requests();
        assert_eq!(p.iter().filter(|x| is_create_folder(x)).count(), 3);
        let up = p.last().unwrap();
        assert!(up.url.contains("uploadType=multipart"), "{}", up.url);
        assert!(String::from_utf8_lossy(&up.body).contains(r#""parents":["j"]"#));
        assert!(
            up.headers
                .iter()
                .any(|(k, v)| k == "Authorization" && v == "Bearer t1")
        );

        // Outra instância usa o cache gravado: nada de listar ou criar pastas.
        let http2 = RecordedHttp::with(vec![
            (200, r#"{"trashed":false}"#),
            (200, EMPTY),
            (200, r#"{"id":"g"}"#),
        ]);
        let g2 = GoogleDrive::new(&http2, &tok, ids);
        g2.upload("SavesGG/jogo/b.json", &a).unwrap();
        assert_eq!(http2.requests().len(), 3, "só confere a raiz");
    }

    #[test]
    fn existing_file_is_patched() {
        let t = tempfile::tempdir().unwrap();
        let ids = t.path().join("ids.json");
        std::fs::write(&ids, r#"{"/":"r","SavesGG":"s","SavesGG/jogo":"j"}"#).unwrap();
        let a = file(t.path(), "a.json", 10);
        let http = RecordedHttp::with(vec![
            (200, r#"{"trashed":false}"#),
            (
                200,
                r#"{"files":[{"id":"x","name":"a.json","mimeType":"application/json"}]}"#,
            ),
            (200, r#"{"id":"x"}"#),
        ]);
        let tok = FakeToken::default();
        GoogleDrive::new(&http, &tok, ids)
            .upload("SavesGG/jogo/a.json", &a)
            .unwrap();
        let up = &http.requests()[2];
        assert_eq!(up.method, "PATCH");
        assert!(up.url.starts_with(&format!("{UPLOAD}/x?")), "{}", up.url);
    }

    #[test]
    fn large_file_uses_resumable_upload() {
        let t = tempfile::tempdir().unwrap();
        let ids = t.path().join("ids.json");
        std::fs::write(&ids, r#"{"/":"r","SavesGG":"s","SavesGG/jogo":"j"}"#).unwrap();
        let a = file(t.path(), "a.zip", 6 * 1024 * 1024);
        let http = RecordedHttp::default();
        http.respond(200, r#"{"trashed":false}"#, vec![]);
        http.respond(200, EMPTY, vec![]);
        http.respond(
            200,
            "",
            vec![("Location", "https://upload.exemplo/sessao1")],
        );
        http.respond(200, r#"{"id":"z"}"#, vec![]);
        let tok = FakeToken::default();
        GoogleDrive::new(&http, &tok, ids)
            .upload("SavesGG/jogo/a.zip", &a)
            .unwrap();
        let p = http.requests();
        assert!(p[2].url.contains("uploadType=resumable"));
        assert_eq!(p[3].method, "PUT");
        assert_eq!(p[3].url, "https://upload.exemplo/sessao1");
        assert_eq!(p[3].body.len(), 6 * 1024 * 1024);
    }

    #[test]
    fn large_file_goes_in_chunks() {
        let t = tempfile::tempdir().unwrap();
        let ids = t.path().join("ids.json");
        std::fs::write(&ids, r#"{"/":"r","SavesGG":"s","SavesGG/jogo":"j"}"#).unwrap();
        let size = 2 * CHUNK + 1000;
        let a = file(t.path(), "a.zip", size);
        let http = RecordedHttp::default();
        http.respond(200, r#"{"trashed":false}"#, vec![]); // raiz conferida
        http.respond(200, EMPTY, vec![]);
        http.respond(200, "", vec![("Location", "https://upload.exemplo/s")]);
        http.respond(308, "", vec![]);
        http.respond(308, "", vec![]);
        http.respond(200, r#"{"id":"z"}"#, vec![]);
        let tok = FakeToken::default();
        GoogleDrive::new(&http, &tok, ids)
            .upload("SavesGG/jogo/a.zip", &a)
            .unwrap();
        let puts: Vec<Request> = http
            .requests()
            .into_iter()
            .filter(|p| p.method == "PUT")
            .collect();
        assert_eq!(puts.len(), 3);
        let range = |p: &Request| {
            p.headers
                .iter()
                .find(|(k, _)| k == "Content-Range")
                .map(|(_, v)| v.clone())
                .unwrap()
        };
        assert_eq!(range(&puts[0]), format!("bytes 0-{}/{size}", CHUNK - 1));
        assert_eq!(
            range(&puts[2]),
            format!("bytes {}-{}/{size}", 2 * CHUNK, size - 1)
        );
        assert_eq!(puts[2].body.len(), 1000);
    }

    #[test]
    fn trashed_root_clears_the_cache() {
        let t = tempfile::tempdir().unwrap();
        let ids = t.path().join("ids.json");
        std::fs::write(&ids, r#"{"/":"velha","SavesGG":"s-velha"}"#).unwrap();
        let http = RecordedHttp::with(vec![
            (200, r#"{"trashed":true}"#), // a raiz do cache está na lixeira
            (200, EMPTY),                 // procura "SavesGG Backups" fora da lixeira
        ]);
        let tok = FakeToken::default();
        let items = GoogleDrive::new(&http, &tok, ids.clone())
            .list("SavesGG")
            .unwrap();
        assert!(items.is_empty());
        let saved = std::fs::read_to_string(&ids).unwrap();
        assert!(!saved.contains("velha"), "{saved}");
        // num envio, a pasta é criada de novo (fora da lixeira)
        let a = file(t.path(), "a.json", 10);
        let http2 = RecordedHttp::with(vec![
            (200, EMPTY),
            (200, r#"{"id":"r2"}"#),
            (200, EMPTY),
            (200, r#"{"id":"s2"}"#),
            (200, EMPTY),
            (200, r#"{"id":"f"}"#),
        ]);
        GoogleDrive::new(&http2, &tok, ids.clone())
            .upload("SavesGG/a.json", &a)
            .unwrap();
        assert!(
            std::fs::read_to_string(&ids)
                .unwrap()
                .contains(r#""/":"r2""#)
        );
    }

    #[test]
    fn missing_drive_permission_asks_for_login() {
        let t = tempfile::tempdir().unwrap();
        let ids = t.path().join("ids.json");
        std::fs::write(&ids, r#"{"/":"r","SavesGG":"s"}"#).unwrap();
        let http = RecordedHttp::with(vec![
            (200, r#"{"trashed":false}"#),
            (
                403,
                r#"{"error":{"code":403,"errors":[{"reason":"insufficientPermissions"}]}}"#,
            ),
        ]);
        let tok = FakeToken::default();
        let r = GoogleDrive::new(&http, &tok, ids).list("SavesGG");
        assert!(matches!(r, Err(CloudError::Login)), "{r:?}");
    }

    #[test]
    fn missing_id_is_resolved_again() {
        let t = tempfile::tempdir().unwrap();
        let ids = t.path().join("ids.json");
        std::fs::write(&ids, r#"{"/":"velho","SavesGG":"velho2"}"#).unwrap();
        let http = RecordedHttp::with(vec![
            (404, r#"{"error":{"code":404}}"#), // listar com id velho
            (
                200,
                r#"{"files":[{"id":"r","name":"SavesGG Backups","mimeType":"application/vnd.google-apps.folder"}]}"#,
            ),
            (
                200,
                r#"{"files":[{"id":"s","name":"SavesGG","mimeType":"application/vnd.google-apps.folder"}]}"#,
            ),
            (
                200,
                r#"{"files":[{"id":"1","name":"hades","mimeType":"application/vnd.google-apps.folder"}]}"#,
            ),
        ]);
        let tok = FakeToken::default();
        let items = GoogleDrive::new(&http, &tok, ids.clone())
            .list("SavesGG")
            .unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].is_folder);
        assert!(
            std::fs::read_to_string(&ids)
                .unwrap()
                .contains(r#""SavesGG":"s""#)
        );
    }

    #[test]
    fn list_uses_folder_query_and_pages() {
        let t = tempfile::tempdir().unwrap();
        let ids = t.path().join("ids.json");
        std::fs::write(&ids, r#"{"/":"r","SavesGG":"s"}"#).unwrap();
        let http = RecordedHttp::with(vec![
            (200, r#"{"trashed":false}"#),
            (
                200,
                r#"{"files":[{"id":"1","name":"hades","mimeType":"application/vnd.google-apps.folder"}],"nextPageToken":"p2"}"#,
            ),
            (
                200,
                r#"{"files":[{"id":"2","name":"biblioteca.json","mimeType":"application/json","size":"10"}]}"#,
            ),
        ]);
        let tok = FakeToken::default();
        let items = GoogleDrive::new(&http, &tok, ids).list("SavesGG").unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].size, 10);
        let p = http.requests();
        assert!(p[1].url.contains(&encode("'s' in parents")), "{}", p[1].url);
        assert!(p[1].url.contains("trashed%3Dfalse"));
        assert!(p[2].url.contains("pageToken=p2"));
    }

    #[test]
    fn unauthorized_refreshes_the_token() {
        let t = tempfile::tempdir().unwrap();
        let ids = t.path().join("ids.json");
        std::fs::write(&ids, r#"{"/":"r","SavesGG":"s"}"#).unwrap();
        let http = RecordedHttp::with(vec![
            (401, "{}"),
            (200, r#"{"trashed":false}"#),
            (200, EMPTY),
        ]);
        let tok = FakeToken::default();
        GoogleDrive::new(&http, &tok, ids).list("SavesGG").unwrap();
        let p = http.requests();
        assert!(
            p[1].headers
                .iter()
                .any(|(k, v)| k == "Authorization" && v == "Bearer t2")
        );
    }

    #[test]
    fn unauthorized_twice_asks_for_login() {
        let t = tempfile::tempdir().unwrap();
        let ids = t.path().join("ids.json");
        std::fs::write(&ids, r#"{"/":"r","SavesGG":"s"}"#).unwrap();
        let http = RecordedHttp::with(vec![
            (200, r#"{"trashed":false}"#),
            (401, "{}"),
            (401, "{}"),
        ]);
        let tok = FakeToken::default();
        let r = GoogleDrive::new(&http, &tok, ids).list("SavesGG");
        assert!(matches!(r, Err(CloudError::Login)));
    }

    #[test]
    fn missing_folder_lists_empty() {
        let t = tempfile::tempdir().unwrap();
        let http = RecordedHttp::with(vec![(200, EMPTY)]);
        let tok = FakeToken::default();
        let g = GoogleDrive::new(&http, &tok, t.path().join("ids.json"));
        assert!(g.list("SavesGG").unwrap().is_empty());
        assert!(
            http.requests().iter().all(|p| p.method == "GET"),
            "não cria nada só para listar"
        );
    }

    #[test]
    fn quotes_in_names_are_escaped() {
        assert_eq!(escape_query("d'Arc"), r"d\'Arc");
    }
}
