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

use crate::library::Library;
use crate::model::{DisplayInfo, GpuAdapter, Hive, MediaType, MemoryModule, PcieLink, PowerScheme, Ymd};
use crate::traits::{ProbeError, SystemProbe};

/// Canned probe data. Method names listed in `fail` return a `ProbeError`.
#[derive(Default)]
pub struct FakeProbe {
    pub displays: Vec<DisplayInfo>,
    pub active_scheme: String,
    pub schemes: Vec<PowerScheme>,
    pub dwords: Vec<(Hive, String, String, u32)>,
    pub strings: Vec<(Hive, String, String, String)>,
    pub memory: Vec<MemoryModule>,
    pub gpus: Vec<GpuAdapter>,
    pub pcie: Vec<PcieLink>,
    pub libraries: Vec<Library>,
    pub media: Vec<(char, MediaType)>,
    pub today: Option<Ymd>,
    pub fail: Vec<&'static str>,
}

impl FakeProbe {
    fn gate(&self, name: &str) -> Result<(), ProbeError> {
        if self.fail.contains(&name) {
            Err(ProbeError(format!("fake {name} failure")))
        } else {
            Ok(())
        }
    }
}

impl SystemProbe for FakeProbe {
    fn displays(&self) -> Result<Vec<DisplayInfo>, ProbeError> {
        self.gate("displays")?;
        Ok(self.displays.clone())
    }

    fn power_schemes(&self) -> Result<(String, Vec<PowerScheme>), ProbeError> {
        self.gate("power_schemes")?;
        Ok((self.active_scheme.clone(), self.schemes.clone()))
    }

    fn reg_dword(&self, hive: Hive, key: &str, value: &str) -> Result<Option<u32>, ProbeError> {
        self.gate("reg_dword")?;
        Ok(self.dwords.iter().find(|d| d.0 == hive && d.1 == key && d.2 == value).map(|d| d.3))
    }

    fn reg_string(&self, hive: Hive, key: &str, value: &str) -> Result<Option<String>, ProbeError> {
        self.gate("reg_string")?;
        Ok(self.strings.iter().find(|d| d.0 == hive && d.1 == key && d.2 == value).map(|d| d.3.clone()))
    }

    fn memory_modules(&self) -> Result<Vec<MemoryModule>, ProbeError> {
        self.gate("memory_modules")?;
        Ok(self.memory.clone())
    }

    fn gpus(&self) -> Result<Vec<GpuAdapter>, ProbeError> {
        self.gate("gpus")?;
        Ok(self.gpus.clone())
    }

    fn pcie_links(&self) -> Result<Vec<PcieLink>, ProbeError> {
        self.gate("pcie_links")?;
        Ok(self.pcie.clone())
    }

    fn reg_string_values(&self, hive: Hive, key: &str) -> Result<Vec<(String, String)>, ProbeError> {
        self.gate("reg_string_values")?;
        Ok(self.strings.iter().filter(|d| d.0 == hive && d.1 == key).map(|d| (d.2.clone(), d.3.clone())).collect())
    }

    fn libraries(&self) -> Result<Vec<Library>, ProbeError> {
        self.gate("libraries")?;
        Ok(self.libraries.clone())
    }

    fn drive_media(&self, letter: char) -> Result<MediaType, ProbeError> {
        self.gate("drive_media")?;
        Ok(self.media.iter().find(|m| m.0 == letter).map(|m| m.1).unwrap_or(MediaType::Unspecified))
    }

    fn today(&self) -> Ymd {
        self.today.unwrap_or(Ymd { y: 2026, m: 11, d: 27 })
    }
}
