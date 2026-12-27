//! As pastas do usuário atual, pelas pastas conhecidas do Windows.

use std::path::PathBuf;

use crate::paths::PathContext;

impl PathContext {
    /// Monta o contexto do usuário atual usando as pastas conhecidas do sistema
    /// (respeita Documentos redirecionados, por exemplo para o OneDrive).
    pub fn from_system() -> PathContext {
        let home = dirs::home_dir().unwrap_or_default();
        let app_data = dirs::data_dir().unwrap_or_else(|| home.join(r"AppData\Roaming"));
        let local_app_data = dirs::data_local_dir().unwrap_or_else(|| home.join(r"AppData\Local"));
        let local_app_data_low = local_app_data
            .parent()
            .map(|p| p.join("LocalLow"))
            .unwrap_or_else(|| home.join(r"AppData\LocalLow"));
        PathContext {
            documents: dirs::document_dir().unwrap_or_else(|| home.join("Documents")),
            public: dirs::public_dir().unwrap_or_else(|| PathBuf::from(r"C:\Users\Public")),
            program_data: std::env::var_os("PROGRAMDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData")),
            os_user_name: std::env::var("USERNAME").unwrap_or_default(),
            store_user_id: None,
            app_data,
            local_app_data,
            local_app_data_low,
            home,
        }
    }
}
