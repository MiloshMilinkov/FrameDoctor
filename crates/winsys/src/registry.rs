//! Registry reads and writes (HKCU / HKLM), via documented `Reg*` APIs.

use framedoctor_core::model::Hive;
use framedoctor_core::traits::{ActionError, ProbeError};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegEnumKeyExW,
    RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::core::PCWSTR;

use crate::wide::{from_wide, to_wide};

fn root(h: Hive) -> HKEY {
    match h {
        Hive::CurrentUser => HKEY_CURRENT_USER,
        Hive::LocalMachine => HKEY_LOCAL_MACHINE,
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key was opened by us and is closed once.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn perr(what: &str, e: WIN32_ERROR) -> ProbeError {
    ProbeError(format!("{what}: Windows error {}", e.0))
}

pub fn get_dword(hive: Hive, key: &str, value: &str) -> Result<Option<u32>, ProbeError> {
    let (k, v) = (to_wide(key), to_wide(value));
    let mut data = 0u32;
    let mut size = 4u32;
    // SAFETY: buffers are valid for the sizes given.
    let rc = unsafe {
        RegGetValueW(root(hive), PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut data as *mut u32 as *mut _), Some(&mut size))
    };
    match rc {
        ERROR_SUCCESS => Ok(Some(data)),
        ERROR_FILE_NOT_FOUND => Ok(None),
        e => Err(perr(&format!("reading {key}\\{value}"), e)),
    }
}

pub fn get_string(hive: Hive, key: &str, value: &str) -> Result<Option<String>, ProbeError> {
    let (k, v) = (to_wide(key), to_wide(value));
    let mut size = 0u32;
    // SAFETY: size query with no buffer.
    let rc = unsafe { RegGetValueW(root(hive), PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr()), RRF_RT_REG_SZ, None, None, Some(&mut size)) };
    match rc {
        ERROR_SUCCESS => {}
        ERROR_FILE_NOT_FOUND => return Ok(None),
        e => return Err(perr(&format!("reading {key}\\{value}"), e)),
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: buffer of `bytes` bytes.
    let rc = unsafe {
        RegGetValueW(root(hive), PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut bytes))
    };
    match rc {
        ERROR_SUCCESS => Ok(Some(from_wide(&buf))),
        ERROR_FILE_NOT_FOUND => Ok(None),
        e => Err(perr(&format!("reading {key}\\{value}"), e)),
    }
}

/// A REG_BINARY value; `None` when the value does not exist.
pub fn get_binary(hive: Hive, key: &str, value: &str) -> Result<Option<Vec<u8>>, ProbeError> {
    let (k, v) = (to_wide(key), to_wide(value));
    let mut buf = vec![0u8; 256];
    let mut size = buf.len() as u32;
    // SAFETY: buffer of `size` bytes.
    let rc = unsafe {
        RegGetValueW(root(hive), PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr()), RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size))
    };
    match rc {
        ERROR_SUCCESS => {
            buf.truncate(size as usize);
            Ok(Some(buf))
        }
        ERROR_FILE_NOT_FOUND => Ok(None),
        e => Err(perr(&format!("reading {key}\\{value}"), e)),
    }
}

/// Every REG_SZ value directly under `key`, as (name, data). A missing key gives an empty list.
pub fn string_values(hive: Hive, key: &str) -> Result<Vec<(String, String)>, ProbeError> {
    let k = to_wide(key);
    let mut h = HKEY::default();
    // SAFETY: out-pointer to a key handle.
    let rc = unsafe { RegOpenKeyExW(root(hive), PCWSTR(k.as_ptr()), None, KEY_READ, &mut h) };
    match rc {
        ERROR_SUCCESS => {}
        ERROR_FILE_NOT_FOUND => return Ok(Vec::new()),
        e => return Err(perr(&format!("opening {key}"), e)),
    }
    let key_handle = Key(h);
    let mut out = Vec::new();
    let mut name = vec![0u16; 16_384];
    let mut data = vec![0u16; 4096];
    for i in 0.. {
        let mut name_len = name.len() as u32;
        let mut data_len = (data.len() * 2) as u32;
        let mut kind = REG_VALUE_TYPE::default();
        // SAFETY: buffers sized as passed.
        let rc = unsafe {
            RegEnumValueW(
                key_handle.0,
                i,
                Some(windows::core::PWSTR(name.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut kind.0),
                Some(data.as_mut_ptr() as *mut u8),
                Some(&mut data_len),
            )
        };
        match rc {
            ERROR_SUCCESS if kind == REG_SZ => {
                let n = from_wide(&name[..name_len as usize]);
                let d = from_wide(&data[..(data_len as usize / 2).min(data.len())]);
                out.push((n, d));
            }
            ERROR_SUCCESS | ERROR_MORE_DATA => {}
            ERROR_NO_MORE_ITEMS => break,
            e => return Err(perr(&format!("listing {key}"), e)),
        }
    }
    Ok(out)
}

/// Names of the subkeys directly under `key`. A missing key gives an empty list.
pub fn subkeys(hive: Hive, key: &str) -> Result<Vec<String>, ProbeError> {
    let k = to_wide(key);
    let mut h = HKEY::default();
    // SAFETY: out-pointer to a key handle.
    let rc = unsafe { RegOpenKeyExW(root(hive), PCWSTR(k.as_ptr()), None, KEY_READ, &mut h) };
    match rc {
        ERROR_SUCCESS => {}
        ERROR_FILE_NOT_FOUND => return Ok(Vec::new()),
        e => return Err(perr(&format!("opening {key}"), e)),
    }
    let key_handle = Key(h);
    let mut out = Vec::new();
    let mut name = vec![0u16; 256];
    for i in 0.. {
        let mut len = name.len() as u32;
        // SAFETY: name buffer sized as passed.
        let rc = unsafe { RegEnumKeyExW(key_handle.0, i, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) };
        match rc {
            ERROR_SUCCESS => out.push(from_wide(&name[..len as usize])),
            ERROR_NO_MORE_ITEMS => break,
            e => return Err(perr(&format!("listing {key}"), e)),
        }
    }
    Ok(out)
}

fn aerr(what: &str, e: WIN32_ERROR) -> ActionError {
    ActionError::Failed(format!("{what}: Windows error {}", e.0))
}

fn create(hive: Hive, key: &str) -> Result<Key, ActionError> {
    let k = to_wide(key);
    let mut h = HKEY::default();
    // SAFETY: out-pointer to a key handle; the key is created if missing.
    let rc = unsafe { RegCreateKeyExW(root(hive), PCWSTR(k.as_ptr()), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None) };
    if rc != ERROR_SUCCESS {
        return Err(aerr(&format!("opening {key} for writing"), rc));
    }
    Ok(Key(h))
}

fn delete(hive: Hive, key: &str, value: &str) -> Result<(), ActionError> {
    let (k, v) = (to_wide(key), to_wide(value));
    // SAFETY: valid NUL-terminated strings.
    match unsafe { RegDeleteKeyValueW(root(hive), PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr())) } {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
        e => Err(aerr(&format!("deleting {key}\\{value}"), e)),
    }
}

/// Sets a REG_DWORD, or deletes the value when `data` is `None`.
pub fn set_dword(hive: Hive, key: &str, value: &str, data: Option<u32>) -> Result<(), ActionError> {
    let Some(d) = data else { return delete(hive, key, value) };
    let k = create(hive, key)?;
    let v = to_wide(value);
    // SAFETY: 4 bytes of DWORD data.
    let rc = unsafe { RegSetValueExW(k.0, PCWSTR(v.as_ptr()), None, REG_DWORD, Some(&d.to_le_bytes())) };
    if rc != ERROR_SUCCESS {
        return Err(aerr(&format!("writing {key}\\{value}"), rc));
    }
    Ok(())
}

/// Sets a REG_SZ, or deletes the value when `data` is `None`.
pub fn set_string(hive: Hive, key: &str, value: &str, data: Option<&str>) -> Result<(), ActionError> {
    let Some(d) = data else { return delete(hive, key, value) };
    let k = create(hive, key)?;
    let v = to_wide(value);
    let bytes: Vec<u8> = to_wide(d).iter().flat_map(|c| c.to_le_bytes()).collect();
    // SAFETY: NUL-terminated UTF-16 bytes.
    let rc = unsafe { RegSetValueExW(k.0, PCWSTR(v.as_ptr()), None, REG_SZ, Some(&bytes)) };
    if rc != ERROR_SUCCESS {
        return Err(aerr(&format!("writing {key}\\{value}"), rc));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = r"Software\FrameDoctorTest";

    #[test]
    #[ignore = "writes HKCU\\Software\\FrameDoctorTest"]
    fn reg_roundtrip_in_scratch_key() {
        set_dword(Hive::CurrentUser, KEY, "n", Some(7)).unwrap();
        assert_eq!(get_dword(Hive::CurrentUser, KEY, "n").unwrap(), Some(7));
        set_string(Hive::CurrentUser, KEY, r"C:\Games\Miloš\a.exe", Some("GpuPreference=2;")).unwrap();
        assert_eq!(get_string(Hive::CurrentUser, KEY, r"C:\Games\Miloš\a.exe").unwrap().as_deref(), Some("GpuPreference=2;"));
        let all = string_values(Hive::CurrentUser, KEY).unwrap();
        assert!(all.contains(&(r"C:\Games\Miloš\a.exe".to_string(), "GpuPreference=2;".to_string())));
        set_dword(Hive::CurrentUser, KEY, "n", None).unwrap();
        set_string(Hive::CurrentUser, KEY, r"C:\Games\Miloš\a.exe", None).unwrap();
        assert_eq!(get_dword(Hive::CurrentUser, KEY, "n").unwrap(), None);
        assert!(string_values(Hive::CurrentUser, KEY).unwrap().is_empty());
    }

    #[test]
    #[ignore = "writes HKCU\\Software\\FrameDoctorTest"]
    fn reads_binary_values() {
        let reg = |args: &[&str]| std::process::Command::new("reg").args(args).output().unwrap();
        reg(&["add", r"HKCU\Software\FrameDoctorTest", "/v", "bin", "/t", "REG_BINARY", "/d", "030000000102", "/f"]);
        let got = get_binary(Hive::CurrentUser, KEY, "bin").unwrap();
        reg(&["delete", r"HKCU\Software\FrameDoctorTest", "/v", "bin", "/f"]);
        assert_eq!(got, Some(vec![3, 0, 0, 0, 1, 2]));
        assert_eq!(get_binary(Hive::CurrentUser, KEY, "bin").unwrap(), None);
    }

    #[test]
    fn missing_values_are_none() {
        assert_eq!(get_dword(Hive::CurrentUser, r"Software\FrameDoctorNoSuchKey", "x").unwrap(), None);
        assert_eq!(get_string(Hive::CurrentUser, r"Software\FrameDoctorNoSuchKey", "x").unwrap(), None);
        assert!(string_values(Hive::CurrentUser, r"Software\FrameDoctorNoSuchKey").unwrap().is_empty());
    }
}
