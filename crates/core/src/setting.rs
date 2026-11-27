//! `Setting`: the unit of every change FrameDoctor makes.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{DisplayMode, Hive};
use crate::path::norm;

/// A target on the system plus the value it should have. `before` and `after`
/// of every change are both `Setting`s of the same target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Setting {
    DisplayMode { device: String, mode: DisplayMode },
    /// `data: None` means the value does not exist (write deletes it).
    RegDword { hive: Hive, key: String, value: String, data: Option<u32> },
    RegString { hive: Hive, key: String, value: String, data: Option<String> },
    PowerScheme { guid: String },
    AppRunning { exe: PathBuf, args: Vec<String>, running: bool },
    PerfLogUsersMember { member: bool },
}

impl Setting {
    /// True when both settings address the same target, whatever their values.
    pub fn same_target(&self, other: &Setting) -> bool {
        use Setting::*;
        match (self, other) {
            (DisplayMode { device: a, .. }, DisplayMode { device: b, .. }) => a.eq_ignore_ascii_case(b),
            (
                RegDword { hive: h1, key: k1, value: v1, .. },
                RegDword { hive: h2, key: k2, value: v2, .. },
            )
            | (
                RegString { hive: h1, key: k1, value: v1, .. },
                RegString { hive: h2, key: k2, value: v2, .. },
            ) => h1 == h2 && k1.eq_ignore_ascii_case(k2) && v1.eq_ignore_ascii_case(v2),
            (PowerScheme { .. }, PowerScheme { .. }) => true,
            (AppRunning { exe: a, .. }, AppRunning { exe: b, .. }) => norm(a) == norm(b),
            (PerfLogUsersMember { .. }, PerfLogUsersMember { .. }) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DisplayMode, Hive};
    use std::path::PathBuf;

    fn all() -> Vec<Setting> {
        vec![
            Setting::DisplayMode {
                device: r"\\.\DISPLAY1".into(),
                mode: DisplayMode { width: 2560, height: 1440, bits_per_pel: 32, frequency: 144, interlaced: false },
            },
            Setting::RegDword {
                hive: Hive::CurrentUser,
                key: r"Software\Microsoft\GameBar".into(),
                value: "AutoGameModeEnabled".into(),
                data: Some(1),
            },
            Setting::RegString { hive: Hive::CurrentUser, key: "k".into(), value: "v".into(), data: None },
            Setting::PowerScheme { guid: "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c".into() },
            Setting::AppRunning {
                exe: PathBuf::from(r"C:\x\OneDrive.exe"),
                args: vec!["/background".into()],
                running: false,
            },
            Setting::PerfLogUsersMember { member: true },
        ]
    }

    #[test]
    fn setting_roundtrip_json() {
        for s in all() {
            let json = serde_json::to_string(&s).unwrap();
            assert!(json.contains("\"kind\""), "{json}");
            let back: Setting = serde_json::from_str(&json).unwrap();
            assert_eq!(back, s);
        }
    }

    #[test]
    fn same_target_ignores_data() {
        let a = Setting::RegDword { hive: Hive::CurrentUser, key: "k".into(), value: "v".into(), data: Some(0) };
        let b = Setting::RegDword { hive: Hive::CurrentUser, key: "k".into(), value: "v".into(), data: Some(1) };
        let c = Setting::RegDword { hive: Hive::CurrentUser, key: "k".into(), value: "other".into(), data: Some(1) };
        assert!(a.same_target(&b));
        assert!(!a.same_target(&c));
        let p1 = Setting::PowerScheme { guid: "a".into() };
        let p2 = Setting::PowerScheme { guid: "b".into() };
        assert!(p1.same_target(&p2));
        assert!(!p1.same_target(&a));
        let app1 = Setting::AppRunning { exe: PathBuf::from(r"C:\A\x.exe"), args: vec![], running: true };
        let app2 = Setting::AppRunning { exe: PathBuf::from("c:/a/X.EXE"), args: vec![], running: false };
        assert!(app1.same_target(&app2));
    }
}
