//! Tauri commands: the only way the UI reads or changes anything. Errors are plain strings
//! for people, except recording errors, which use stable codes the UI branches on.

use std::collections::BTreeMap;

use framedoctor_core::apps::{CloseMethod, close_method, is_own_tool, launcher_of};
use framedoctor_core::changelog::{Change, Source, UndoOutcome};
use framedoctor_core::checks::{Action, CheckResult, gpu, run_all};
use framedoctor_core::library::{Game, Launcher};
use framedoctor_core::model::Hive;
use framedoctor_core::record::{self, SessionRecord, SessionSummary};
use framedoctor_core::session::Settings;
use framedoctor_core::setting::Setting;
use framedoctor_winsys::actions::WinActions;
use framedoctor_winsys::probe::WinProbe;
use framedoctor_winsys::recorder::RecordError;
use framedoctor_winsys::foreground::foreground_pid;
use framedoctor_winsys::{elevate, paths, process};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::session_manager;
use framedoctor_core::clock::unix_now;

use crate::state::{AppState, long_paths};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Runs blocking system work (WMI, UAC, waits) off the async runtime.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn run_health_check(app: AppHandle) -> Result<Vec<CheckResult>, String> {
    let results = blocking(move || {
        let state = app.state::<AppState>();
        let seen = state.settings.lock().unwrap().known_games.clone();
        let user_paths = state.user_paths();
        let probe = WinProbe { user_paths: user_paths.clone(), gpu_out_of_process: true };
        let mut results = run_all(&probe, &seen, &user_paths);
        // Check 5's load part: the PCIe link read during the most recent recording.
        if let Some(latest) = record::list(&paths::sessions_dir()).first() {
            results.extend(gpu::pcie_under_load(&latest.pcie));
        }
        *state.health.lock().unwrap() = results.clone();
        results
    })
    .await?;
    Ok(results)
}

#[tauri::command]
pub async fn apply_fix(app: AppHandle, result_id: String, action_index: usize) -> Result<Change, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let (label, after) = {
            let health = state.health.lock().unwrap();
            let r = health.iter().find(|r| r.id == result_id).ok_or("That check result is out of date; run Health Check again.")?;
            match r.actions.get(action_index) {
                Some(Action::Fix { label, after }) => (label.clone(), after.clone()),
                _ => return Err("That fix isn't available.".to_string()),
            }
        };
        let mut log = state.log.lock().unwrap();
        let id = log.apply(&WinActions::new(), Source::Health { check: result_id }, &label, after, unix_now()).map_err(|e| e.to_string())?;
        log.get(id).cloned().ok_or_else(|| "change not found".to_string())
    })
    .await?
}

#[tauri::command]
pub fn list_changes(state: State<'_, AppState>) -> Vec<Change> {
    let mut v = state.log.lock().unwrap().entries().to_vec();
    v.reverse();
    v
}

#[tauri::command]
pub async fn undo_change(app: AppHandle, id: u64, force: bool) -> Result<UndoOutcome, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let mut log = state.log.lock().unwrap();
        log.undo(&WinActions::new(), id, force).map_err(|e| e.to_string())
    })
    .await?
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
pub async fn save_settings(app: AppHandle, mut settings: Settings) -> Result<(), String> {
    settings.user_paths = long_paths(settings.user_paths);
    blocking(move || {
        let state = app.state::<AppState>();
        let old = state.settings.lock().unwrap().clone();
        // Games seen running are recorded by the app itself; the page's copy may be stale.
        settings.known_games = old.known_games.clone();
        state.save_settings(&settings)?;
        if old.autostart != settings.autostart {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let data = settings.autostart.then(|| format!("\"{}\" --tray", exe.display()));
            let title = if settings.autostart { "Start FrameDoctor with Windows" } else { "Don't start FrameDoctor with Windows" };
            let after = Setting::RegString { hive: Hive::CurrentUser, key: RUN_KEY.into(), value: "FrameDoctor".into(), data };
            if let Err(e) = state.log.lock().unwrap().apply(&WinActions::new(), Source::App, title, after, unix_now()) {
                settings.autostart = old.autostart;
                let _ = state.save_settings(&settings);
                *state.settings.lock().unwrap() = settings;
                return Err(e.to_string());
            }
        }
        let paths_changed = old.user_paths != settings.user_paths;
        let mode_changed = old.session_mode != settings.session_mode;
        *state.settings.lock().unwrap() = settings;
        if paths_changed {
            session_manager::invalidate_libraries(&app);
        }
        if mode_changed {
            crate::tray::refresh_menu(&app);
        }
        Ok(())
    })
    .await?
}

#[tauri::command]
pub async fn list_games(app: AppHandle) -> Result<Vec<Game>, String> {
    blocking(move || {
        let mut games: Vec<Game> = session_manager::libraries(&app).into_iter().flat_map(|l| l.games).collect();
        let state = app.state::<AppState>();
        for k in &state.settings.lock().unwrap().known_games {
            let dir = framedoctor_core::path::norm(&k.install_dir);
            if !games.iter().any(|g| framedoctor_core::path::norm(&g.install_dir) == dir) {
                games.push(Game { name: k.name.clone(), install_dir: k.install_dir.clone(), exe: Some(k.exe.clone()), launcher: Launcher::User });
            }
        }
        games.sort_by_key(|g| g.name.to_lowercase());
        games
    })
    .await
}

/// A running app the user can pick for Session Mode to close.
#[derive(Serialize)]
pub struct AppChoice {
    pub exe_name: String,
    pub exe: String,
    pub has_windows: bool,
    pub closeable: bool,
    pub launcher: bool,
}

#[tauri::command]
pub async fn running_apps() -> Result<Vec<AppChoice>, String> {
    blocking(|| {
        let mut by_name: BTreeMap<String, AppChoice> = BTreeMap::new();
        let windows_dir = std::path::PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()));
        for r in process::running_apps() {
            if framedoctor_core::path::is_under(&r.exe, &windows_dir) || is_own_tool(&r.exe_name) {
                continue; // Windows' own processes and FrameDoctor's are never offered
            }
            let e = by_name.entry(r.exe_name.to_lowercase()).or_insert_with(|| AppChoice {
                exe_name: r.exe_name.clone(),
                exe: r.exe.to_string_lossy().to_string(),
                has_windows: false,
                closeable: false,
                launcher: launcher_of(&r.exe_name).is_some(),
            });
            e.has_windows |= r.has_windows;
            e.closeable = close_method(&e.exe_name, e.has_windows) != CloseMethod::Unsupported;
        }
        by_name.into_values().collect()
    })
    .await
}

#[derive(Serialize)]
pub struct SessionStatus {
    pub game: String,
    pub pid: u32,
    pub started_unix: i64,
    pub changes: Vec<String>,
    pub notes: Vec<String>,
    pub recording: bool,
    /// The game (or another process from its folder) has the foreground right now.
    pub in_focus: bool,
}

#[tauri::command]
pub fn session_status(state: State<'_, AppState>) -> Option<SessionStatus> {
    let recording = state.recording.lock().unwrap().is_some();
    let foreground = foreground_pid();
    state.session.lock().unwrap().as_ref().map(|s| SessionStatus {
        game: s.game.name.clone(),
        pid: s.pid,
        started_unix: s.started_unix,
        changes: s.journal.entries.iter().map(|e| e.title.clone()).collect(),
        notes: s.notes.clone(),
        recording,
        in_focus: foreground.is_some_and(|fg| {
            fg == s.pid || process::exe_path(fg).is_some_and(|exe| framedoctor_core::library::detect::same_game(&s.game, &exe))
        }),
    })
}

#[tauri::command]
pub async fn end_session(app: AppHandle) -> Result<(), String> {
    blocking(move || session_manager::end_session(&app)).await
}

#[derive(Serialize)]
pub struct RecordingStatus {
    pub game: String,
    pub started_unix: i64,
}

#[tauri::command]
pub fn recording_status(state: State<'_, AppState>) -> Option<RecordingStatus> {
    state.recording.lock().unwrap().as_ref().map(|r| RecordingStatus { game: r.game().to_string(), started_unix: r.started_unix() })
}

fn record_error(e: RecordError) -> String {
    match e {
        RecordError::AccessDenied => "access_denied".into(),
        RecordError::Declined => "declined".into(),
        RecordError::NoFrames => "no_frames".into(),
        RecordError::Other(s) => s,
    }
}

#[tauri::command]
pub async fn start_recording(app: AppHandle, elevated: bool) -> Result<(), String> {
    blocking(move || {
        let (pid, game) = session_manager::current_game(&app).ok_or("no game running")?;
        let elevated = elevated && !elevate::perflog_active();
        session_manager::start_recording(&app, pid, &game, elevated).map_err(record_error)
    })
    .await?
}

#[tauri::command]
pub async fn stop_recording(app: AppHandle) -> Result<SessionSummary, String> {
    blocking(move || match session_manager::finish_recording(&app) {
        Some(r) => r.map_err(record_error),
        None => Err("No recording is running.".to_string()),
    })
    .await?
}

#[derive(Serialize)]
pub struct RecordingPermission {
    /// In the group and signed in since: recordings need no prompt.
    pub active: bool,
    /// In the group (may still need a sign-out).
    pub member: bool,
}

#[tauri::command]
pub async fn recording_permission() -> Result<RecordingPermission, String> {
    blocking(|| RecordingPermission { active: elevate::perflog_active(), member: elevate::is_perflog_member() }).await
}

#[tauri::command]
pub async fn allow_recording(app: AppHandle, enable: bool) -> Result<Change, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let title = if enable { "Allow recording without admin prompts (Performance Log Users)" } else { "Remove recording permission (Performance Log Users)" };
        let mut log = state.log.lock().unwrap();
        let id = log
            .apply(&WinActions::new(), Source::App, title, Setting::PerfLogUsersMember { member: enable }, unix_now())
            .map_err(|e| e.to_string())?;
        log.get(id).cloned().ok_or_else(|| "change not found".to_string())
    })
    .await?
}

#[tauri::command]
pub fn list_sessions() -> Vec<SessionSummary> {
    record::list(&paths::sessions_dir())
}

/// A recording plus the checks it informs (PCIe speed under load), worded by the engine.
#[derive(Serialize)]
pub struct SessionView {
    pub record: SessionRecord,
    pub checks: Vec<CheckResult>,
}

#[tauri::command]
pub async fn load_session(id: String) -> Result<SessionView, String> {
    blocking(move || {
        let record = record::load(&paths::sessions_dir(), &id).map_err(|e| format!("couldn't open that session: {e}"))?;
        let checks = gpu::pcie_under_load(&record.meta.pcie).into_iter().filter(|c| c.status != framedoctor_core::checks::Status::Ok).collect();
        Ok(SessionView { record, checks })
    })
    .await?
}

#[tauri::command]
pub fn take_notices(state: State<'_, AppState>) -> Vec<String> {
    std::mem::take(&mut *state.notices.lock().unwrap())
}
