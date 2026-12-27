//! Ícone na bandeja do Windows: estado do backup automático e menu rápido.

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::auto::AutoStatusView;
use crate::state::AppState;

pub const TRAY_ID: &str = "principal";
/// Centro do ponto de estado no ícone.
pub const DOT_X: u32 = 24;
pub const DOT_Y: u32 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayState {
    Protected,
    AtRisk,
    Copying,
    Paused,
}

pub fn tray_state(s: &AutoStatusView) -> TrayState {
    if s.paused {
        TrayState::Paused
    } else if s.copying {
        TrayState::Copying
    } else if s.at_risk > 0 {
        TrayState::AtRisk
    } else {
        TrayState::Protected
    }
}

/// Coração pixel da logo (grade de 64, igual a `design/marca/savesgg-coracao.svg`):
/// retângulos `(x, y, largura, altura)`.
const HEART: [(u32, u32, u32, u32); 15] = [
    (16, 16, 6, 6),
    (22, 16, 6, 6),
    (36, 16, 6, 6),
    (42, 16, 6, 6),
    (10, 22, 6, 6),
    (22, 22, 6, 6),
    (28, 22, 8, 6),
    (36, 22, 6, 6),
    (42, 22, 6, 6),
    (48, 22, 6, 6),
    (10, 28, 44, 6),
    (16, 34, 32, 6),
    (22, 40, 20, 6),
    (26, 46, 12, 6),
    (29, 52, 6, 6),
];
const SHINE: (u32, u32, u32, u32) = (16, 22, 6, 6);
const CHECK: [(u32, u32, u32, u32); 5] = [
    (20, 31, 4, 5),
    (24, 34, 4, 5),
    (28, 30, 4, 5),
    (32, 26, 4, 5),
    (36, 22, 4, 5),
];

fn inside(r: &(u32, u32, u32, u32), x: u32, y: u32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

/// Cor do coração no ponto `(x, y)` da grade de 64, se houver.
fn heart_color(x: u32, y: u32) -> Option<[u8; 4]> {
    if CHECK.iter().any(|r| inside(r, x, y)) {
        Some([0x0d, 0x11, 0x17, 0xff])
    } else if inside(&SHINE, x, y) {
        Some([0xff, 0xd6, 0xdb, 0xff])
    } else if HEART.iter().any(|r| inside(r, x, y)) {
        Some([0xff, 0x3b, 0x4f, 0xff])
    } else {
        None
    }
}

/// Ícone 32×32 desenhado no código: o coração da logo com um ponto da cor do estado.
pub fn tray_icon_rgba(state: TrayState) -> (Vec<u8>, u32, u32) {
    const W: u32 = 32;
    let dot: [u8; 4] = match state {
        TrayState::Protected => [0x19, 0xe6, 0xa0, 0xff],
        // amarelo, para não sumir em cima do coração vermelho
        TrayState::AtRisk => [0xff, 0xc2, 0x33, 0xff],
        TrayState::Copying => [0x4d, 0x9f, 0xff, 0xff],
        TrayState::Paused => [0x9a, 0xa5, 0xa0, 0xff],
    };
    let edge = [0x0b, 0x10, 0x0e, 0xff];
    let mut v = vec![0u8; (W * W * 4) as usize];
    let mut put = |x: u32, y: u32, c: [u8; 4]| {
        let i = ((y * W + x) * 4) as usize;
        v[i..i + 4].copy_from_slice(&c);
    };
    // o coração ocupa x 10..54 e y 16..58 da grade de 64; amostra o centro de cada
    // pixel (escala 1:2), subindo 5 para centralizar na vertical
    for y in 0..W {
        for x in 0..W {
            if let Some(c) = heart_color(x * 2 + 1, y * 2 + 1 + 5) {
                put(x, y, c);
            }
        }
    }
    for y in 0..W {
        for x in 0..W {
            let (dx, dy) = (x as i32 - DOT_X as i32, y as i32 - DOT_Y as i32);
            let d2 = dx * dx + dy * dy;
            if d2 <= 49 {
                put(x, y, if d2 >= 36 { edge } else { dot });
            }
        }
    }
    (v, W, W)
}

pub fn tray_tooltip(s: &AutoStatusView) -> String {
    let base = "SavesGG — ";
    if s.paused {
        return format!("{base}backup automático pausado");
    }
    if s.copying {
        return format!("{base}copiando saves…");
    }
    if let Some(game) = s.running.first() {
        return format!("{base}jogando {game} (copio quando fechar)");
    }
    match s.at_risk {
        0 => format!("{base}protegido"),
        1 => format!("{base}1 jogo sem cópia fora do PC"),
        n => format!("{base}{n} jogos sem cópia fora do PC"),
    }
}

/// Mostra e traz a janela principal para a frente.
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn menu(app: &AppHandle, s: &AutoStatusView) -> tauri::Result<Menu<tauri::Wry>> {
    let state = app.state::<AppState>();
    let plugged = state
        .plugged
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let m = Menu::new(app)?;
    m.append(&MenuItem::with_id(
        app,
        "backup_agora",
        "Fazer backup agora",
        true,
        None::<&str>,
    )?)?;
    m.append(&MenuItem::with_id(
        app,
        "abrir",
        "Abrir SavesGG",
        true,
        None::<&str>,
    )?)?;
    let pause_label = if s.paused {
        "Retomar backup automático"
    } else {
        "Pausar backup automático"
    };
    m.append(&MenuItem::with_id(
        app,
        "pausar",
        pause_label,
        true,
        None::<&str>,
    )?)?;
    if !plugged.is_empty() {
        m.append(&PredefinedMenuItem::separator(app)?)?;
        for d in &plugged {
            let id = format!("copiar:{}", d.id);
            let text = format!("Copiar tudo para {}", d.label);
            m.append(&MenuItem::with_id(app, id, text, true, None::<&str>)?)?;
        }
    }
    m.append(&PredefinedMenuItem::separator(app)?)?;
    m.append(&MenuItem::with_id(app, "sair", "Sair", true, None::<&str>)?)?;
    Ok(m)
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "abrir" => show_main(app),
        "sair" => app.exit(0),
        "pausar" => {
            let state = app.state::<AppState>();
            let paused = !state.config().auto_paused;
            if let Err(e) = state.update_config(|c| c.auto_paused = paused) {
                log::warn!("bandeja: {e}");
            }
            crate::auto::publish(app, |s| s.paused = paused);
        }
        "backup_agora" => {
            let app = app.clone();
            std::thread::spawn(move || crate::auto::backup_all_now(&app));
        }
        other => {
            if let Some(dest) = other.strip_prefix("copiar:") {
                let (app, dest) = (app.clone(), dest.to_string());
                std::thread::spawn(move || {
                    let state = app.state::<AppState>();
                    let r = crate::commands::backup::copy_all_blocking(&state, &dest);
                    let errors = r.iter().filter(|x| x.status == "error").count();
                    let msg = if errors == 0 {
                        "Todos os saves foram copiados.".to_string()
                    } else {
                        format!(
                            "{errors} jogo(s) não puderam ser copiados. Abra o SavesGG para ver."
                        )
                    };
                    crate::notify_user(&app, "Cópia para o disco", &msg);
                });
            }
        }
    }
}

/// Cria o ícone na bandeja.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let s = AutoStatusView::default();
    let (rgba, w, h) = tray_icon_rgba(tray_state(&s));
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(Image::new_owned(rgba, w, h))
        .tooltip(tray_tooltip(&s))
        .menu(&menu(app, &s)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id.as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// Atualiza ícone, dica e menu conforme o estado.
pub fn update(app: &AppHandle, s: &AutoStatusView) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let (rgba, w, h) = tray_icon_rgba(tray_state(s));
    let _ = tray.set_icon(Some(Image::new_owned(rgba, w, h)));
    let _ = tray.set_tooltip(Some(tray_tooltip(s)));
    if let Ok(m) = menu(app, s) {
        let _ = tray.set_menu(Some(m));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st() -> AutoStatusView {
        AutoStatusView::default()
    }

    #[test]
    fn icon_is_32x32_rgba() {
        let (v, w, h) = tray_icon_rgba(TrayState::Protected);
        assert_eq!((w, h), (32, 32));
        assert_eq!(v.len(), 32 * 32 * 4);
    }

    #[test]
    fn icon_draws_the_heart() {
        let (v, w, _) = tray_icon_rgba(TrayState::Protected);
        let px = |x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [v[i], v[i + 1], v[i + 2], v[i + 3]]
        };
        assert_eq!(px(0, 0)[3], 0, "canto transparente");
        assert_eq!(px(6, 13), [0xff, 0x3b, 0x4f, 0xff], "corpo vermelho");
    }

    #[test]
    fn states_have_different_colors() {
        let px = |s| {
            let (v, w, _) = tray_icon_rgba(s);
            let i = ((DOT_Y * w + DOT_X) * 4) as usize;
            [v[i], v[i + 1], v[i + 2], v[i + 3]]
        };
        let all = [
            px(TrayState::Protected),
            px(TrayState::AtRisk),
            px(TrayState::Copying),
            px(TrayState::Paused),
        ];
        for a in 0..4 {
            for b in a + 1..4 {
                assert_ne!(all[a], all[b], "{a} e {b}");
            }
        }
    }

    #[test]
    fn state_comes_from_the_status() {
        assert_eq!(tray_state(&st()), TrayState::Protected);
        assert_eq!(
            tray_state(&AutoStatusView { at_risk: 2, ..st() }),
            TrayState::AtRisk
        );
        assert_eq!(
            tray_state(&AutoStatusView {
                copying: true,
                at_risk: 2,
                ..st()
            }),
            TrayState::Copying
        );
        assert_eq!(
            tray_state(&AutoStatusView {
                paused: true,
                copying: true,
                ..st()
            }),
            TrayState::Paused
        );
    }

    #[test]
    fn tooltip_for_each_state() {
        assert!(
            tray_tooltip(&AutoStatusView {
                paused: true,
                ..st()
            })
            .contains("pausado")
        );
        assert!(tray_tooltip(&AutoStatusView { at_risk: 2, ..st() }).contains("2 jogos sem cópia"));
        assert!(tray_tooltip(&AutoStatusView { at_risk: 1, ..st() }).contains("1 jogo sem cópia"));
        assert!(tray_tooltip(&st()).contains("protegido"));
        assert!(
            tray_tooltip(&AutoStatusView {
                copying: true,
                ..st()
            })
            .contains("copiando")
        );
        let playing = AutoStatusView {
            running: vec!["Hades II".into()],
            ..st()
        };
        assert!(tray_tooltip(&playing).contains("Hades II"));
    }
}
