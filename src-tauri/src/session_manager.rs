//! Session Mode: watches the foreground window, starts a session when a game takes focus,
//! and restores everything when the game exits. Also restores after a crash on startup.

use std::path::Path;
use std::time::{Duration, Instant};

use framedoctor_core::journal::{self, Journal, JournalGame, Recovery};
use framedoctor_core::library::Library;
use framedoctor_core::library::detect::{self, GameRef};
use framedoctor_core::model::KnownGame;
use framedoctor_core::path::norm;
use framedoctor_core::session;
use framedoctor_winsys::actions::WinActions;
use framedoctor_winsys::foreground::{ForegroundWatcher, foreground_pid};
use framedoctor_winsys::recorder::{RecordError, Recorder};
use framedoctor_winsys::{elevate, libraries, paths, power, process};
use tauri::{AppHandle, Emitter, Manager};

use framedoctor_core::clock::unix_now;

use crate::state::{ActiveSession, AppState};
use crate::tray;

const LIBRARY_TTL: Duration = Duration::from_secs(600);
const HANDOFF_GRACE: Duration = Duration::from_secs(3);

/// Startup: restore or resume a session left by a crash, then start watching the foreground.
pub fn start(app: &AppHandle) {
    let state = app.state::<AppState>();
    let actions = WinActions::new();
    let recovery = {
        let mut log = state.log.lock().unwrap();
        journal::recover(&paths::journal_file(), &actions, &mut log, &process::is_running)
    };
    match recovery {
        Recovery::None => {}
        Recovery::Resume(j) => resume(app, j),
        Recovery::Restored(report) => {
            let mut msg = "FrameDoctor stopped during a game session, so it put your settings back".to_string();
            if !report.restored.is_empty() {
                msg.push_str(&format!(": {}.", report.restored.join("; ")));
            } else {
                msg.push('.');
            }
            for (what, err) in &report.failed {
                msg.push_str(&format!(" Couldn't undo \"{what}\": {err}."));
            }
            state.notice(msg);
        }
        Recovery::Corrupt(p) => state.notice(format!(
            "The session journal couldn't be read, so FrameDoctor couldn't check what to put back. It was kept as {}. Check your power plan and background apps.",
            p.display()
        )),
    }
    let handle = app.clone();
    let watcher = ForegroundWatcher::start(Box::new(move |pid| on_foreground(&handle, pid)));
    *state.watcher.lock().unwrap() = Some(watcher);
    if let Some(pid) = foreground_pid() {
        let handle = app.clone();
        std::thread::spawn(move || on_foreground(&handle, pid));
    }
}

/// Libraries, re-read at most every 10 minutes (or after `invalidate_libraries`).
pub fn libraries(app: &AppHandle) -> Vec<Library> {
    let state = app.state::<AppState>();
    if let Some((at, libs)) = state.libraries.lock().unwrap().as_ref()
        && at.elapsed() < LIBRARY_TTL
    {
        return libs.clone();
    }
    let libs = libraries::discover(&state.user_paths());
    *state.libraries.lock().unwrap() = Some((Instant::now(), libs.clone()));
    libs
}

pub fn invalidate_libraries(app: &AppHandle) {
    let state = app.state::<AppState>();
    *state.libraries.lock().unwrap() = None;
    state.seen.lock().unwrap().clear();
}

/// Runs on the watcher thread for every focus change. A cached decision is used directly;
/// anything that reads the disk (libraries, exe paths) runs on its own thread so the hook
/// thread never blocks.
fn on_foreground(app: &AppHandle, pid: u32) {
    // While a session runs, the UI shows whether the game has focus.
    if app.state::<AppState>().session.lock().unwrap().is_some() {
        let _ = app.emit("session-changed", ());
    }
    let Some(start) = process::start_time(pid) else { return };
    let cached = app.state::<AppState>().seen.lock().unwrap().get(&(pid, start)).cloned();
    match cached {
        Some(None) => {}
        Some(Some(game)) => game_in_focus(app, pid, start, game),
        None => {
            let handle = app.clone();
            std::thread::spawn(move || {
                let state = handle.state::<AppState>();
                let game = process::exe_path(pid).and_then(|exe| detect::game_for_exe(&exe, &libraries(&handle), &state.user_paths()));
                {
                    let mut seen = state.seen.lock().unwrap();
                    if seen.len() > 512 {
                        seen.clear();
                    }
                    seen.insert((pid, start), game.clone());
                }
                if let Some(game) = game {
                    game_in_focus(&handle, pid, start, game);
                }
            });
        }
    }
}

fn game_in_focus(app: &AppHandle, pid: u32, start: u64, game: GameRef) {
    let state = app.state::<AppState>();
    *state.last_game.lock().unwrap() = Some(game.clone());
    if state.session.lock().unwrap().is_some() {
        return;
    }
    let handle = app.clone();
    std::thread::spawn(move || start_session(&handle, pid, start, game));
}

fn remember_game(state: &AppState, game: &GameRef) {
    let mut s = state.settings.lock().unwrap();
    if !s.known_games.iter().any(|k| norm(&k.exe) == norm(&game.exe)) {
        s.known_games.push(KnownGame { name: game.name.clone(), exe: game.exe.clone(), install_dir: game.install_dir.clone() });
        let snapshot = s.clone();
        drop(s);
        let _ = state.save_settings(&snapshot);
    }
}

fn start_session(app: &AppHandle, pid: u32, start_time: u64, game: GameRef) {
    let state = app.state::<AppState>();
    remember_game(&state, &game);
    let profile = {
        let s = state.settings.lock().unwrap();
        session::profile_for(&s, &game)
    };
    let Some(profile) = profile else { return };
    // One start at a time: a second focus event waits here, then sees the session and stops.
    let _starting = state.starting.lock().unwrap();
    if state.session.lock().unwrap().is_some() {
        return;
    }
    let (active, schemes) = power::schemes().unwrap_or_default();
    let running = process::running_apps();
    let plan = session::plan(&profile, &game, &active, &schemes, &running);
    let jgame = JournalGame { pid, start_time, name: game.name.clone(), exe: game.exe.clone(), install_dir: game.install_dir.clone() };
    let mut journal = match Journal::begin(&paths::journal_file(), jgame) {
        Ok(j) => j,
        Err(e) => {
            state.notice(format!("Session Mode couldn't start for {}: {e}", game.name));
            return;
        }
    };
    let actions = WinActions::new();
    let mut notes = plan.notes.clone();
    for setting in plan.settings {
        let mut log = state.log.lock().unwrap();
        if let Err(e) = journal.apply(&actions, &mut log, setting, unix_now()) {
            notes.push(e.to_string());
        }
    }
    {
        let mut session = state.session.lock().unwrap();
        if session.is_some() {
            // Lost a race with another start: put this one back.
            drop(session);
            let mut log = state.log.lock().unwrap();
            journal.restore(&actions, &mut log);
            return;
        }
        *session = Some(ActiveSession { game: game.clone(), pid, started_unix: unix_now(), journal, notes });
    }
    tray::set_session(app, Some(&game.name));
    let _ = app.emit("session-changed", ());
    if profile.record {
        if elevate::perflog_active() {
            if let Err(e) = start_recording(app, pid, &game, false) {
                state.notice(format!("Couldn't record {}: {e}", game.name));
            }
        } else {
            state.notice(format!(
                "{} wasn't recorded: recording during Session Mode needs \"Allow recording\" on the Stutter Detective page (so no admin prompt pops up over your game).",
                game.name
            ));
            let _ = app.emit("notice", ());
        }
    }
    let handle = app.clone();
    std::thread::spawn(move || wait_for_game_end(&handle, pid, game));
}

fn resume(app: &AppHandle, journal: Journal) {
    let state = app.state::<AppState>();
    let g = &journal.game;
    let game = GameRef { name: g.name.clone(), install_dir: g.install_dir.clone(), exe: g.exe.clone(), launcher: framedoctor_core::library::Launcher::User };
    let pid = g.pid;
    *state.session.lock().unwrap() = Some(ActiveSession { game: game.clone(), pid, started_unix: unix_now(), journal, notes: Vec::new() });
    tray::set_session(app, Some(&game.name));
    let handle = app.clone();
    std::thread::spawn(move || wait_for_game_end(&handle, pid, game));
}

/// Another running process from the same install folder (launcher → game handoff, restarts).
fn same_game_process(game: &GameRef, except: u32) -> Option<u32> {
    process::snapshot()
        .into_iter()
        .filter(|p| p.pid != except && p.pid > 4 && !detect::is_helper_exe(&p.name))
        .find(|p| process::exe_path(p.pid).is_some_and(|exe| detect::same_game(game, &exe)))
        .map(|p| p.pid)
}

fn wait_for_game_end(app: &AppHandle, mut pid: u32, game: GameRef) {
    loop {
        let _ = process::wait_exit(pid);
        std::thread::sleep(HANDOFF_GRACE);
        let state = app.state::<AppState>();
        let still_ours = state.session.lock().unwrap().as_ref().is_some_and(|s| s.pid == pid);
        if !still_ours {
            return; // ended manually meanwhile
        }
        match same_game_process(&game, pid) {
            Some(next) => {
                let previous = pid;
                pid = next;
                {
                    let mut session = state.session.lock().unwrap();
                    if let Some(s) = session.as_mut() {
                        s.pid = next;
                        s.journal.game.pid = next;
                        s.journal.game.start_time = process::start_time(next).unwrap_or(0);
                        let _ = s.journal.save();
                    }
                }
                // A recording that started on the launcher follows the game it handed off to.
                let old_recording = {
                    let mut rec = state.recording.lock().unwrap();
                    if rec.as_ref().is_some_and(|r| r.pid() == previous) { rec.take() } else { None }
                };
                if let Some(r) = old_recording {
                    let _ = r.stop();
                    if let Err(e) = start_recording(app, next, &game, false) {
                        state.notice(format!("Couldn't keep recording {} after its launcher: {e}", game.name));
                    }
                }
            }
            None => break,
        }
    }
    end_session(app);
}

/// Restores the active session now (game exit, tray "End session now", or the UI).
pub fn end_session(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(active) = state.session.lock().unwrap().take() else { return };
    let recording_pid = state.recording.lock().unwrap().as_ref().map(|r| r.pid());
    if recording_pid == Some(active.pid) {
        finish_recording(app);
    }
    let actions = WinActions::new();
    let report = {
        let mut log = state.log.lock().unwrap();
        active.journal.restore(&actions, &mut log)
    };
    for (what, err) in &report.failed {
        state.notice(format!("Couldn't undo \"{what}\" after {}: {err}. FrameDoctor will try again next time it starts.", active.game.name));
    }
    tray::set_session(app, None);
    let _ = app.emit("session-changed", ());
}

/// Starts a recording of `pid` and stops it automatically when the game exits.
pub fn start_recording(app: &AppHandle, pid: u32, game: &GameRef, elevated: bool) -> Result<(), RecordError> {
    let state = app.state::<AppState>();
    if state.recording.lock().unwrap().is_some() {
        return Err(RecordError::Other("A recording is already running.".into()));
    }
    let recorder = Recorder::start(&paths::sessions_dir(), pid, &game.name, &game.exe, elevated)?;
    *state.recording.lock().unwrap() = Some(recorder);
    let _ = app.emit("recording-changed", ());
    let handle = app.clone();
    std::thread::spawn(move || {
        let _ = process::wait_exit(pid);
        let still = handle.state::<AppState>().recording.lock().unwrap().as_ref().is_some_and(|r| r.pid() == pid);
        if still {
            finish_recording(&handle);
        }
    });
    Ok(())
}

/// Stops the current recording (if any), saves it and tells the UI.
pub fn finish_recording(app: &AppHandle) -> Option<Result<framedoctor_core::record::SessionSummary, RecordError>> {
    let state = app.state::<AppState>();
    let recorder = state.recording.lock().unwrap().take()?;
    let game = recorder.game().to_string();
    let result = recorder.stop();
    match &result {
        Ok(summary) => {
            let _ = app.emit("session-recorded", summary.clone());
        }
        Err(e) => state.notice(format!("The recording of {game} wasn't saved: {e}")),
    }
    let _ = app.emit("recording-changed", ());
    Some(result)
}

/// The game to record: the active session's, else the last game that had focus, if still running.
pub fn current_game(app: &AppHandle) -> Option<(u32, GameRef)> {
    let state = app.state::<AppState>();
    if let Some(s) = state.session.lock().unwrap().as_ref() {
        return Some((s.pid, s.game.clone()));
    }
    let game = state.last_game.lock().unwrap().clone()?;
    let pid = *process::pids_for_exe(Path::new(&game.exe)).first()?;
    Some((pid, game))
}
