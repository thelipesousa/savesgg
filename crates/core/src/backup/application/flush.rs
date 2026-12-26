//! Envia a fila de pendentes para o destino que voltou.

use super::ports::{BackupStore, VersionId};
use crate::CoreError;

/// Envia só as versões listadas e apaga da fila só elas: uma versão que entrar na fila
/// durante o envio fica para a próxima vez. O índice do destino se reconstrói pelos
/// json, e só depois dele gravado a fila é limpa.
pub fn flush(
    queue: &dyn BackupStore,
    dest: &dyn BackupStore,
    list: &[VersionId],
) -> Result<usize, CoreError> {
    if list.is_empty() {
        return Ok(0);
    }
    if !dest.is_available() {
        return Err(CoreError::DestinationUnavailable(
            dest.location().to_path_buf(),
        ));
    }
    let mut sent = 0;
    for version in list {
        if dest.has_version(version) {
            continue;
        }
        let (zip, json) = queue.version_files(version);
        dest.import(version, &zip, &json)?;
        sent += 1;
    }
    dest.save_index(&dest.load_index()?)?;
    // Só o que foi enviado sai da fila; o índice da fila é refeito pelo que sobrou.
    for v in list {
        queue.delete_version(&v.game_id, &v.stem);
    }
    let rest = queue.rebuild_index();
    if rest.games.is_empty() {
        queue.clear();
    } else {
        queue.save_index(&rest)?;
    }
    Ok(sent)
}
