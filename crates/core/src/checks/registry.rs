//! Checks 7, 10, 11, 12: VRR, Game Mode, HAGS, Do Not Disturb.

use crate::checks::{CheckResult, GAMEBAR_KEY, Status};
use crate::model::Hive;
use crate::setting::Setting;

/// Check 10. `AutoGameModeEnabled` missing means on (the Windows default).
pub fn game_mode(value: Option<u32>) -> CheckResult {
    let why = "Game Mode tells Windows to favour the game you're playing and holds back Windows Update installs and restart prompts while you play.";
    if value == Some(0) {
        CheckResult::new("game_mode", "Game Mode", Status::Warn, "Game Mode is turned off.")
            .why(why)
            .evidence("AutoGameModeEnabled = 0")
            .fix(
                "Turn Game Mode on",
                Setting::RegDword {
                    hive: Hive::CurrentUser,
                    key: GAMEBAR_KEY.into(),
                    value: "AutoGameModeEnabled".into(),
                    data: Some(1),
                },
            )
    } else {
        CheckResult::new("game_mode", "Game Mode", Status::Ok, "Game Mode is on.").why(why)
    }
}

/// Check 11. Information only: changing it needs admin and a restart, and the effect varies.
pub fn hags(value: Option<u32>) -> CheckResult {
    let summary = match value {
        Some(2) => "Hardware-accelerated GPU scheduling is on.",
        Some(1) => "Hardware-accelerated GPU scheduling is off.",
        _ => "Hardware-accelerated GPU scheduling uses the driver default.",
    };
    let mut r = CheckResult::new("hags", "Hardware-accelerated GPU scheduling", Status::Info, summary)
        .why("Needed for DLSS Frame Generation and FSR frame generation. Otherwise its effect on frame rate is small and varies by game and driver, so FrameDoctor doesn't change it.")
        .steps("If you use frame generation: Settings → System → Display → Graphics → Change default graphics settings → turn on Hardware-accelerated GPU scheduling, then restart Windows.");
    if let Some(v) = value {
        r = r.evidence(format!("HwSchMode = {v}"));
    }
    r
}

/// Check 7. G-Sync / FreeSync state lives in the GPU driver and can't be read without vendor SDKs.
pub fn vrr(global_settings: Option<String>) -> CheckResult {
    let mut r = CheckResult::new(
        "vrr",
        "Variable refresh rate (G-Sync / FreeSync)",
        Status::Manual,
        "Check that G-Sync or FreeSync is on if your monitor supports it.",
    )
    .why("Variable refresh lets the monitor wait for each frame, so frame rate dips show up as smaller judders instead of tearing or vsync stutter.")
    .steps("NVIDIA: NVIDIA Control Panel → Display → Set up G-SYNC → Enable G-SYNC/G-SYNC Compatible.\nAMD: AMD Software (Adrenalin) → Gaming → Display → AMD FreeSync → On.\nIntel: Intel Graphics Software → Display → Adaptive Sync → On.\nAlso turn on Adaptive-Sync / FreeSync in the monitor's own menu.");
    if let Some(s) = global_settings.filter(|s| s.contains("VRROptimizeEnable=1")) {
        r = r.evidence(format!("Windows \"Variable refresh rate\" optimization is on (VRROptimizeEnable=1 in {s:?})"));
    }
    r
}

/// Check 12. No supported API reads or sets Do Not Disturb.
pub fn dnd() -> CheckResult {
    CheckResult::new(
        "dnd_gaming",
        "Do Not Disturb while gaming",
        Status::Manual,
        "Let Windows silence notifications automatically while you play.",
    )
    .why("Notification pop-ups can pull a full-screen game out of its exclusive or independent-flip mode for a moment, which shows up as a stutter.")
    .steps("Settings → System → Notifications → Turn on do not disturb automatically → tick \"When playing a game\".")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{Action, Status};
    use crate::model::Hive;
    use crate::setting::Setting;

    fn has_fix(r: &crate::checks::CheckResult) -> bool {
        r.actions.iter().any(|a| matches!(a, Action::Fix { .. }))
    }

    fn has_steps(r: &crate::checks::CheckResult) -> bool {
        r.actions.iter().any(|a| matches!(a, Action::Steps { .. }))
    }

    #[test]
    fn game_mode_missing_is_on() {
        assert_eq!(game_mode(None).status, Status::Ok);
        assert_eq!(game_mode(Some(1)).status, Status::Ok);
        let off = game_mode(Some(0));
        assert_eq!(off.status, Status::Warn);
        assert!(off.actions.iter().any(|a| matches!(a, Action::Fix { after, .. } if *after == Setting::RegDword {
            hive: Hive::CurrentUser,
            key: GAMEBAR_KEY.into(),
            value: "AutoGameModeEnabled".into(),
            data: Some(1),
        })));
    }

    #[test]
    fn hags_is_info_only() {
        for v in [Some(2), Some(1), None] {
            let r = hags(v);
            assert_eq!(r.status, Status::Info);
            assert!(!has_fix(&r));
        }
        assert!(hags(Some(2)).summary.to_lowercase().contains("on"));
        assert!(hags(Some(1)).summary.to_lowercase().contains("off"));
    }

    #[test]
    fn vrr_and_dnd_are_manual() {
        let v = vrr(Some("SwapEffectUpgradeEnable=1;VRROptimizeEnable=1;".into()));
        assert_eq!(v.status, Status::Manual);
        assert!(has_steps(&v));
        assert!(v.evidence.iter().any(|e| e.contains("VRROptimizeEnable=1")));
        assert!(vrr(None).evidence.iter().all(|e| !e.contains("VRROptimizeEnable=1")));
        let d = dnd();
        assert_eq!(d.status, Status::Manual);
        assert!(has_steps(&d));
    }
}
