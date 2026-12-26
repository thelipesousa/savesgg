//! Login OAuth 2.0 com PKCE no navegador do sistema (retorno em 127.0.0.1) e o
//! refresh token guardado no Gerenciador de Credenciais do Windows.
//!
//! Nenhum token vai para log, arquivo, interface ou mensagem de erro.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::Rng;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use savesgg_core::cloud::infrastructure::http::{AccessToken, Http, Request, UreqHttp, encode};
use savesgg_core::cloud::{CloudAccount, CloudError, CloudProvider};

const KEYRING_SERVICE: &str = "SavesGG";
const GOOGLE_AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_USERINFO: &str = "https://openidconnect.googleapis.com/v1/userinfo";
const GOOGLE_SCOPES: &str = "https://www.googleapis.com/auth/drive.file openid email";
/// Quanto tempo esperar a pessoa terminar o login no navegador.
pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Cadastro do app no provedor (os ids entram no build, fora do Git).
#[derive(Debug, Clone, Copy)]
pub struct OAuthClient {
    pub provider: CloudProvider,
    pub client_id: &'static str,
    /// O Google dá um "secret" para apps de desktop que ele mesmo diz não ser confidencial.
    pub client_secret: Option<&'static str>,
}

/// Cadastro do provedor neste build, ou `None` se os ids não vieram no build.
pub fn client(p: CloudProvider) -> Option<OAuthClient> {
    match p {
        CloudProvider::Gdrive => option_env!("SAVESGG_GOOGLE_CLIENT_ID")
            .filter(|s| !s.trim().is_empty())
            .map(|id| OAuthClient {
                provider: p,
                client_id: id,
                client_secret: option_env!("SAVESGG_GOOGLE_CLIENT_SECRET")
                    .filter(|s| !s.trim().is_empty()),
            }),
    }
}

/// `code_challenge` S256 de um verifier.
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// (verifier de 64 caracteres, challenge S256).
pub fn pkce() -> (String, String) {
    const CHARSET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut rng = rand::rng();
    let v: String = (0..64)
        .map(|_| CHARSET[rng.random_range(0..CHARSET.len())] as char)
        .collect();
    let c = challenge(&v);
    (v, c)
}

fn random_state() -> String {
    let mut b = [0u8; 32];
    rand::rng().fill(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}

fn redirect(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

pub fn authorization_url(c: &OAuthClient, port: u16, state: &str, challenge: &str) -> String {
    let (endpoint, scopes) = match c.provider {
        CloudProvider::Gdrive => (GOOGLE_AUTH, GOOGLE_SCOPES),
    };
    let pairs = [
        ("client_id", c.client_id.to_string()),
        ("redirect_uri", redirect(port)),
        ("response_type", "code".into()),
        ("scope", scopes.into()),
        ("code_challenge", challenge.into()),
        ("code_challenge_method", "S256".into()),
        ("state", state.into()),
        ("access_type", "offline".into()),
        ("prompt", "consent".into()),
    ];
    let q: Vec<String> = pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect();
    format!("{endpoint}?{}", q.join("&"))
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match u8::from_str_radix(&s[i + 1..i + 3], 16) {
                Ok(v) => {
                    out.push(v);
                    i += 2;
                }
                Err(_) => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn params(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (decode(k), decode(v)))
        .collect()
}

const OK_PAGE: &str = "<!doctype html><meta charset=utf-8><title>SavesGG</title>\
<body style=\"font-family:sans-serif;background:#0d1117;color:#f0f6fc;text-align:center;padding-top:15vh\">\
<h1>Pronto!</h1><p>Pode fechar esta aba e voltar ao SavesGG.</p></body>";
const ERROR_PAGE: &str = "<!doctype html><meta charset=utf-8><title>SavesGG</title>\
<body style=\"font-family:sans-serif;background:#0d1117;color:#f0f6fc;text-align:center;padding-top:15vh\">\
<h1>Não deu certo</h1><p>Volte ao SavesGG e tente entrar de novo.</p></body>";

fn respond(s: &mut TcpStream, status: &str, html: &str) {
    let _ = write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    let _ = s.flush();
}

/// Lê a linha da requisição (`GET /?... HTTP/1.1`) e devolve o que vem depois do `?`.
fn read_query(s: &mut TcpStream) -> Option<String> {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
        match s.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let target = text.lines().next()?.split_whitespace().nth(1)?.to_string();
    Some(
        target
            .split_once('?')
            .map(|(_, q)| q.to_string())
            .unwrap_or_default(),
    )
}

/// Ligada pelo botão Cancelar da tela: o login em andamento para de esperar.
pub static CANCEL_LOGIN: AtomicBool = AtomicBool::new(false);

/// Espera o navegador voltar para `127.0.0.1` com o código. Confere o `state`.
/// Para se `cancel` for ligada (a pessoa fechou o navegador e clicou em Cancelar).
pub fn wait_for_code(
    l: TcpListener,
    state: &str,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let deadline = Instant::now() + timeout;
    l.set_nonblocking(true)
        .map_err(|_| "não deu para esperar o login".to_string())?;
    while Instant::now() < deadline {
        if cancel.load(Ordering::SeqCst) {
            return Err("login cancelado".into());
        }
        match l.accept() {
            Ok((mut s, _)) => {
                let _ = s.set_nonblocking(false);
                let Some(q) = read_query(&mut s) else {
                    continue; // conexão vazia (pré-conexão do navegador)
                };
                let p = params(&q);
                let value = |k: &str| p.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
                if value("code").is_none() && value("error").is_none() {
                    respond(&mut s, "404 Not Found", ERROR_PAGE);
                    continue; // favicon e afins
                }
                if value("state").as_deref() != Some(state) {
                    respond(&mut s, "400 Bad Request", ERROR_PAGE);
                    return Err("resposta do login inválida; tente de novo".into());
                }
                if value("error").is_some() {
                    respond(&mut s, "200 OK", ERROR_PAGE);
                    return Err("o login foi cancelado".into());
                }
                respond(&mut s, "200 OK", OK_PAGE);
                return Ok(value("code").unwrap_or_default());
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return Err("não deu para esperar o login".into()),
        }
    }
    Err("o login foi cancelado ou demorou demais".into())
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    /// Permissões que a pessoa de fato liberou (o Google deixa desmarcar o Drive).
    scope: Option<String>,
    error: Option<String>,
}

/// A resposta do token libera o Drive? Sem o campo, segue (o envio avisa depois).
fn scope_has_drive(scope: Option<&str>) -> bool {
    scope.is_none_or(|s| {
        s.split_whitespace()
            .any(|e| e == "https://www.googleapis.com/auth/drive.file")
    })
}

fn form(pairs: &[(&str, &str)]) -> Vec<u8> {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect::<Vec<_>>()
        .join("&")
        .into_bytes()
}

fn request_token(http: &dyn Http, body: Vec<u8>) -> Result<TokenResponse, CloudError> {
    let r = http.send(
        Request::new("POST", GOOGLE_TOKEN)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body),
    )?;
    let t: TokenResponse = serde_json::from_slice(&r.body)
        .map_err(|_| CloudError::Server(format!("HTTP {}", r.status)))?;
    if t.error.as_deref() == Some("invalid_grant") {
        return Err(CloudError::Login);
    }
    if !(200..300).contains(&r.status) {
        return Err(CloudError::Server(format!("HTTP {}", r.status)));
    }
    Ok(t)
}

fn read_keyring(destination_id: &str) -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, destination_id)
        .ok()?
        .get_password()
        .ok()
}

fn write_keyring(destination_id: &str, refresh: &str) -> Result<(), String> {
    keyring::Entry::new(KEYRING_SERVICE, destination_id)
        .and_then(|e| e.set_password(refresh))
        .map_err(|_| "não deu para guardar o login no Gerenciador de Credenciais".to_string())
}

/// Apaga o login guardado de uma conta.
pub fn sign_out(destination_id: &str) {
    if let Ok(e) = keyring::Entry::new(KEYRING_SERVICE, destination_id) {
        let _ = e.delete_credential();
    }
}

/// Token de acesso de uma conta: renova pelo refresh token do Gerenciador de Credenciais.
pub struct KeyringToken {
    destination_id: String,
    client: OAuthClient,
    http: Box<dyn Http>,
    read: fn(&str) -> Option<String>,
    cache: Mutex<Option<(String, Instant)>>,
}

impl KeyringToken {
    pub fn new(destination_id: String, client: OAuthClient) -> Self {
        Self::with(
            destination_id,
            client,
            Box::new(UreqHttp::default()),
            read_keyring,
        )
    }

    pub fn with(
        destination_id: String,
        client: OAuthClient,
        http: Box<dyn Http>,
        read: fn(&str) -> Option<String>,
    ) -> Self {
        KeyringToken {
            destination_id,
            client,
            http,
            read,
            cache: Mutex::new(None),
        }
    }
}

impl AccessToken for KeyringToken {
    fn current(&self) -> Result<String, CloudError> {
        let cached = self.cache.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some((t, until)) = cached
            && Instant::now() < until
        {
            return Ok(t);
        }
        self.refresh()
    }

    fn refresh(&self) -> Result<String, CloudError> {
        let refresh = (self.read)(&self.destination_id).ok_or(CloudError::Login)?;
        let mut pairs = vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
            ("client_id", self.client.client_id),
        ];
        if let Some(s) = self.client.client_secret {
            pairs.push(("client_secret", s));
        }
        let t = request_token(self.http.as_ref(), form(&pairs))?;
        let access = t.access_token.ok_or(CloudError::Login)?;
        if let Some(new_token) = t.refresh_token.filter(|r| *r != refresh) {
            let _ = write_keyring(&self.destination_id, &new_token);
        }
        // Renova um minuto antes de vencer.
        let lifetime = Duration::from_secs(t.expires_in.unwrap_or(3600).saturating_sub(60));
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((access.clone(), Instant::now() + lifetime));
        Ok(access)
    }
}

#[derive(Deserialize)]
struct UserInfo {
    sub: String,
    email: Option<String>,
    name: Option<String>,
}

/// Abre a URL no navegador padrão do Windows.
pub fn open_browser(url: &str) {
    let _ = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
}

/// Login completo: abre o navegador, espera o código, troca por tokens, descobre a
/// conta e guarda o refresh token. Erros em texto curto, sem token.
pub fn sign_in(p: CloudProvider, open: impl Fn(&str)) -> Result<CloudAccount, String> {
    let c = client(p).ok_or("Login na nuvem indisponível nesta versão")?;
    let l = TcpListener::bind("127.0.0.1:0").map_err(|_| "não deu para iniciar o login")?;
    let port = l
        .local_addr()
        .map_err(|_| "não deu para iniciar o login")?
        .port();
    let (verifier, ch) = pkce();
    let state = random_state();
    CANCEL_LOGIN.store(false, Ordering::SeqCst);
    open(&authorization_url(&c, port, &state, &ch));
    let code = wait_for_code(l, &state, LOGIN_TIMEOUT, &CANCEL_LOGIN)?;

    let http = UreqHttp::default();
    let redir = redirect(port);
    let mut pairs = vec![
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", redir.as_str()),
        ("client_id", c.client_id),
        ("code_verifier", verifier.as_str()),
    ];
    if let Some(s) = c.client_secret {
        pairs.push(("client_secret", s));
    }
    let t = request_token(&http, form(&pairs)).map_err(|e| format!("o login falhou: {e}"))?;
    if !scope_has_drive(t.scope.as_deref()) {
        return Err("Marque a permissão do Google Drive na tela do Google e entre de novo".into());
    }
    let access = t
        .access_token
        .ok_or("o login falhou: sem token de acesso")?;
    let refresh = t
        .refresh_token
        .ok_or("o Google não liberou o acesso contínuo; tente entrar de novo")?;

    let r = http
        .send(
            Request::new("GET", GOOGLE_USERINFO)
                .header("Authorization", format!("Bearer {access}")),
        )
        .map_err(|e| format!("o login falhou: {e}"))?;
    let info: UserInfo =
        serde_json::from_slice(&r.body).map_err(|_| "o login falhou: conta não identificada")?;
    let account = CloudAccount {
        provider: p,
        id: info.sub,
        email: info.email.unwrap_or_default(),
        name: info.name.unwrap_or_default(),
    };
    write_keyring(&account.destination_id(), &refresh)?;
    log::info!("nuvem: conta conectada ({})", account.provider.name());
    Ok(account)
}

#[cfg(test)]
mod tests {
    use super::*;
    use savesgg_core::cloud::infrastructure::http::{Request, Response};
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::atomic::AtomicBool;

    fn test_client() -> OAuthClient {
        OAuthClient {
            provider: CloudProvider::Gdrive,
            client_id: "id-teste.apps.googleusercontent.com",
            client_secret: Some("segredo-teste"),
        }
    }

    #[test]
    fn pkce_challenge_matches_the_rfc() {
        // Exemplo da RFC 7636, apêndice B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let (v, c) = pkce();
        assert_eq!(v.len(), 64);
        assert_eq!(challenge(&v), c);
    }

    #[test]
    fn google_url_uses_loopback() {
        let u = authorization_url(&test_client(), 51234, "s1", "c1");
        assert!(u.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(u.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A51234"));
        assert!(u.contains("response_type=code"));
        assert!(u.contains("code_challenge=c1"));
        assert!(u.contains("code_challenge_method=S256"));
        assert!(u.contains("state=s1"));
        assert!(u.contains("access_type=offline"));
        assert!(u.contains("prompt=consent"));
        assert!(u.contains(&encode("https://www.googleapis.com/auth/drive.file")));
    }

    fn call_loopback(port: u16, path: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut r = String::new();
        let _ = s.read_to_string(&mut r);
        r
    }

    #[test]
    fn loopback_returns_the_code() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || call_loopback(port, "/?code=abc&state=s1&scope=x"));
        let r = wait_for_code(l, "s1", Duration::from_secs(5), &AtomicBool::new(false));
        assert_eq!(r, Ok("abc".to_string()));
        assert!(t.join().unwrap().contains("Pode fechar esta aba"));
    }

    #[test]
    fn loopback_rejects_wrong_state() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || call_loopback(port, "/?code=abc&state=outro"));
        assert!(wait_for_code(l, "s1", Duration::from_secs(5), &AtomicBool::new(false)).is_err());
        t.join().unwrap();
    }

    #[test]
    fn loopback_fails_when_denied() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || call_loopback(port, "/?error=access_denied&state=s1"));
        let r = wait_for_code(l, "s1", Duration::from_secs(5), &AtomicBool::new(false));
        assert!(r.unwrap_err().contains("cancelado"));
        t.join().unwrap();
    }

    #[test]
    fn loopback_cancelled_by_the_app() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let cancel = AtomicBool::new(true);
        let r = wait_for_code(l, "s1", Duration::from_secs(5), &cancel);
        assert_eq!(r, Err("login cancelado".to_string()));
    }

    #[test]
    fn scope_needs_drive() {
        assert!(scope_has_drive(Some(
            "openid https://www.googleapis.com/auth/drive.file https://www.googleapis.com/auth/userinfo.email"
        )));
        assert!(!scope_has_drive(Some(
            "openid https://www.googleapis.com/auth/userinfo.email"
        )));
        // Sem o campo na resposta, não dá para saber: segue (o envio avisa depois).
        assert!(scope_has_drive(None));
    }

    #[test]
    fn loopback_timeout() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let r = wait_for_code(l, "s1", Duration::from_millis(200), &AtomicBool::new(false));
        assert!(r.unwrap_err().contains("demorou demais"));
    }

    struct FixedHttp(u16, &'static str);
    impl Http for FixedHttp {
        fn send(&self, _p: Request) -> Result<Response, CloudError> {
            Ok(Response {
                status: self.0,
                headers: vec![],
                body: self.1.as_bytes().to_vec(),
            })
        }
    }

    #[test]
    fn revoked_token_asks_for_login() {
        let t = KeyringToken::with(
            "nuvem:gdrive:abc".into(),
            test_client(),
            Box::new(FixedHttp(400, r#"{"error":"invalid_grant"}"#)),
            |_| Some("refresh-velho".into()),
        );
        assert!(matches!(t.refresh(), Err(CloudError::Login)));
    }

    #[test]
    fn refreshed_token_is_cached() {
        let t = KeyringToken::with(
            "nuvem:gdrive:abc".into(),
            test_client(),
            Box::new(FixedHttp(200, r#"{"access_token":"a1","expires_in":3600}"#)),
            |_| Some("r".into()),
        );
        assert_eq!(t.current().unwrap(), "a1");
        assert_eq!(t.current().unwrap(), "a1");
    }

    #[test]
    fn missing_refresh_token_asks_for_login() {
        let t = KeyringToken::with(
            "nuvem:gdrive:abc".into(),
            test_client(),
            Box::new(FixedHttp(200, "{}")),
            |_| None,
        );
        assert!(matches!(t.current(), Err(CloudError::Login)));
    }
}
