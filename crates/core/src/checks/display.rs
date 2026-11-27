//! Check 1: a monitor running below its highest refresh rate.

use crate::checks::{CheckResult, Status};
use crate::model::{DisplayInfo, DisplayMode};
use crate::setting::Setting;

const WHY: &str = "A game can't show more frames than the monitor refreshes. A high-refresh monitor left at 60 Hz throws away frames your GPU already rendered and adds input delay.";

/// One result per active display: Warn when the current refresh rate is more than
/// 1 Hz below the highest rate offered at the same resolution and colour depth.
pub fn check(displays: &[DisplayInfo]) -> Vec<CheckResult> {
    displays.iter().filter(|d| d.active).map(check_one).collect()
}

fn check_one(d: &DisplayInfo) -> CheckResult {
    let cur = d.current;
    let best: DisplayMode = d
        .modes
        .iter()
        .filter(|m| m.width == cur.width && m.height == cur.height && m.bits_per_pel == cur.bits_per_pel && !m.interlaced)
        .copied()
        .max_by_key(|m| m.frequency)
        .filter(|m| m.frequency > cur.frequency)
        .unwrap_or(cur);
    let id = format!("refresh_rate:{}", d.device);
    let title = format!("Refresh rate — {}", d.name);
    let res = format!("{}×{}", cur.width, cur.height);
    if cur.frequency + 1 < best.frequency {
        CheckResult::new(
            id,
            title,
            Status::Warn,
            format!("Running at {} Hz, but this display supports {} Hz at {res}.", cur.frequency, best.frequency),
        )
        .why(WHY)
        .evidence(format!("Current: {res} at {} Hz", cur.frequency))
        .evidence(format!("Highest at this resolution: {} Hz", best.frequency))
        .fix(format!("Switch to {} Hz", best.frequency), Setting::DisplayMode { device: d.device.clone(), mode: best })
    } else {
        CheckResult::new(id, title, Status::Ok, format!("Running at its highest refresh rate ({} Hz at {res}).", cur.frequency))
            .why(WHY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{Action, Status};
    use crate::model::{DisplayInfo, DisplayMode};
    use crate::setting::Setting;

    fn mode(w: u32, h: u32, hz: u32) -> DisplayMode {
        DisplayMode { width: w, height: h, bits_per_pel: 32, frequency: hz, interlaced: false }
    }

    fn display(dev: &str, active: bool, current: DisplayMode, modes: Vec<DisplayMode>) -> DisplayInfo {
        DisplayInfo { device: dev.into(), name: "Test Monitor".into(), active, current, modes }
    }

    #[test]
    fn refresh_below_max_warns_with_fix() {
        let d = display(
            r"\\.\DISPLAY1",
            true,
            mode(1920, 1080, 60),
            vec![mode(1920, 1080, 60), mode(1920, 1080, 120), mode(1920, 1080, 144), mode(1280, 720, 60)],
        );
        let r = &check(&[d])[0];
        assert_eq!(r.status, Status::Warn);
        let fix = r.actions.iter().find_map(|a| match a {
            Action::Fix { after, .. } => Some(after.clone()),
            _ => None,
        });
        assert_eq!(
            fix,
            Some(Setting::DisplayMode { device: r"\\.\DISPLAY1".into(), mode: mode(1920, 1080, 144) })
        );
        assert!(r.evidence.iter().any(|e| e.contains("60")) && r.evidence.iter().any(|e| e.contains("144")));
    }

    #[test]
    fn refresh_rounding_ok() {
        let d = display(r"\\.\DISPLAY1", true, mode(1920, 1080, 59), vec![mode(1920, 1080, 59), mode(1920, 1080, 60)]);
        let r = &check(&[d])[0];
        assert_eq!(r.status, Status::Ok);
        assert!(r.actions.is_empty());
    }

    #[test]
    fn refresh_ignores_other_resolutions_and_interlaced() {
        let mut interlaced = mode(1920, 1080, 165);
        interlaced.interlaced = true;
        let mut other_bpp = mode(1920, 1080, 165);
        other_bpp.bits_per_pel = 16;
        let d = display(
            r"\\.\DISPLAY1",
            true,
            mode(1920, 1080, 60),
            vec![mode(1920, 1080, 60), mode(2560, 1440, 165), interlaced, other_bpp],
        );
        assert_eq!(check(&[d])[0].status, Status::Ok);
    }

    #[test]
    fn one_result_per_active_display() {
        let m = mode(1920, 1080, 60);
        let r = check(&[
            display(r"\\.\DISPLAY1", true, m, vec![m]),
            display(r"\\.\DISPLAY2", true, m, vec![m, mode(1920, 1080, 75)]),
            display(r"\\.\DISPLAY3", false, m, vec![m, mode(1920, 1080, 144)]),
        ]);
        let ids: Vec<_> = r.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec![r"refresh_rate:\\.\DISPLAY1", r"refresh_rate:\\.\DISPLAY2"]);
        assert_eq!(r[0].status, Status::Ok);
        assert_eq!(r[1].status, Status::Warn);
    }
}
