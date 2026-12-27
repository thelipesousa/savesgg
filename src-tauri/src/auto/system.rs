//! O que o motor pede ao Windows: processos abertos, vigia de pastas e prioridade baixa.

use std::path::PathBuf;

use notify::{RecursiveMode, Watcher};

use savesgg_core::watch::ProcInfo;

/// Vigia as pastas; devolve as que falharam (sumiram, sem permissão) sem parar.
pub fn try_watch(w: &mut impl Watcher, roots: &[PathBuf]) -> Vec<(PathBuf, String)> {
    roots
        .iter()
        .filter_map(|r| {
            w.watch(r, RecursiveMode::Recursive)
                .err()
                .map(|e| (r.clone(), e.to_string()))
        })
        .collect()
}

#[cfg(windows)]
pub(super) fn background_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
    };
    // SAFETY: só altera a prioridade da própria thread.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

#[cfg(not(windows))]
pub(super) fn background_priority() {}

/// Volta à prioridade normal (depois de `background_priority`, na mesma thread).
#[cfg(windows)]
pub(super) fn normal_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_END,
    };
    // SAFETY: só altera a prioridade da própria thread.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
    }
}

#[cfg(not(windows))]
pub(super) fn normal_priority() {}

pub(super) fn processes(sys: &mut sysinfo::System) -> Vec<ProcInfo> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    sys.processes()
        .iter()
        .filter_map(|(pid, p)| {
            p.exe().map(|e| ProcInfo {
                pid: pid.as_u32(),
                exe: e.to_path_buf(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_goes_on_when_a_folder_is_missing() {
        let t = tempfile::tempdir().unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut w = notify::recommended_watcher(move |r| {
            let _ = tx.send(r);
        })
        .unwrap();
        let roots = vec![t.path().to_path_buf(), PathBuf::from("Z:/nao/existe")];
        let errors = try_watch(&mut w, &roots);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, PathBuf::from("Z:/nao/existe"));
    }
}
