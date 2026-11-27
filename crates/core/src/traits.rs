//! The two seams between rules and the real system. Rules only see these traits,
//! so every rule is tested with fakes.

use std::fmt;

use crate::library::Library;
use crate::model::{DisplayInfo, GpuAdapter, Hive, MediaType, MemoryModule, PcieLink, PowerScheme, Ymd};
use crate::setting::Setting;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeError(pub String);

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProbeError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionError {
    Failed(String),
    /// The user declined the UAC prompt, or elevation is not possible.
    NeedsElevation,
    Unsupported(String),
}

impl fmt::Display for ActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActionError::Failed(s) => write!(f, "failed: {s}"),
            ActionError::NeedsElevation => f.write_str("needs administrator approval"),
            ActionError::Unsupported(s) => write!(f, "not supported: {s}"),
        }
    }
}

impl std::error::Error for ActionError {}

/// Reads and writes system state. Every change FrameDoctor makes goes through `write`.
pub trait SystemActions {
    /// Reads the current value of `target`'s target, as a `Setting` of the same kind.
    fn read(&self, target: &Setting) -> Result<Setting, ActionError>;
    /// Makes the system match `s`.
    fn write(&self, s: &Setting) -> Result<(), ActionError>;
}

/// Read-only system queries. Methods are added by the checks that need them.
pub trait SystemProbe {
    /// Every display device with its current mode and supported modes.
    fn displays(&self) -> Result<Vec<DisplayInfo>, ProbeError>;
    /// The active power scheme GUID and all schemes.
    fn power_schemes(&self) -> Result<(String, Vec<PowerScheme>), ProbeError>;
    /// A REG_DWORD value; `None` when the value does not exist.
    fn reg_dword(&self, hive: Hive, key: &str, value: &str) -> Result<Option<u32>, ProbeError>;
    /// A REG_SZ value; `None` when the value does not exist.
    fn reg_string(&self, hive: Hive, key: &str, value: &str) -> Result<Option<String>, ProbeError>;
    /// RAM modules from WMI `Win32_PhysicalMemory`.
    fn memory_modules(&self) -> Result<Vec<MemoryModule>, ProbeError>;
    /// GPU adapters (DXGI + D3D12 + WMI driver details).
    fn gpus(&self) -> Result<Vec<GpuAdapter>, ProbeError>;
    /// PCIe links of display-class PCI devices.
    fn pcie_links(&self) -> Result<Vec<PcieLink>, ProbeError>;
    /// Every REG_SZ value under a key, as (name, data).
    fn reg_string_values(&self, hive: Hive, key: &str) -> Result<Vec<(String, String)>, ProbeError>;
    /// Game libraries from every launcher plus the user's folders.
    fn libraries(&self) -> Result<Vec<Library>, ProbeError>;
    /// Media type of the physical disk behind a drive letter.
    fn drive_media(&self, letter: char) -> Result<MediaType, ProbeError>;
    /// Today's local date.
    fn today(&self) -> Ymd;
}
