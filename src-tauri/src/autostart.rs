//! Start with Windows: keeps the Run value pointing at this copy of FrameDoctor and reports
//! whether Windows will actually start it at sign-in.

use framedoctor_core::autostart::{self, APPROVED_KEY, AutostartStatus, RUN_KEY, RUN_VALUE};
use framedoctor_core::changelog::Source;
use framedoctor_core::clock::unix_now;
use framedoctor_core::model::Hive;
use framedoctor_winsys::actions::WinActions;
use framedoctor_winsys::registry;
use tauri::{AppHandle, Manager};

use crate::state::AppState;

fn registered() -> Option<String> {
    registry::get_string(Hive::CurrentUser, RUN_KEY, RUN_VALUE).ok().flatten()
}

/// Turns Start with Windows on or off for this exe, through the change log.
pub fn set(app: &AppHandle, on: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let title = if on { "Start FrameDoctor with Windows" } else { "Don't start FrameDoctor with Windows" };
    let after = autostart::run_setting(on.then_some(exe.as_path()));
    let state = app.state::<AppState>();
    state.log.lock().unwrap().apply(&WinActions::new(), Source::App, title, after, unix_now()).map(|_| ()).map_err(|e| e.to_string())
}

/// On start: when Start with Windows is on but the Run value is missing or points at a copy
/// that no longer exists (moved, cleaned up), repoint it here. Logged like any change.
/// Development builds never touch it.
pub fn repair(app: &AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    let state = app.state::<AppState>();
    let wanted = state.settings.lock().map(|s| s.autostart).unwrap_or(false);
    let Ok(exe) = std::env::current_exe() else { return };
    if let Some(fix) = autostart::reconcile(wanted, registered().as_deref(), &exe, &|p| p.exists()) {
        let result = state.log.lock().unwrap().apply(&WinActions::new(), Source::App, "Update where Windows starts FrameDoctor from", fix, unix_now());
        if let Err(e) = result {
            state.notice(format!("Start with Windows couldn't be updated: {e}"));
        }
    }
}

pub fn status(app: &AppHandle) -> AutostartStatus {
    let wanted = app.state::<AppState>().settings.lock().map(|s| s.autostart).unwrap_or(false);
    let exe = std::env::current_exe().unwrap_or_default();
    let approved = registry::get_binary(Hive::CurrentUser, APPROVED_KEY, RUN_VALUE).ok().flatten();
    autostart::status(wanted, registered().as_deref(), approved.as_deref(), &exe)
}
