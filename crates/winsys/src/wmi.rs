//! Thin WMI wrapper. Each call opens its own connection, so it works from any worker thread.

use framedoctor_core::model::{MemoryModule, Ymd};
use framedoctor_core::traits::ProbeError;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use wmi::WMIConnection;

/// Runs a WQL query in `namespace` (e.g. `ROOT\CIMV2`).
pub fn query<T: DeserializeOwned>(namespace: &str, wql: &str) -> Result<Vec<T>, ProbeError> {
    let con = WMIConnection::with_namespace_path(namespace).map_err(|e| ProbeError(format!("WMI connection to {namespace}: {e}")))?;
    con.raw_query(wql).map_err(|e| ProbeError(format!("WMI query failed ({wql}): {e}")))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PhysicalMemory {
    manufacturer: Option<String>,
    part_number: Option<String>,
    speed: Option<u32>,
    configured_clock_speed: Option<u32>,
    #[serde(rename = "SMBIOSMemoryType")]
    smbios_memory_type: Option<u32>,
}

pub fn memory_modules() -> Result<Vec<MemoryModule>, ProbeError> {
    let rows: Vec<PhysicalMemory> = query(
        r"ROOT\CIMV2",
        "SELECT Manufacturer, PartNumber, Speed, ConfiguredClockSpeed, SMBIOSMemoryType FROM Win32_PhysicalMemory",
    )?;
    Ok(rows
        .into_iter()
        .map(|r| MemoryModule {
            manufacturer: r.manufacturer.unwrap_or_default().trim().to_string(),
            part_number: r.part_number.unwrap_or_default().trim().to_string(),
            speed: r.speed.filter(|s| *s > 0),
            configured_speed: r.configured_clock_speed.filter(|s| *s > 0),
            smbios_type: r.smbios_memory_type.unwrap_or(0),
        })
        .collect())
}

/// `Win32_VideoController` driver details, keyed by adapter name.
#[derive(Debug, Clone)]
pub struct VideoDriver {
    pub name: String,
    pub version: Option<String>,
    pub date: Option<Ymd>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct VideoController {
    name: Option<String>,
    driver_version: Option<String>,
    driver_date: Option<String>,
}

/// CIM datetime `yyyymmddHHMMSS.mmmmmmsUUU` → date.
pub fn parse_cim_date(s: &str) -> Option<Ymd> {
    let d = s.get(..8)?;
    if !d.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (y, m, day) = (d[..4].parse().ok()?, d[4..6].parse().ok()?, d[6..8].parse().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&day)).then_some(Ymd { y, m, d: day })
}

pub fn video_drivers() -> Result<Vec<VideoDriver>, ProbeError> {
    let rows: Vec<VideoController> = query(r"ROOT\CIMV2", "SELECT Name, DriverVersion, DriverDate FROM Win32_VideoController")?;
    Ok(rows
        .into_iter()
        .map(|r| VideoDriver {
            name: r.name.unwrap_or_default(),
            version: r.driver_version,
            date: r.driver_date.as_deref().and_then(parse_cim_date),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cim_dates() {
        assert_eq!(parse_cim_date("20251015000000.000000-000"), Some(Ymd { y: 2025, m: 10, d: 15 }));
        assert_eq!(parse_cim_date("garbage"), None);
        assert_eq!(parse_cim_date("20251399000000.000000-000"), None);
    }

    #[test]
    #[ignore = "queries real WMI"]
    fn memory_has_modules() {
        let m = memory_modules().unwrap();
        assert!(!m.is_empty());
        assert!(m.iter().all(|m| m.configured_speed.is_some()), "{m:?}");
    }
}
