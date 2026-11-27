//! Power schemes via `powrprof` (documented, no admin needed to switch).

use framedoctor_core::model::PowerScheme;
use framedoctor_core::traits::{ActionError, ProbeError};
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HLOCAL, LocalFree};
use windows::Win32::System::Power::{
    ACCESS_SCHEME, PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme,
};
use windows::core::GUID;

use crate::wide::from_wide;

pub fn guid_to_string(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7]
    )
}

pub fn parse_guid(s: &str) -> Option<GUID> {
    let hex: String = s.trim_matches(|c| c == '{' || c == '}').chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u128::from_str_radix(&hex, 16).ok()?;
    Some(GUID::from_u128(v))
}

pub fn active() -> Result<String, ProbeError> {
    let mut p: *mut GUID = std::ptr::null_mut();
    // SAFETY: Windows allocates the GUID; we free it with LocalFree.
    unsafe {
        let rc = PowerGetActiveScheme(None, &mut p);
        if rc != ERROR_SUCCESS || p.is_null() {
            return Err(ProbeError(format!("reading the active power plan: Windows error {}", rc.0)));
        }
        let s = guid_to_string(&*p);
        let _ = LocalFree(Some(HLOCAL(p as *mut _)));
        Ok(s)
    }
}

fn friendly_name(g: &GUID) -> String {
    let mut size = 0u32;
    // SAFETY: size query, then a buffer of that size.
    unsafe {
        let _ = PowerReadFriendlyName(None, Some(g), None, None, None, &mut size);
        let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
        let mut bytes = (buf.len() * 2) as u32;
        let rc = PowerReadFriendlyName(None, Some(g), None, None, Some(buf.as_mut_ptr() as *mut u8), &mut bytes);
        if rc == ERROR_SUCCESS { from_wide(&buf) } else { guid_to_string(g) }
    }
}

pub fn schemes() -> Result<(String, Vec<PowerScheme>), ProbeError> {
    let mut out = Vec::new();
    for i in 0.. {
        let mut g = GUID::zeroed();
        let mut size = std::mem::size_of::<GUID>() as u32;
        // SAFETY: buffer is one GUID.
        let rc = unsafe { PowerEnumerate(None, None, None, ACCESS_SCHEME, i, Some(&mut g as *mut GUID as *mut u8), &mut size) };
        if rc == ERROR_NO_MORE_ITEMS {
            break;
        }
        if rc != ERROR_SUCCESS {
            return Err(ProbeError(format!("listing power plans: Windows error {}", rc.0)));
        }
        out.push(PowerScheme { guid: guid_to_string(&g), name: friendly_name(&g) });
    }
    Ok((active()?, out))
}

pub fn set_active(guid: &str) -> Result<(), ActionError> {
    let g = parse_guid(guid).ok_or_else(|| ActionError::Failed(format!("not a GUID: {guid}")))?;
    // SAFETY: valid GUID pointer.
    let rc = unsafe { PowerSetActiveScheme(None, Some(&g)) };
    if rc != ERROR_SUCCESS {
        return Err(ActionError::Failed(format!("switching power plan: Windows error {}", rc.0)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_roundtrip() {
        let s = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
        assert_eq!(guid_to_string(&parse_guid(s).unwrap()), s);
        assert_eq!(guid_to_string(&parse_guid("{8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C}").unwrap()), s);
        assert!(parse_guid("nope").is_none());
    }

    #[test]
    #[ignore = "reads the real power configuration"]
    fn power_active_is_listed() {
        let (active, all) = schemes().unwrap();
        assert!(all.iter().any(|s| s.guid == active), "{active} not in {all:?}");
        assert!(all.iter().all(|s| !s.name.is_empty()));
    }
}
