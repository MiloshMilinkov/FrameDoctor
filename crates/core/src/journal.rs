//! Crash-safe session journal: every session change is written down before it happens,
//! so a crash, kill or reboot still restores it on the next launch.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::changelog::{ChangeLog, ChangeStatus, Source};
use crate::setting::Setting;
use crate::store::{quarantine, save_json};
use crate::traits::{ActionError, SystemActions};

/// The game a session belongs to. `pid` + `start_time` identify the exact process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalGame {
    pub pid: u32,
    pub start_time: u64,
    pub name: String,
    pub exe: PathBuf,
    pub install_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryState {
    /// Written down; the change may or may not have happened.
    Pending,
    Applied,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub change_id: u64,
    pub title: String,
    pub before: Setting,
    pub after: Setting,
    pub state: EntryState,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Journal {
    #[serde(skip)]
    path: PathBuf,
    pub game: JournalGame,
    pub entries: Vec<JournalEntry>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct RestoreReport {
    pub restored: Vec<String>,
    /// (title, error)
    pub failed: Vec<(String, String)>,
}

#[derive(Debug)]
pub enum Recovery {
    /// No journal: nothing to do.
    None,
    /// The game is still running: keep the session.
    Resume(Journal),
    /// FrameDoctor stopped mid-session and the game is gone: everything was put back.
    Restored(RestoreReport),
    /// The journal couldn't be read; it was moved aside to this path.
    Corrupt(PathBuf),
}

/// Words for a change, shown in the change log.
pub fn title_of(after: &Setting) -> String {
    match after {
        Setting::PowerScheme { .. } => "Raise the power plan for the game".into(),
        Setting::AppRunning { exe, running: false, .. } => {
            format!("Close {} during the game", exe.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())
        }
        Setting::AppRunning { exe, .. } => format!("Start {}", exe.to_string_lossy()),
        other => format!("{other:?}"),
    }
}

fn save_err(e: io::Error) -> ActionError {
    ActionError::Failed(format!("could not save the session journal: {e}"))
}

impl Journal {
    /// Starts a session journal and writes it to disk.
    pub fn begin(path: &Path, game: JournalGame) -> io::Result<Journal> {
        let j = Journal { path: path.to_path_buf(), game, entries: Vec::new() };
        j.save()?;
        Ok(j)
    }

    pub fn save(&self) -> io::Result<()> {
        save_json(&self.path, self)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes the change down (journal + change log) before making it. A setting already
    /// in place is skipped. On a failed write the entry stays `Pending`; restore checks it.
    pub fn apply(&mut self, a: &dyn SystemActions, log: &mut ChangeLog, after: Setting, now: i64) -> Result<(), ActionError> {
        let before = a.read(&after)?;
        if before == after {
            return Ok(());
        }
        let title = title_of(&after);
        let source = Source::Session { game: self.game.name.clone() };
        let id = log.begin(source, &title, before.clone(), after.clone(), now).map_err(save_err)?;
        self.entries.push(JournalEntry { change_id: id, title, before, after: after.clone(), state: EntryState::Pending });
        self.save().map_err(save_err)?;
        match a.write(&after) {
            Ok(()) => {
                if let Some(e) = self.entries.last_mut() {
                    e.state = EntryState::Applied;
                }
                self.save().map_err(save_err)?;
                log.mark(id, ChangeStatus::Applied).map_err(save_err)?;
                Ok(())
            }
            Err(e) => {
                let _ = log.mark(id, ChangeStatus::Failed { error: e.to_string() });
                Err(e)
            }
        }
    }

    /// Puts every entry back, newest first. Entries already back in their `before` state are
    /// not written again. The journal file is deleted only when nothing failed; otherwise it
    /// keeps just the failed entries for the next launch.
    pub fn restore(mut self, a: &dyn SystemActions, log: &mut ChangeLog) -> RestoreReport {
        let mut report = RestoreReport::default();
        let mut left = Vec::new();
        for entry in self.entries.drain(..).rev() {
            let result = a.read(&entry.before).and_then(|current| if current == entry.before { Ok(()) } else { a.write(&entry.before) });
            match result {
                Ok(()) => {
                    let _ = log.mark(entry.change_id, ChangeStatus::Restored);
                    report.restored.push(entry.title.clone());
                }
                Err(e) => {
                    report.failed.push((entry.title.clone(), e.to_string()));
                    left.push(entry);
                }
            }
        }
        if left.is_empty() {
            let _ = fs::remove_file(&self.path);
        } else {
            left.reverse();
            self.entries = left;
            let _ = self.save();
        }
        report
    }
}

/// Run on every launch. Resumes a session whose game still runs, restores one whose
/// game is gone, and moves an unreadable journal aside.
pub fn recover(path: &Path, a: &dyn SystemActions, log: &mut ChangeLog, is_running: &dyn Fn(u32, u64) -> bool) -> Recovery {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Recovery::None,
        Err(_) => return quarantine(path).map(Recovery::Corrupt).unwrap_or(Recovery::None),
    };
    let mut journal: Journal = match serde_json::from_slice(&bytes) {
        Ok(j) => j,
        Err(_) => return quarantine(path).map(Recovery::Corrupt).unwrap_or(Recovery::None),
    };
    journal.path = path.to_path_buf();
    if is_running(journal.game.pid, journal.game.start_time) {
        Recovery::Resume(journal)
    } else {
        Recovery::Restored(journal.restore(a, log))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changelog::{ChangeLog, ChangeStatus};
    use crate::checks::power::{BALANCED, HIGH_PERFORMANCE};
    use crate::testutil::FakeActions;
    use std::path::PathBuf;

    fn power(guid: &str) -> Setting {
        Setting::PowerScheme { guid: guid.into() }
    }

    fn onedrive(running: bool) -> Setting {
        Setting::AppRunning { exe: PathBuf::from(r"C:\Apps\OneDrive.exe"), args: vec!["/background".into()], running }
    }

    fn game() -> JournalGame {
        JournalGame {
            pid: 4242,
            start_time: 99,
            name: "Wildlands".into(),
            exe: PathBuf::from(r"E:\SteamLibrary\steamapps\common\Wildlands\GRW.exe"),
            install_dir: PathBuf::from(r"E:\SteamLibrary\steamapps\common\Wildlands"),
        }
    }

    struct Env {
        _dir: tempfile::TempDir,
        journal: PathBuf,
        log: ChangeLog,
        fake: FakeActions,
    }

    fn env() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("journal.json");
        let log = ChangeLog::load(&dir.path().join("changes.json")).value;
        let fake = FakeActions::with(vec![power(BALANCED), onedrive(true)]);
        Env { _dir: dir, journal, log, fake }
    }

    #[test]
    fn apply_then_restore_reverse_order() {
        let mut e = env();
        let mut j = Journal::begin(&e.journal, game()).unwrap();
        j.apply(&e.fake, &mut e.log, power(HIGH_PERFORMANCE), 1).unwrap();
        j.apply(&e.fake, &mut e.log, onedrive(false), 2).unwrap();
        assert!(e.journal.exists());
        assert_eq!(e.fake.get(&power("")), power(HIGH_PERFORMANCE));
        e.fake.writes.borrow_mut().clear();

        let report = j.restore(&e.fake, &mut e.log);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.restored.len(), 2);
        assert_eq!(*e.fake.writes.borrow(), vec![onedrive(true), power(BALANCED)], "reverse order");
        assert!(!e.journal.exists());
        assert!(e.log.entries().iter().all(|c| c.status == ChangeStatus::Restored), "{:?}", e.log.entries());
    }

    #[test]
    fn apply_skips_settings_already_in_place() {
        let mut e = env();
        let mut j = Journal::begin(&e.journal, game()).unwrap();
        j.apply(&e.fake, &mut e.log, power(BALANCED), 1).unwrap();
        assert!(j.entries.is_empty());
        assert!(e.log.entries().is_empty());
    }

    #[test]
    fn crash_between_pending_and_applied() {
        let mut e = env();
        let mut j = Journal::begin(&e.journal, game()).unwrap();
        // The entry was logged as pending, then the app died before the write.
        let id = e.log.begin(crate::changelog::Source::Session { game: "Wildlands".into() }, "t", power(BALANCED), power(HIGH_PERFORMANCE), 1).unwrap();
        j.entries.push(JournalEntry { change_id: id, title: "t".into(), before: power(BALANCED), after: power(HIGH_PERFORMANCE), state: EntryState::Pending });
        j.save().unwrap();
        drop(j);

        match recover(&e.journal, &e.fake, &mut e.log, &|_, _| false) {
            Recovery::Restored(r) => assert!(r.failed.is_empty()),
            other => panic!("expected Restored, got {other:?}"),
        }
        assert!(e.fake.writes.borrow().is_empty(), "state already equals before, nothing to write");
        assert!(!e.journal.exists());
    }

    #[test]
    fn recover_resumes_when_game_still_running() {
        let mut e = env();
        let mut j = Journal::begin(&e.journal, game()).unwrap();
        j.apply(&e.fake, &mut e.log, power(HIGH_PERFORMANCE), 1).unwrap();
        drop(j);
        match recover(&e.journal, &e.fake, &mut e.log, &|pid, start| pid == 4242 && start == 99) {
            Recovery::Resume(j) => assert_eq!(j.game, game()),
            other => panic!("expected Resume, got {other:?}"),
        }
        assert!(e.journal.exists());
    }

    #[test]
    fn recover_after_reboot_reopens_app_once() {
        let mut e = env();
        let mut j = Journal::begin(&e.journal, game()).unwrap();
        j.apply(&e.fake, &mut e.log, onedrive(false), 1).unwrap();
        drop(j);
        // After a reboot OneDrive started on its own.
        e.fake.set(onedrive(true));
        e.fake.writes.borrow_mut().clear();
        assert!(matches!(recover(&e.journal, &e.fake, &mut e.log, &|_, _| false), Recovery::Restored(_)));
        assert!(e.fake.writes.borrow().is_empty(), "no second launch");
    }

    #[test]
    fn corrupt_journal_quarantined() {
        let mut e = env();
        std::fs::write(&e.journal, b"{\"game\": ").unwrap();
        match recover(&e.journal, &e.fake, &mut e.log, &|_, _| false) {
            Recovery::Corrupt(p) => assert!(p.to_string_lossy().ends_with("journal.json.corrupt")),
            other => panic!("expected Corrupt, got {other:?}"),
        }
        assert!(!e.journal.exists());
        assert!(matches!(recover(&e.journal, &e.fake, &mut e.log, &|_, _| false), Recovery::None));
    }

    #[test]
    fn restore_after_partial_apply() {
        let mut e = env();
        *e.fake.fail_on.borrow_mut() = Some(onedrive(false));
        let mut j = Journal::begin(&e.journal, game()).unwrap();
        j.apply(&e.fake, &mut e.log, power(HIGH_PERFORMANCE), 1).unwrap();
        assert!(j.apply(&e.fake, &mut e.log, onedrive(false), 2).is_err());
        let report = j.restore(&e.fake, &mut e.log);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(e.fake.get(&power("")), power(BALANCED));
        assert_eq!(e.fake.get(&onedrive(true)), onedrive(true));
        assert!(!e.journal.exists());
    }

    #[test]
    fn restore_failure_keeps_journal() {
        let mut e = env();
        let mut j = Journal::begin(&e.journal, game()).unwrap();
        j.apply(&e.fake, &mut e.log, power(HIGH_PERFORMANCE), 1).unwrap();
        j.apply(&e.fake, &mut e.log, onedrive(false), 2).unwrap();
        *e.fake.fail_on.borrow_mut() = Some(power(BALANCED));
        let report = j.restore(&e.fake, &mut e.log);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.restored.len(), 1);
        assert!(e.journal.exists(), "kept for the next launch");
        let reloaded = recover(&e.journal, &e.fake, &mut e.log, &|_, _| true);
        match reloaded {
            Recovery::Resume(j) => assert_eq!(j.entries.len(), 1, "only the failed entry is left"),
            other => panic!("expected Resume, got {other:?}"),
        }
    }
}
