//! Plain data returned by system probes.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// One display mode as reported by `EnumDisplaySettingsEx`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub bits_per_pel: u32,
    pub frequency: u32,
    pub interlaced: bool,
}

/// A display device with its current mode and every mode it supports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayInfo {
    /// GDI device name, e.g. `\\.\DISPLAY1`.
    pub device: String,
    /// Monitor name for people.
    pub name: String,
    pub active: bool,
    pub current: DisplayMode,
    pub modes: Vec<DisplayMode>,
}

/// One RAM module from `Win32_PhysicalMemory`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryModule {
    pub manufacturer: String,
    pub part_number: String,
    /// `Speed`: rated speed in MT/s as the firmware reports it (often the JEDEC speed).
    pub speed: Option<u32>,
    /// `ConfiguredClockSpeed`: the speed it runs at now, in MT/s.
    pub configured_speed: Option<u32>,
    /// `SMBIOSMemoryType`: 26 = DDR4, 34 = DDR5.
    pub smbios_type: u32,
}

/// A GPU adapter from DXGI, with D3D12 and WMI details where available.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuAdapter {
    pub name: String,
    pub vendor_id: u32,
    pub luid: u64,
    pub dedicated_vram: u64,
    /// D3D12 `ARCHITECTURE1.UMA`: true for integrated GPUs.
    pub uma: Option<bool>,
    /// D3D12 `OPTIONS16.GPUUploadHeapSupported`: true when Resizable BAR is on.
    pub upload_heap: Option<bool>,
    pub driver_version: Option<String>,
    pub driver_date: Option<Ymd>,
    /// Hardware-accelerated GPU scheduling, as the driver reports it (WDDM 2.7 caps).
    #[serde(default)]
    pub hags_supported: Option<bool>,
    #[serde(default)]
    pub hags_enabled: Option<bool>,
}

/// PCIe link of a GPU; speeds are PCIe generations (1 = 2.5 GT/s ... 5 = 32 GT/s).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PcieLink {
    pub gpu: String,
    pub current_width: u32,
    pub max_width: u32,
    pub current_gen: u32,
    pub max_gen: u32,
}

/// `MSFT_PhysicalDisk.MediaType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaType {
    Hdd,
    Ssd,
    Scm,
    Unspecified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerScheme {
    pub guid: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hive {
    CurrentUser,
    LocalMachine,
}

/// A calendar date without time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ymd {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

impl Ymd {
    /// Days since 1970-01-01 (proleptic Gregorian calendar).
    pub fn days(&self) -> i64 {
        let m = i64::from(self.m);
        let d = i64::from(self.d);
        let y = i64::from(self.y) - i64::from(m <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }
}

/// A game whose exe FrameDoctor knows for sure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownGame {
    pub name: String,
    pub exe: PathBuf,
    pub install_dir: PathBuf,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ymd_days_epoch() {
        assert_eq!(Ymd { y: 1970, m: 1, d: 1 }.days(), 0);
        assert_eq!(Ymd { y: 2026, m: 11, d: 27 }.days(), 20784);
        assert_eq!(Ymd { y: 2000, m: 3, d: 1 }.days(), 11017);
    }
}
