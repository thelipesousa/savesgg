/// Erros da nuvem. As mensagens vão para a tela: nunca levam token.
#[derive(Debug, thiserror::Error)]
pub enum CloudError {
    #[error("sem conexão com a nuvem: {0}")]
    Network(String),
    #[error("entre de novo na conta")]
    Login,
    #[error("a nuvem recusou: {0}")]
    Server(String),
    #[error("{0}")]
    Local(String),
}
