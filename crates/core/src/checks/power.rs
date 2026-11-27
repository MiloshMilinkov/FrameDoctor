//! Check 9: the active power plan.

use crate::checks::{CheckResult, Status};
use crate::model::PowerScheme;
use crate::setting::Setting;

pub const POWER_SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";
pub const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
pub const HIGH_PERFORMANCE: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
pub const ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";

const WHY: &str = "Power saver caps how fast the CPU and GPU can run, which costs frame rate in most games. Balanced boosts when needed; Session Mode can raise it further while you play.";

/// Name of the scheme with `guid`, if listed.
pub fn name_of<'a>(guid: &str, all: &'a [PowerScheme]) -> Option<&'a str> {
    all.iter().find(|s| s.guid.eq_ignore_ascii_case(guid)).map(|s| s.name.as_str())
}

pub fn check(active: &str, all: &[PowerScheme]) -> CheckResult {
    let name = name_of(active, all).unwrap_or("a custom plan");
    if active.eq_ignore_ascii_case(POWER_SAVER) {
        CheckResult::new("power_plan", "Power plan", Status::Warn, format!("Windows is on {name}."))
            .why(WHY)
            .evidence(format!("Active plan: {name} ({active})"))
            .fix("Switch to Balanced", Setting::PowerScheme { guid: BALANCED.into() })
    } else {
        CheckResult::new("power_plan", "Power plan", Status::Ok, format!("Windows is on {name}."))
            .why(WHY)
            .evidence(format!("Active plan: {name} ({active})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{Action, Status};
    use crate::model::PowerScheme;
    use crate::setting::Setting;

    fn schemes() -> Vec<PowerScheme> {
        vec![
            PowerScheme { guid: POWER_SAVER.into(), name: "Power saver".into() },
            PowerScheme { guid: BALANCED.into(), name: "Balanced".into() },
            PowerScheme { guid: HIGH_PERFORMANCE.into(), name: "High performance".into() },
        ]
    }

    #[test]
    fn power_saver_warns_fix_balanced() {
        let r = check(&POWER_SAVER.to_uppercase(), &schemes());
        assert_eq!(r.status, Status::Warn);
        assert!(r.actions.contains(&Action::Fix {
            label: "Switch to Balanced".into(),
            after: Setting::PowerScheme { guid: BALANCED.into() },
        }));
    }

    #[test]
    fn balanced_and_high_are_ok() {
        assert_eq!(check(BALANCED, &schemes()).status, Status::Ok);
        assert_eq!(check(HIGH_PERFORMANCE, &schemes()).status, Status::Ok);
        assert!(check(BALANCED, &schemes()).summary.contains("Balanced"));
    }
}
