//! Converte saves do GTA 6 do PS5 (já descriptografados do console) para o PC.
//!
//! Camadas: `domain` (formato do save, sem arquivos), `application` (casos de uso e
//! portas) e `infrastructure` (zip, pastas e chaves). As dependências só apontam para
//! dentro. O crate não conhece o resto do SavesGG: quem passa os caminhos é o app.
//!
//! Nenhum valor secreto do jogo existe aqui: o usuário traz o arquivo de chaves dele.

pub mod application;
pub mod domain;
pub mod infrastructure;
