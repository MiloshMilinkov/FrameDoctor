use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, Wry};

use crate::state::AppState;

pub const MAIN: &str = "main";
const TRAY: &str = "tray";

fn build_menu(app: &AppHandle, session_game: Option<&str>) -> tauri::Result<Menu<Wry>> {
    let session_mode = app.state::<AppState>().settings.lock().map(|s| s.session_mode).unwrap_or(false);
    let open = MenuItem::with_id(app, "open", "Open FrameDoctor", true, None::<&str>)?;
    let mode = CheckMenuItem::with_id(app, "session_mode", "Session Mode", true, session_mode, None::<&str>)?;
    let end_label = match session_game {
        Some(g) => format!("End session now ({g})"),
        None => "End session now".to_string(),
    };
    let end = MenuItem::with_id(app, "end_session", end_label, session_game.is_some(), None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    Menu::with_items(app, &[&open, &mode, &end, &quit])
}

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let icon = app.default_window_icon().cloned().ok_or_else(|| tauri::Error::AssetNotFound("app icon".into()))?;
    TrayIconBuilder::with_id(TRAY)
        .icon(icon)
        .tooltip("FrameDoctor")
        .menu(&build_menu(app, None)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => open_main_window(app),
            "session_mode" => toggle_session_mode(app),
            "end_session" => {
                let app = app.clone();
                std::thread::spawn(move || crate::session_manager::end_session(&app));
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                open_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn toggle_session_mode(app: &AppHandle) {
    let state = app.state::<AppState>();
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.session_mode = !s.session_mode;
        s.clone()
    };
    if let Err(e) = state.save_settings(&snapshot) {
        state.notice(e);
    }
    refresh_menu(app);
    let _ = tauri::Emitter::emit(app, "settings-changed", ());
}

/// Rebuilds the tray menu (Session Mode tick, End session label).
pub fn refresh_menu(app: &AppHandle) {
    let game = app.state::<AppState>().session.lock().ok().and_then(|s| s.as_ref().map(|s| s.game.name.clone()));
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY), build_menu(app, game.as_deref())) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Shows the active session in the tooltip and menu.
pub fn set_session(app: &AppHandle, game: Option<&str>) {
    if let Some(tray) = app.tray_by_id(TRAY) {
        let tip = match game {
            Some(g) => format!("FrameDoctor — session: {g}"),
            None => "FrameDoctor".to_string(),
        };
        let _ = tray.set_tooltip(Some(tip));
    }
    refresh_menu(app);
}

/// Focuses the main window, or creates it if it was closed (closing destroys the webview).
pub fn open_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let _ = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default())
        .title("FrameDoctor")
        .inner_size(960.0, 680.0)
        .min_inner_size(760.0, 520.0)
        .build();
}
