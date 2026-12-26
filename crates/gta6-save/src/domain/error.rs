//! Erros mostrados ao usuário. Nunca carregam valores de chave.

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error(
        "Nenhum save do GTA 6 do PS5 foi encontrado aqui. Escolha o zip já descriptografado, como o que o GarlicTransfer exporta."
    )]
    NoSaves,
    #[error("Este arquivo não é um zip válido ou está danificado.")]
    BadZip,
    #[error("Este arquivo é grande demais para ser um save do GTA 6.")]
    TooBig,
    #[error("Este save usa um formato que o SavesGG ainda não conhece. Nada foi alterado.")]
    UnknownFormat,
    #[error("Este save está danificado.")]
    Damaged,
    #[error("Este não é o arquivo de chaves esperado (gta6_save_tool.py).")]
    BadKeyFile,
    #[error("Escolha o arquivo de chaves antes de converter.")]
    MissingKeys,
    #[error("Estas chaves não servem para este save, ou o save está danificado.")]
    WrongKeys,
    #[error("Feche {0} e o jogo antes de continuar.")]
    Running(String),
    #[error("Pasta de saves não encontrada. Abra o jogo uma vez nesse programa e tente de novo.")]
    TargetNotFound,
    #[error(
        "Os saves que já estão no PC usam um formato que o SavesGG não conhece ({0}). Nada foi alterado."
    )]
    UnknownLayout(String),
    #[error("A cópia de segurança não passou na conferência. Nada foi alterado.")]
    BackupFailed,
    #[error("O save gravado não passou na conferência. A gravação foi desfeita.")]
    VerifyFailed,
    #[error("Conversão não encontrada ou já desfeita.")]
    NothingToUndo,
    #[error("Nenhum save do GTA 6 foi encontrado no PC. Salve no jogo e tente de novo.")]
    NoPcSaves,
    #[error(
        "O PS5 ainda não tem um save no espaço {0}. Crie um save nele no console e exporte de novo."
    )]
    NotOnPs5(String),
    #[error(
        "O save {0} do PS5 é mais novo que o do PC. Atualize a lista e confirme antes de gerar."
    )]
    NewerOnPs5(String),
    #[error("O save do PS5 usado como modelo está incompleto ou tem um formato desconhecido.")]
    BadTemplate,
    #[error("Este salvamento automático não cabe no espaço reservado pelo PS5.")]
    AutosaveTooBig,
    #[error("Escolha pelo menos um save.")]
    NothingSelected,
    #[error("Não deu para ler ou gravar os arquivos: {0}")]
    Io(#[from] std::io::Error),
}
