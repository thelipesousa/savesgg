//! Formatos da nuvem que já estão gravados nos PCs das pessoas. Se um destes testes
//! falhar, a versão nova perderia a conta conectada ou reenviaria os backups.

use std::path::Path;

use savesgg_core::config::Config;
use savesgg_core::nuvem::sync::{carregar_estado, salvar_estado};
use savesgg_core::nuvem::{ContaNuvem, ProvedorNuvem, pasta_preparacao};
use serde_json::{Value, json};

fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn connected_account_survives_loading_and_saving_the_config() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("config.json");
    let saved = json!([{
        "provedor": "gdrive", "id": "123", "email": "ana@exemplo.com", "nome": "Ana"
    }]);
    std::fs::write(&path, json!({ "contas_nuvem": saved }).to_string()).unwrap();

    let config = Config::load_or_default(&path);
    assert_eq!(config.contas_nuvem.len(), 1);
    config.save(&path).unwrap();
    assert_eq!(read(&path)["contas_nuvem"], saved);
}

#[test]
fn destination_id_and_staging_folder_do_not_change() {
    let account = ContaNuvem {
        provedor: ProvedorNuvem::Gdrive,
        id: "123".into(),
        email: String::new(),
        nome: String::new(),
    };
    // O id também é a chave do login no Gerenciador de Credenciais.
    assert_eq!(account.destino_id(), "nuvem:gdrive:123");
    assert_eq!(
        pasta_preparacao(Path::new("base"), "nuvem:gdrive:123"),
        Path::new("base").join("nuvem").join("f3119e34bf9dcdee")
    );
}

#[test]
fn sync_state_file_keeps_its_name_and_fields() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("estado.json");
    let saved = json!({ "arquivos": {
        "SavesGG/hades/2026-11-20_21-40-05.zip": { "blake3": "abc", "tamanho": 10 }
    }});
    std::fs::write(&path, saved.to_string()).unwrap();

    let state = carregar_estado(t.path());
    assert_eq!(state.arquivos.len(), 1);
    std::fs::remove_file(&path).unwrap();
    salvar_estado(t.path(), &state).unwrap();
    assert_eq!(read(&path), saved);
}
