//! Health Check: each check turns probe data into results with a fix or steps.

pub mod display;
pub mod power;
pub mod ram;
pub mod registry;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{Hive, KnownGame};
use crate::setting::Setting;
use crate::traits::{ProbeError, SystemProbe};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    /// Nothing lost.
    Ok,
    /// A real loss was found.
    Warn,
    /// Worth knowing, or FrameDoctor can't tell.
    Info,
    /// Can't be detected; steps only.
    Manual,
    /// The query failed.
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Action {
    /// FrameDoctor can apply this setting and undo it.
    Fix { label: String, after: Setting },
    /// The user does it (BIOS, driver panel, launcher, Windows Settings).
    Steps { text: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckResult {
    /// Stable id; checks with several results append `:<subject>`.
    pub id: String,
    pub title: String,
    pub status: Status,
    pub summary: String,
    pub why: String,
    pub evidence: Vec<String>,
    pub actions: Vec<Action>,
}

impl CheckResult {
    pub fn new(id: impl Into<String>, title: impl Into<String>, status: Status, summary: impl Into<String>) -> Self {
        CheckResult {
            id: id.into(),
            title: title.into(),
            status,
            summary: summary.into(),
            why: String::new(),
            evidence: Vec::new(),
            actions: Vec::new(),
        }
    }

    pub fn why(mut self, why: impl Into<String>) -> Self {
        self.why = why.into();
        self
    }

    pub fn evidence(mut self, line: impl Into<String>) -> Self {
        self.evidence.push(line.into());
        self
    }

    pub fn fix(mut self, label: impl Into<String>, after: Setting) -> Self {
        self.actions.push(Action::Fix { label: label.into(), after });
        self
    }

    pub fn steps(mut self, text: impl Into<String>) -> Self {
        self.actions.push(Action::Steps { text: text.into() });
        self
    }

    /// The result shown when a probe query fails.
    pub fn error(id: &str, title: &str, e: &ProbeError) -> Self {
        CheckResult::new(id, title, Status::Error, format!("Couldn't read this: {e}"))
    }
}

pub const GAMEBAR_KEY: &str = r"Software\Microsoft\GameBar";
pub const HAGS_KEY: &str = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
pub const DX_PREFS_KEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
pub const DX_GLOBAL_VALUE: &str = "DirectXUserGlobalSettings";

fn many(id: &str, title: &str, r: Result<Vec<CheckResult>, ProbeError>) -> Vec<CheckResult> {
    r.unwrap_or_else(|e| vec![CheckResult::error(id, title, &e)])
}

fn one(id: &str, title: &str, r: Result<CheckResult, ProbeError>) -> CheckResult {
    r.unwrap_or_else(|e| CheckResult::error(id, title, &e))
}

/// Runs every check. A failed query becomes one `Error` result; the rest still run.
pub fn run_all(p: &dyn SystemProbe, _known: &[KnownGame], _user_paths: &[PathBuf]) -> Vec<CheckResult> {
    let mut out = Vec::new();
    out.extend(many("refresh_rate", "Refresh rate", p.displays().map(|d| display::check(&d))));
    out.extend(many("ram_speed", "RAM speed", p.memory_modules().map(|m| ram::check(&m))));
    out.push(one(
        "power_plan",
        "Power plan",
        p.power_schemes().map(|(active, all)| power::check(&active, &all)),
    ));
    out.push(one(
        "game_mode",
        "Game Mode",
        p.reg_dword(Hive::CurrentUser, GAMEBAR_KEY, "AutoGameModeEnabled").map(registry::game_mode),
    ));
    out.push(one("hags", "Hardware-accelerated GPU scheduling", p.reg_dword(Hive::LocalMachine, HAGS_KEY, "HwSchMode").map(registry::hags)));
    out.push(one("vrr", "Variable refresh rate (G-Sync / FreeSync)", p.reg_string(Hive::CurrentUser, DX_PREFS_KEY, DX_GLOBAL_VALUE).map(registry::vrr)));
    out.push(registry::dnd());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::FakeProbe;

    #[test]
    fn probe_error_becomes_error_result() {
        let mut p = FakeProbe::default();
        p.fail.push("displays");
        let results = run_all(&p, &[], &[]);
        let e = results.iter().find(|r| r.id == "refresh_rate").expect("error result for displays");
        assert_eq!(e.status, Status::Error);
        assert!(e.summary.contains("fake displays failure"));
        // The other checks still ran.
        assert!(results.iter().any(|r| r.id == "power_plan"));
        assert!(results.iter().any(|r| r.id == "game_mode"));
        assert!(results.iter().any(|r| r.id == "ram_speed"));
    }

    #[test]
    fn result_serialises_with_kind_tags() {
        let r = registry::game_mode(Some(0));
        let json = serde_json::to_string(&r).unwrap();
        assert!(json.contains("\"status\":\"Warn\""), "{json}");
        assert!(json.contains("\"kind\":\"Fix\""), "{json}");
    }
}
