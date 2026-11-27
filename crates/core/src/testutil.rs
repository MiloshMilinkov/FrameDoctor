//! Test doubles shared by core tests.

use std::cell::RefCell;

use crate::setting::Setting;
use crate::traits::{ActionError, SystemActions};

/// In-memory system state. `read` returns the stored setting with the same target,
/// or that target in its "absent" form; `write` replaces it.
#[derive(Default)]
pub struct FakeActions {
    pub state: RefCell<Vec<Setting>>,
    /// Every successful write, in order.
    pub writes: RefCell<Vec<Setting>>,
    /// Writes equal to this setting fail.
    pub fail_on: RefCell<Option<Setting>>,
}

impl FakeActions {
    pub fn with(state: Vec<Setting>) -> Self {
        FakeActions { state: RefCell::new(state), ..Default::default() }
    }

    pub fn set(&self, s: Setting) {
        let mut state = self.state.borrow_mut();
        state.retain(|x| !x.same_target(&s));
        state.push(s);
    }

    pub fn get(&self, target: &Setting) -> Setting {
        self.read(target).unwrap()
    }
}

fn absent(target: &Setting) -> Setting {
    let mut s = target.clone();
    match &mut s {
        Setting::RegDword { data, .. } => *data = None,
        Setting::RegString { data, .. } => *data = None,
        Setting::AppRunning { running, .. } => *running = false,
        Setting::PerfLogUsersMember { member } => *member = false,
        Setting::DisplayMode { .. } | Setting::PowerScheme { .. } => {}
    }
    s
}

impl SystemActions for FakeActions {
    fn read(&self, target: &Setting) -> Result<Setting, ActionError> {
        let state = self.state.borrow();
        Ok(state.iter().find(|s| s.same_target(target)).cloned().unwrap_or_else(|| absent(target)))
    }

    fn write(&self, s: &Setting) -> Result<(), ActionError> {
        if self.fail_on.borrow().as_ref() == Some(s) {
            return Err(ActionError::Failed("fake failure".into()));
        }
        self.set(s.clone());
        self.writes.borrow_mut().push(s.clone());
        Ok(())
    }
}
