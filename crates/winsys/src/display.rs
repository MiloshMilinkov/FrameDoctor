//! Displays: enumerate modes and change the mode (`EnumDisplaySettingsEx`, `ChangeDisplaySettingsEx`).

use std::mem::size_of;

use framedoctor_core::model::{DisplayInfo, DisplayMode};
use framedoctor_core::traits::{ActionError, ProbeError};
use windows::Win32::Graphics::Gdi::{
    CDS_TEST, CDS_TYPE, CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
    DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICE_MIRRORING_DRIVER, DISPLAY_DEVICEW, DM_BITSPERPEL,
    DM_DISPLAYFREQUENCY, DM_INTERLACED, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS,
    ENUM_DISPLAY_SETTINGS_MODE, EnumDisplayDevicesW, EnumDisplaySettingsExW,
};
use windows::core::PCWSTR;

use crate::wide::{from_wide, to_wide};

fn mode_of(dm: &DEVMODEW) -> DisplayMode {
    // SAFETY: dmDisplayFlags is the display variant of the union, valid for display devices.
    let flags = unsafe { dm.Anonymous2.dmDisplayFlags };
    DisplayMode {
        width: dm.dmPelsWidth,
        height: dm.dmPelsHeight,
        bits_per_pel: dm.dmBitsPerPel,
        frequency: dm.dmDisplayFrequency,
        interlaced: flags & DM_INTERLACED.0 != 0,
    }
}

fn new_devmode() -> DEVMODEW {
    DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() }
}

/// Current mode of a display device (e.g. `\\.\DISPLAY1`).
pub fn current_mode(device: &str) -> Option<DisplayMode> {
    let name = to_wide(device);
    let mut dm = new_devmode();
    // SAFETY: valid NUL-terminated name and a sized DEVMODEW.
    let ok = unsafe { EnumDisplaySettingsExW(PCWSTR(name.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm, Default::default()) };
    ok.as_bool().then(|| mode_of(&dm))
}

fn all_modes(device: &str) -> Vec<DisplayMode> {
    let name = to_wide(device);
    let mut out = Vec::new();
    for i in 0.. {
        let mut dm = new_devmode();
        // SAFETY: as above; the loop ends when the index runs past the last mode.
        let ok = unsafe { EnumDisplaySettingsExW(PCWSTR(name.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(i), &mut dm, Default::default()) };
        if !ok.as_bool() {
            break;
        }
        let m = mode_of(&dm);
        if !out.contains(&m) {
            out.push(m);
        }
    }
    out
}

fn monitor_name(device: &str) -> Option<String> {
    let name = to_wide(device);
    let mut mon = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    // SAFETY: device name is NUL-terminated; mon is sized.
    let ok = unsafe { EnumDisplayDevicesW(PCWSTR(name.as_ptr()), 0, &mut mon, 0) };
    ok.as_bool().then(|| from_wide(&mon.DeviceString)).filter(|s| !s.is_empty())
}

/// Every display adapter output, active or not, except mirroring drivers.
pub fn displays() -> Result<Vec<DisplayInfo>, ProbeError> {
    let mut out = Vec::new();
    for i in 0.. {
        let mut dd = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        // SAFETY: dd is sized; a false return ends the enumeration.
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), i, &mut dd, 0) }.as_bool() {
            break;
        }
        if (dd.StateFlags & DISPLAY_DEVICE_MIRRORING_DRIVER).0 != 0 {
            continue;
        }
        let device = from_wide(&dd.DeviceName);
        let active = (dd.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP).0 != 0;
        let Some(current) = current_mode(&device) else { continue };
        let name = monitor_name(&device).unwrap_or_else(|| from_wide(&dd.DeviceString));
        out.push(DisplayInfo { modes: all_modes(&device), device, name, active, current });
    }
    Ok(out)
}

/// Tests the mode, then applies it and saves it in the user's display settings.
pub fn set_mode(device: &str, mode: &DisplayMode) -> Result<(), ActionError> {
    let name = to_wide(device);
    let mut dm = new_devmode();
    dm.dmPelsWidth = mode.width;
    dm.dmPelsHeight = mode.height;
    dm.dmBitsPerPel = mode.bits_per_pel;
    dm.dmDisplayFrequency = mode.frequency;
    dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
    let change = |flags: CDS_TYPE| {
        // SAFETY: valid device name and a filled DEVMODEW.
        unsafe { ChangeDisplaySettingsExW(PCWSTR(name.as_ptr()), Some(&dm), None, flags, None) }
    };
    let test = change(CDS_TEST);
    if test != DISP_CHANGE_SUCCESSFUL {
        return Err(ActionError::Failed(format!("Windows rejected the display mode (test code {})", test.0)));
    }
    let applied = change(CDS_UPDATEREGISTRY);
    if applied != DISP_CHANGE_SUCCESSFUL {
        return Err(ActionError::Failed(format!("Windows couldn't apply the display mode (code {})", applied.0)));
    }
    Ok(())
}
