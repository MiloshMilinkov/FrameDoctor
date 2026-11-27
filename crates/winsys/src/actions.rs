//! `WinActions`: the real `SystemActions`. Every change FrameDoctor makes ends up here.

use framedoctor_core::setting::Setting;
use framedoctor_core::traits::{ActionError, SystemActions};

use std::path::Path;
use std::time::{Duration, Instant};

use framedoctor_core::apps::{CloseMethod, close_method};

use crate::{display, elevate, power, process, registry};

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
            Setting::AppRunning { exe, args, .. } => Ok(Setting::AppRunning {
                exe: exe.clone(),
                args: args.clone(),
                running: !process::pids_for_exe(exe).is_empty(),
            }),
            Setting::PerfLogUsersMember { .. } => Ok(Setting::PerfLogUsersMember { member: elevate::is_perflog_member() }),
        }
    }

    fn write(&self, s: &Setting) -> Result<(), ActionError> {
        match s {
            Setting::DisplayMode { device, mode } => display::set_mode(device, mode),
            Setting::RegDword { hive, key, value, data } => registry::set_dword(*hive, key, value, *data),
            Setting::RegString { hive, key, value, data } => registry::set_string(*hive, key, value, data.as_deref()),
            Setting::PowerScheme { guid } => power::set_active(guid),
            Setting::AppRunning { exe, args, running: true } => {
                if process::pids_for_exe(exe).is_empty() {
                    process::launch(exe, args).map_err(|e| ActionError::Failed(format!("couldn't start {}: {e}", exe.display())))?;
                }
                Ok(())
            }
            Setting::AppRunning { exe, running: false, .. } => close_app(exe),
            Setting::PerfLogUsersMember { member } => {
                let sid = elevate::current_user_sid().ok_or_else(|| ActionError::Failed("couldn't read your account's SID".into()))?;
                let op = if *member { "add-perflog-user" } else { "remove-perflog-user" };
                match elevate::run_self_elevated(op, &sid)? {
                    0 => Ok(()),
                    code => Err(ActionError::Failed(format!("the elevated helper failed (code {code})"))),
                }
            }
        }
    }
}

const CLOSE_WAIT: Duration = Duration::from_secs(10);
const CLOSE_POLL: Duration = Duration::from_millis(250);

/// Closes an app politely and waits up to 10 s. Never kills: an app that stays open is
/// reported as a failure and left running.
fn close_app(exe: &Path) -> Result<(), ActionError> {
    let pids = process::pids_for_exe(exe);
    if pids.is_empty() {
        return Ok(());
    }
    let name = exe.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let windows: Vec<u32> = process::top_level_windows().into_iter().map(|(_, pid)| pid).collect();
    let has_windows = pids.iter().any(|p| windows.contains(p));
    match close_method(&name, has_windows) {
        CloseMethod::Windows => {
            for pid in &pids {
                process::close_windows(*pid);
            }
        }
        CloseMethod::Command { args } => {
            let status = std::process::Command::new(exe).args(&args).status();
            if let Err(e) = status {
                return Err(ActionError::Failed(format!("couldn't ask {name} to close: {e}")));
            }
        }
        CloseMethod::Unsupported => return Err(ActionError::Unsupported(format!("{name} has no window and no safe way to close it"))),
    }
    let deadline = Instant::now() + CLOSE_WAIT;
    while Instant::now() < deadline {
        if process::pids_for_exe(exe).is_empty() {
            return Ok(());
        }
        std::thread::sleep(CLOSE_POLL);
    }
    Err(ActionError::Failed(format!("{name} is still running (it may be asking to save something); it was left open")))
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
    #[ignore = "launches and closes Character Map"]
    fn closes_and_reopens_an_app_politely() {
        let a = WinActions::new();
        let exe = std::path::PathBuf::from(r"C:\Windows\System32\charmap.exe");
        let open = Setting::AppRunning { exe: exe.clone(), args: vec![], running: true };
        let closed = Setting::AppRunning { exe: exe.clone(), args: vec![], running: false };
        a.write(&open).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(a.read(&closed).unwrap(), open);
        a.write(&closed).unwrap();
        assert_eq!(a.read(&open).unwrap(), closed);
        a.write(&open).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(a.read(&closed).unwrap(), open, "reopened");
        a.write(&closed).unwrap();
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
