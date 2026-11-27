//! Every change FrameDoctor makes, with before/after state and undo.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::setting::Setting;
use crate::store::{LoadResult, load_json_or_quarantine, save_json};
use crate::traits::{ActionError, SystemActions};

/// What caused a change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Source {
    Health { check: String },
    Session { game: String },
    App,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ChangeStatus {
    /// Logged, write not confirmed yet (a crash here leaves it pending).
    Pending,
    Applied,
    Undone,
    /// A session change put back automatically.
    Restored,
    Failed { error: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub id: u64,
    /// Unix seconds.
    pub time: i64,
    pub source: Source,
    pub title: String,
    pub before: Setting,
    pub after: Setting,
    pub status: ChangeStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum UndoOutcome {
    Undone,
    /// The setting was changed by someone else since; nothing was written.
    Conflict { current: Setting },
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ChangeLog {
    #[serde(skip)]
    path: PathBuf,
    next_id: u64,
    entries: Vec<Change>,
}

fn save_err(e: io::Error) -> ActionError {
    ActionError::Failed(format!("could not save the change log: {e}"))
}

impl ChangeLog {
    /// Loads the log from `path` (missing → empty; corrupt → quarantined and empty).
    pub fn load(path: &Path) -> LoadResult<ChangeLog> {
        let mut r: LoadResult<ChangeLog> = load_json_or_quarantine(path);
        r.value.path = path.to_path_buf();
        let max = r.value.entries.iter().map(|e| e.id).max().unwrap_or(0);
        r.value.next_id = r.value.next_id.max(max + 1).max(1);
        r
    }

    pub fn save(&self) -> io::Result<()> {
        save_json(&self.path, self)
    }

    pub fn get(&self, id: u64) -> Option<&Change> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn entries(&self) -> &[Change] {
        &self.entries
    }

    /// Records a change as `Pending` and saves the log, before anything is written.
    pub fn begin(&mut self, source: Source, title: &str, before: Setting, after: Setting, now: i64) -> io::Result<u64> {
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push(Change { id, time: now, source, title: title.to_string(), before, after, status: ChangeStatus::Pending });
        self.save()?;
        Ok(id)
    }

    /// Sets the status of an entry and saves.
    pub fn mark(&mut self, id: u64, status: ChangeStatus) -> io::Result<()> {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.status = status;
        }
        self.save()
    }

    /// Reads the current value, logs the change as pending, writes `after`, and logs the result.
    pub fn apply(
        &mut self,
        a: &dyn SystemActions,
        source: Source,
        title: &str,
        after: Setting,
        now: i64,
    ) -> Result<u64, ActionError> {
        let before = a.read(&after)?;
        let id = self.begin(source, title, before, after.clone(), now).map_err(save_err)?;
        match a.write(&after) {
            Ok(()) => {
                self.mark(id, ChangeStatus::Applied).map_err(save_err)?;
                Ok(id)
            }
            Err(e) => {
                self.mark(id, ChangeStatus::Failed { error: e.to_string() }).map_err(save_err)?;
                Err(e)
            }
        }
    }

    /// Puts the `before` value back. If the setting no longer equals `after`, reports a
    /// conflict and writes nothing, unless `force` is set.
    pub fn undo(&mut self, a: &dyn SystemActions, id: u64, force: bool) -> Result<UndoOutcome, ActionError> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| ActionError::Failed(format!("no change with id {id}")))?;
        if entry.status != ChangeStatus::Applied {
            return Err(ActionError::Failed("only applied changes can be undone".into()));
        }
        let (before, after) = (entry.before.clone(), entry.after.clone());
        let current = a.read(&after)?;
        if current != after && !force {
            return Ok(UndoOutcome::Conflict { current });
        }
        a.write(&before)?;
        self.mark(id, ChangeStatus::Undone).map_err(save_err)?;
        Ok(UndoOutcome::Undone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Hive;
    use crate::testutil::FakeActions;

    fn gm(data: Option<u32>) -> Setting {
        Setting::RegDword {
            hive: Hive::CurrentUser,
            key: r"Software\Microsoft\GameBar".into(),
            value: "AutoGameModeEnabled".into(),
            data,
        }
    }

    fn src() -> Source {
        Source::Health { check: "game_mode".into() }
    }

    fn data_of(s: &Setting) -> Option<u32> {
        match s {
            Setting::RegDword { data, .. } => *data,
            _ => panic!("not a dword"),
        }
    }

    #[test]
    fn apply_records_before_and_after() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("changes.json");
        let fake = FakeActions::with(vec![gm(Some(0))]);
        let mut log = ChangeLog::load(&path).value;
        let id = log.apply(&fake, src(), "Turn on Game Mode", gm(Some(1)), 100).unwrap();
        let e = log.entries().iter().find(|e| e.id == id).unwrap();
        assert_eq!(data_of(&e.before), Some(0));
        assert_eq!(data_of(&e.after), Some(1));
        assert_eq!(e.status, ChangeStatus::Applied);
        assert_eq!(data_of(&fake.get(&gm(None))), Some(1));
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert!(on_disk.contains("Turn on Game Mode"));
    }

    #[test]
    fn apply_failure_is_logged() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakeActions::with(vec![gm(Some(0))]);
        *fake.fail_on.borrow_mut() = Some(gm(Some(1)));
        let mut log = ChangeLog::load(&dir.path().join("changes.json")).value;
        assert!(log.apply(&fake, src(), "t", gm(Some(1)), 1).is_err());
        assert!(matches!(log.entries()[0].status, ChangeStatus::Failed { .. }));
    }

    #[test]
    fn undo_restores_before() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakeActions::with(vec![gm(Some(0))]);
        let mut log = ChangeLog::load(&dir.path().join("changes.json")).value;
        let id = log.apply(&fake, src(), "t", gm(Some(1)), 1).unwrap();
        assert_eq!(log.undo(&fake, id, false).unwrap(), UndoOutcome::Undone);
        assert_eq!(data_of(&fake.get(&gm(None))), Some(0));
        assert_eq!(log.entries()[0].status, ChangeStatus::Undone);
    }

    #[test]
    fn undo_conflict_when_changed_since() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakeActions::with(vec![gm(Some(0))]);
        let mut log = ChangeLog::load(&dir.path().join("changes.json")).value;
        let id = log.apply(&fake, src(), "t", gm(Some(1)), 1).unwrap();
        fake.set(gm(Some(5)));
        match log.undo(&fake, id, false).unwrap() {
            UndoOutcome::Conflict { current } => assert_eq!(data_of(&current), Some(5)),
            other => panic!("expected conflict, got {other:?}"),
        }
        assert_eq!(data_of(&fake.get(&gm(None))), Some(5));
        assert_eq!(log.undo(&fake, id, true).unwrap(), UndoOutcome::Undone);
        assert_eq!(data_of(&fake.get(&gm(None))), Some(0));
    }

    #[test]
    fn undo_twice_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakeActions::with(vec![gm(Some(0))]);
        let mut log = ChangeLog::load(&dir.path().join("changes.json")).value;
        let id = log.apply(&fake, src(), "t", gm(Some(1)), 1).unwrap();
        log.undo(&fake, id, false).unwrap();
        assert!(log.undo(&fake, id, false).is_err());
        assert!(log.undo(&fake, 999, false).is_err());
    }

    #[test]
    fn pending_entry_survives_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("changes.json");
        let mut log = ChangeLog::load(&path).value;
        let id = log.begin(src(), "t", gm(Some(0)), gm(Some(1)), 1).unwrap();
        drop(log); // crash before the write happens
        let log = ChangeLog::load(&path).value;
        let e = log.entries().iter().find(|e| e.id == id).unwrap();
        assert_eq!(e.status, ChangeStatus::Pending);
        let mut log = log;
        let id2 = log.begin(src(), "t2", gm(Some(1)), gm(Some(2)), 2).unwrap();
        assert_ne!(id, id2, "ids stay unique after reload");
    }
}
