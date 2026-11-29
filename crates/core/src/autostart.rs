//! Start with Windows: the `HKCU\…\Run` value that launches FrameDoctor in the tray at sign-in,
//! and the Startup apps switch Windows keeps for it.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::Hive;
use crate::setting::Setting;

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "FrameDoctor";
/// Where Windows' Startup apps switch (Task Manager, Settings) records an app being turned off.
pub const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// The command Windows runs at sign-in.
pub fn command(exe: &Path) -> String {
    format!("\"{}\" --tray", exe.display())
}

/// The Run value for `exe`, or its removal when `exe` is `None`.
pub fn run_setting(exe: Option<&Path>) -> Setting {
    Setting::RegString { hive: Hive::CurrentUser, key: RUN_KEY.into(), value: RUN_VALUE.into(), data: exe.map(command) }
}

/// Whether Windows' Startup apps switch allows the app. The first byte of the StartupApproved
/// value is even (0x02, 0x06) when on and odd (0x03, 0x07) when the user turned it off.
pub fn approved(bytes: Option<&[u8]>) -> bool {
    bytes.and_then(|b| b.first()).is_none_or(|first| first % 2 == 0)
}

/// The change needed so sign-in starts this exe, if Start with Windows is on and the Run value
/// is missing or points somewhere else. Never touches anything when it is off.
pub fn reconcile(wanted: bool, registered: Option<&str>, exe: &Path) -> Option<Setting> {
    let current = command(exe);
    (wanted && !registered.is_some_and(|r| r.eq_ignore_ascii_case(&current))).then(|| run_setting(Some(exe)))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutostartStatus {
    /// The user turned Start with Windows on in FrameDoctor.
    pub enabled: bool,
    /// A Run value for FrameDoctor exists.
    pub registered: bool,
    /// It starts this copy of FrameDoctor.
    pub current_path: bool,
    /// Windows' Startup apps switch has it turned off.
    pub blocked_by_windows: bool,
}

pub fn status(wanted: bool, registered: Option<&str>, approved_bytes: Option<&[u8]>, exe: &Path) -> AutostartStatus {
    AutostartStatus {
        enabled: wanted,
        registered: registered.is_some(),
        current_path: registered.is_some_and(|r| r.eq_ignore_ascii_case(&command(exe))),
        blocked_by_windows: registered.is_some() && !approved(approved_bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Hive;
    use crate::setting::Setting;
    use std::path::Path;

    const EXE: &str = r"C:\Users\A\AppData\Local\FrameDoctor\FrameDoctor.exe";

    #[test]
    fn command_quotes_the_exe_and_starts_in_tray() {
        assert_eq!(command(Path::new(EXE)), format!("\"{EXE}\" --tray"));
    }

    #[test]
    fn run_setting_targets_the_run_value() {
        assert_eq!(
            run_setting(Some(Path::new(EXE))),
            Setting::RegString { hive: Hive::CurrentUser, key: RUN_KEY.into(), value: RUN_VALUE.into(), data: Some(command(Path::new(EXE))) }
        );
        assert!(matches!(run_setting(None), Setting::RegString { data: None, .. }));
    }

    #[test]
    fn startup_approved_bytes() {
        assert!(approved(None), "no entry: Windows hasn't blocked it");
        assert!(approved(Some(&[0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(approved(Some(&[0x06, 0, 0, 0])));
        assert!(!approved(Some(&[0x03, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8])));
        assert!(!approved(Some(&[0x07])));
        assert!(approved(Some(&[])));
    }

    #[test]
    fn reconcile_repairs_a_stale_or_missing_path_only_when_wanted() {
        let exe = Path::new(EXE);
        let current = command(exe);
        assert_eq!(reconcile(true, Some(&current), exe), None);
        assert_eq!(reconcile(true, Some("\"D:\\old\\FrameDoctor.exe\" --tray"), exe), Some(run_setting(Some(exe))));
        assert_eq!(reconcile(true, None, exe), Some(run_setting(Some(exe))));
        assert_eq!(reconcile(false, Some("\"D:\\old\\FrameDoctor.exe\" --tray"), exe), None, "never changes anything the user didn't turn on");
        assert_eq!(reconcile(true, Some(&current.to_uppercase()), exe), None, "paths compare case-insensitively");
    }

    #[test]
    fn status_explains_what_will_happen_at_sign_in() {
        let exe = Path::new(EXE);
        let ok = status(true, Some(&command(exe)), None, exe);
        assert!(ok.enabled && ok.registered && ok.current_path && !ok.blocked_by_windows);
        let blocked = status(true, Some(&command(exe)), Some(&[0x03, 0, 0, 0]), exe);
        assert!(blocked.blocked_by_windows);
        let stale = status(true, Some("\"D:\\old\\FrameDoctor.exe\" --tray"), None, exe);
        assert!(stale.registered && !stale.current_path);
        let off = status(false, None, None, exe);
        assert!(!off.enabled && !off.registered);
    }
}
