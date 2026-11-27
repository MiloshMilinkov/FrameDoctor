//! `WinProbe`: the real `SystemProbe` for Windows.

use std::path::PathBuf;

use framedoctor_core::library::Library;
use framedoctor_core::model::{DisplayInfo, GpuAdapter, Hive, MediaType, MemoryModule, PcieLink, PowerScheme, Ymd};
use framedoctor_core::traits::{ProbeError, SystemProbe};
use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::{display, gpu, libraries, power, registry, storage, wmi};

/// Real system queries. `user_paths` are the user's own game folders/exes (from settings).
#[derive(Default)]
pub struct WinProbe {
    pub user_paths: Vec<PathBuf>,
    /// Query GPUs in a child process (the tray app sets this; see `gpu::adapters_out_of_process`).
    pub gpu_out_of_process: bool,
}

impl WinProbe {
    pub fn new() -> Self {
        WinProbe::default()
    }

    pub fn with_user_paths(user_paths: Vec<PathBuf>) -> Self {
        WinProbe { user_paths, gpu_out_of_process: false }
    }
}

impl SystemProbe for WinProbe {
    fn displays(&self) -> Result<Vec<DisplayInfo>, ProbeError> {
        display::displays()
    }

    fn power_schemes(&self) -> Result<(String, Vec<PowerScheme>), ProbeError> {
        power::schemes()
    }

    fn reg_dword(&self, hive: Hive, key: &str, value: &str) -> Result<Option<u32>, ProbeError> {
        registry::get_dword(hive, key, value)
    }

    fn reg_string(&self, hive: Hive, key: &str, value: &str) -> Result<Option<String>, ProbeError> {
        registry::get_string(hive, key, value)
    }

    fn memory_modules(&self) -> Result<Vec<MemoryModule>, ProbeError> {
        wmi::memory_modules()
    }

    fn gpus(&self) -> Result<Vec<GpuAdapter>, ProbeError> {
        if self.gpu_out_of_process { gpu::adapters_out_of_process() } else { gpu::adapters() }
    }

    fn pcie_links(&self) -> Result<Vec<PcieLink>, ProbeError> {
        gpu::pcie_links()
    }

    fn reg_string_values(&self, hive: Hive, key: &str) -> Result<Vec<(String, String)>, ProbeError> {
        registry::string_values(hive, key)
    }

    fn libraries(&self) -> Result<Vec<Library>, ProbeError> {
        Ok(libraries::discover(&self.user_paths))
    }

    fn drive_media(&self, letter: char) -> Result<MediaType, ProbeError> {
        storage::drive_media(letter)
    }

    fn today(&self) -> Ymd {
        // SAFETY: plain FFI call returning a struct.
        let t = unsafe { GetLocalTime() };
        Ymd { y: i32::from(t.wYear), m: u32::from(t.wMonth), d: u32::from(t.wDay) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads the real display configuration"]
    fn displays_has_active() {
        let d = WinProbe::new().displays().unwrap();
        assert!(d.iter().any(|d| d.active && d.current.frequency > 0), "{d:?}");
        assert!(d.iter().filter(|d| d.active).all(|d| d.modes.contains(&d.current)));
    }

    #[test]
    fn today_is_plausible() {
        let t = WinProbe::new().today();
        assert!(t.y >= 2024 && (1..=12).contains(&t.m) && (1..=31).contains(&t.d));
    }
}
