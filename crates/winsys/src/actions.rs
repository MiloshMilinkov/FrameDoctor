//! `WinActions`: the real `SystemActions`. Every change FrameDoctor makes ends up here.

use framedoctor_core::setting::Setting;
use framedoctor_core::traits::{ActionError, SystemActions};

use crate::{display, power, registry};

#[derive(Default)]
pub struct WinActions;

impl WinActions {
    pub fn new() -> Self {
        WinActions
    }
}

fn probe_err(e: framedoctor_core::traits::ProbeError) -> ActionError {
    ActionError::Failed(e.0)
}

impl SystemActions for WinActions {
    fn read(&self, target: &Setting) -> Result<Setting, ActionError> {
        match target {
            Setting::DisplayMode { device, .. } => {
                let mode = display::current_mode(device).ok_or_else(|| ActionError::Failed(format!("display {device} not found")))?;
                Ok(Setting::DisplayMode { device: device.clone(), mode })
            }
            Setting::RegDword { hive, key, value, .. } => Ok(Setting::RegDword {
                hive: *hive,
                key: key.clone(),
                value: value.clone(),
                data: registry::get_dword(*hive, key, value).map_err(probe_err)?,
            }),
            Setting::RegString { hive, key, value, .. } => Ok(Setting::RegString {
                hive: *hive,
                key: key.clone(),
                value: value.clone(),
                data: registry::get_string(*hive, key, value).map_err(probe_err)?,
            }),
            Setting::PowerScheme { .. } => Ok(Setting::PowerScheme { guid: power::active().map_err(probe_err)? }),
            Setting::AppRunning { .. } => Err(ActionError::Unsupported("closing and reopening apps".into())),
            Setting::PerfLogUsersMember { .. } => Err(ActionError::Unsupported("Performance Log Users membership".into())),
        }
    }

    fn write(&self, s: &Setting) -> Result<(), ActionError> {
        match s {
            Setting::DisplayMode { device, mode } => display::set_mode(device, mode),
            Setting::RegDword { hive, key, value, data } => registry::set_dword(*hive, key, value, *data),
            Setting::RegString { hive, key, value, data } => registry::set_string(*hive, key, value, data.as_deref()),
            Setting::PowerScheme { guid } => power::set_active(guid),
            Setting::AppRunning { .. } => Err(ActionError::Unsupported("closing and reopening apps".into())),
            Setting::PerfLogUsersMember { .. } => Err(ActionError::Unsupported("Performance Log Users membership".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use framedoctor_core::model::Hive;

    #[test]
    #[ignore = "writes HKCU\\Software\\FrameDoctorTest"]
    fn registry_setting_roundtrip_through_actions() {
        let a = WinActions::new();
        let on = Setting::RegDword { hive: Hive::CurrentUser, key: r"Software\FrameDoctorTest".into(), value: "act".into(), data: Some(1) };
        a.write(&on).unwrap();
        assert_eq!(a.read(&on).unwrap(), on);
        let off = Setting::RegDword { hive: Hive::CurrentUser, key: r"Software\FrameDoctorTest".into(), value: "act".into(), data: None };
        a.write(&off).unwrap();
        assert_eq!(a.read(&on).unwrap(), off);
    }

    #[test]
    #[ignore = "reads the real display and power configuration"]
    fn reads_current_display_and_power() {
        let a = WinActions::new();
        let d = crate::display::displays().unwrap().into_iter().find(|d| d.active).unwrap();
        let read = a.read(&Setting::DisplayMode { device: d.device.clone(), mode: d.current }).unwrap();
        assert_eq!(read, Setting::DisplayMode { device: d.device, mode: d.current });
        assert!(matches!(a.read(&Setting::PowerScheme { guid: String::new() }).unwrap(), Setting::PowerScheme { guid } if guid.len() == 36));
    }
}
