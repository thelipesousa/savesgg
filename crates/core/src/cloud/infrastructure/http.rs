//! HTTP mínimo para os provedores de nuvem (testável com respostas gravadas).

use std::time::Duration;

use crate::cloud::CloudError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn new(method: &'static str, url: impl Into<String>) -> Self {
        Request {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_string(), value.into()));
        self
    }

    pub fn body(mut self, body: Vec<u8>) -> Self {
        self.body = body;
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// Valor de um cabeçalho, sem diferenciar maiúsculas.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Faz uma requisição. Erro só quando nem houve resposta (rede); status HTTP de erro
/// volta como `Response` para quem chamou decidir.
pub trait Http: Send + Sync {
    fn send(&self, p: Request) -> Result<Response, CloudError>;
}

/// Token de acesso com renovação (o refresh token fica no Gerenciador de Credenciais).
pub trait AccessToken: Send + Sync {
    fn current(&self) -> Result<String, CloudError>;
    fn refresh(&self) -> Result<String, CloudError>;
}

/// Tamanho máximo de resposta lida para a memória (um save maior que isso é "grande").
const MAX_BODY: u64 = 4 * 1024 * 1024 * 1024;

/// `Http` de verdade, com ureq.
pub struct UreqHttp {
    agent: ureq::Agent,
}

impl Default for UreqHttp {
    fn default() -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_global(Some(Duration::from_secs(30 * 60)))
            .build()
            .into();
        UreqHttp { agent }
    }
}

impl Http for UreqHttp {
    fn send(&self, p: Request) -> Result<Response, CloudError> {
        let mut req = ureq::http::Request::builder().method(p.method).uri(&p.url);
        for (k, v) in &p.headers {
            req = req.header(k, v);
        }
        let req = req
            .body(p.body)
            .map_err(|e| CloudError::Local(format!("requisição inválida: {e}")))?;
        let mut resp = self
            .agent
            .run(req)
            .map_err(|e| CloudError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let headers = resp
            .headers()
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
            .collect();
        let body = resp
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|e| CloudError::Network(e.to_string()))?;
        Ok(Response {
            status,
            headers,
            body,
        })
    }
}

/// Codifica um valor para ir na URL (query ou caminho).
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_escapes_reserved() {
        assert_eq!(encode("a b'c/d"), "a%20b%27c%2Fd");
        assert_eq!(encode("ção"), "%C3%A7%C3%A3o");
    }

    #[test]
    fn header_ignores_case() {
        let r = Response {
            status: 200,
            headers: vec![("Location".into(), "x".into())],
            body: vec![],
        };
        assert_eq!(r.header("location"), Some("x"));
    }
}
