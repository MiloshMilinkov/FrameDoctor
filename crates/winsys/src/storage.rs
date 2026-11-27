//! Drive letter → physical disk media type, via `ROOT\Microsoft\Windows\Storage`.

use framedoctor_core::model::MediaType;
use framedoctor_core::traits::ProbeError;
use serde::Deserialize;

use crate::wmi;

const NS: &str = r"ROOT\Microsoft\Windows\Storage";

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Partition {
    disk_number: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PhysicalDisk {
    media_type: Option<u16>,
}

pub fn media_from_code(code: Option<u16>) -> MediaType {
    match code {
        Some(3) => MediaType::Hdd,
        Some(4) => MediaType::Ssd,
        Some(5) => MediaType::Scm,
        _ => MediaType::Unspecified,
    }
}

pub fn drive_media(letter: char) -> Result<MediaType, ProbeError> {
    if !letter.is_ascii_alphabetic() {
        return Ok(MediaType::Unspecified);
    }
    let parts: Vec<Partition> = wmi::query(NS, &format!("SELECT DiskNumber FROM MSFT_Partition WHERE DriveLetter = '{}'", letter.to_ascii_uppercase()))?;
    let Some(disk) = parts.into_iter().find_map(|p| p.disk_number) else {
        return Ok(MediaType::Unspecified);
    };
    let disks: Vec<PhysicalDisk> = wmi::query(NS, &format!("SELECT MediaType FROM MSFT_PhysicalDisk WHERE DeviceId = '{disk}'"))?;
    Ok(media_from_code(disks.into_iter().next().and_then(|d| d.media_type)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_codes() {
        assert_eq!(media_from_code(Some(3)), MediaType::Hdd);
        assert_eq!(media_from_code(Some(4)), MediaType::Ssd);
        assert_eq!(media_from_code(Some(0)), MediaType::Unspecified);
        assert_eq!(media_from_code(None), MediaType::Unspecified);
    }

    #[test]
    #[ignore = "queries real disks"]
    fn system_drive_has_media() {
        assert!(drive_media('C').is_ok());
    }
}
