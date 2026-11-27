//! Shared app state. Locks are held briefly and never across a blocking system call
//! that waits on another lock.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use framedoctor_core::changelog::ChangeLog;
use framedoctor_core::checks::CheckResult;
use framedoctor_core::journal::Journal;
use framedoctor_core::library::Library;
use framedoctor_core::library::detect::GameRef;
use framedoctor_core::session::Settings;
use framedoctor_core::store::{load_json_or_quarantine, save_json};
use framedoctor_winsys::foreground::ForegroundWatcher;
use framedoctor_winsys::paths;
use framedoctor_winsys::recorder::Recorder;

pub struct ActiveSession {
    pub game: GameRef,
    pub pid: u32,
    pub started_unix: i64,
    pub journal: Journal,
    pub notes: Vec<String>,
}

pub struct AppState {
    pub settings: Mutex<Settings>,
    pub log: Mutex<ChangeLog>,
    pub health: Mutex<Vec<CheckResult>>,
    pub session: Mutex<Option<ActiveSession>>,
    pub recording: Mutex<Option<Recorder>>,
    pub notices: Mutex<Vec<String>>,
    pub watcher: Mutex<Option<ForegroundWatcher>>,
    /// Discovered libraries and when they were read.
    pub libraries: Mutex<Option<(Instant, Vec<Library>)>>,
    /// Foreground decisions per (pid, start time): the game, or None for "not a game".
    pub seen: Mutex<HashMap<(u32, u64), Option<GameRef>>>,
    /// The most recent game that took the foreground (for "Record the running game").
    pub last_game: Mutex<Option<GameRef>>,
    /// Held while a session is being started, so two focus events can't start two.
    pub starting: Mutex<()>,
}

impl AppState {
    pub fn load() -> AppState {
        let mut notices = Vec::new();
        let settings = load_json_or_quarantine::<Settings>(&paths::settings_file());
        if let Some(q) = settings.quarantined {
            notices.push(format!("Your FrameDoctor settings couldn't be read and were reset. The old file was kept as {}.", q.display()));
        }
        let log = ChangeLog::load(&paths::changes_file());
        if let Some(q) = log.quarantined {
            notices.push(format!("The change history couldn't be read and was started fresh. The old file was kept as {}.", q.display()));
        }
        let mut settings = settings.value;
        settings.user_paths = long_paths(settings.user_paths);
        AppState {
            settings: Mutex::new(settings),
            log: Mutex::new(log.value),
            health: Mutex::new(Vec::new()),
            session: Mutex::new(None),
            recording: Mutex::new(None),
            notices: Mutex::new(notices),
            watcher: Mutex::new(None),
            libraries: Mutex::new(None),
            seen: Mutex::new(HashMap::new()),
            starting: Mutex::new(()),
            last_game: Mutex::new(None),
        }
    }

    pub fn save_settings(&self, s: &Settings) -> Result<(), String> {
        save_json(&paths::settings_file(), s).map_err(|e| format!("couldn't save settings: {e}"))
    }

    pub fn notice(&self, msg: impl Into<String>) {
        if let Ok(mut n) = self.notices.lock() {
            n.push(msg.into());
        }
    }

    pub fn user_paths(&self) -> Vec<PathBuf> {
        self.settings.lock().map(|s| s.user_paths.clone()).unwrap_or_default()
    }
}

/// User game folders/exes in their long form. An 8.3 short path (`C:\Users\OPTIMU~1\...`)
/// would never match the long paths Windows reports for processes, so paths are stored long.
pub fn long_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.into_iter().map(|p| std::fs::canonicalize(&p).map(|c| framedoctor_core::path::clean(&c)).unwrap_or(p)).collect()
}
