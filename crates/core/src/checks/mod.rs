//! Health Check: each check turns probe data into results with a fix or steps.

pub mod display;
pub mod gpu;
pub mod power;
pub mod ram;
pub mod registry;
pub mod storage;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::library::detect;
use crate::model::{Hive, KnownGame};
use crate::path::norm;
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
/// `seen` are games Session Mode has seen running; `user_paths` are the user's game folders/exes.
pub fn run_all(p: &dyn SystemProbe, seen: &[KnownGame], user_paths: &[PathBuf]) -> Vec<CheckResult> {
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
    out.push(one("vrr", "Variable refresh rate (G-Sync / FreeSync)", p.reg_string(Hive::CurrentUser, DX_PREFS_KEY, DX_GLOBAL_VALUE).map(registry::vrr)));
    out.push(registry::dnd());

    let libs = p.libraries();
    let hags_registry = p.reg_dword(Hive::LocalMachine, HAGS_KEY, "HwSchMode").ok().flatten();
    match p.gpus() {
        Ok(gpus) => {
            out.push(gpu::hags(&gpus, hags_registry));
            if gpu::is_hybrid(&gpus) {
                let prefs = p.reg_string_values(Hive::CurrentUser, DX_PREFS_KEY).unwrap_or_default();
                let known = detect::known_games(libs.as_deref().unwrap_or(&[]), seen, user_paths, &prefs);
                let games: Vec<(KnownGame, Option<String>)> = known
                    .into_iter()
                    .map(|g| {
                        let exe = norm(&g.exe);
                        let v = prefs.iter().find(|(name, _)| norm(Path::new(name)) == exe).map(|(_, v)| v.clone());
                        (g, v)
                    })
                    .collect();
                out.extend(gpu::gpu_pref_checks(&gpus, &games));
            }
            out.push(gpu::rebar(&gpus));
            out.extend(gpu::driver_age(&gpus, p.today()));
        }
        Err(e) => {
            out.push(registry::hags(hags_registry));
            out.push(CheckResult::error("gpu", "Graphics card", &e));
        }
    }
    out.extend(many("pcie", "PCIe link", p.pcie_links().map(|l| gpu::pcie(&l))));
    out.extend(many("hdd", "Game storage", libs.map(|libs| storage::check(&libs, &|c| p.drive_media(c)))));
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
    fn run_all_includes_gpu_checks() {
        use crate::model::{GpuAdapter, PcieLink};
        let gpu = |name: &str, vendor, vram: u64, uma| GpuAdapter {
            name: name.into(),
            vendor_id: vendor,
            luid: 1,
            dedicated_vram: vram,
            uma: Some(uma),
            upload_heap: Some(true),
            driver_version: None,
            driver_date: None,
            hags_supported: None,
            hags_enabled: None,
        };
        let exe = r"E:\Games\Foo\foo.exe";
        let p = FakeProbe {
            gpus: vec![gpu("iGPU", 0x8086, 0, true), gpu("dGPU", 0x10de, 8 << 30, false)],
            pcie: vec![PcieLink { gpu: "dGPU".into(), current_width: 16, max_width: 16, current_gen: 1, max_gen: 4 }],
            strings: vec![(Hive::CurrentUser, DX_PREFS_KEY.into(), exe.into(), "GpuPreference=1;".into())],
            ..Default::default()
        };
        let known = vec![KnownGame { name: "Foo".into(), exe: exe.into(), install_dir: r"E:\Games\Foo".into() }];
        let results = run_all(&p, &known, &[]);
        assert!(results.iter().any(|r| r.id == "rebar" && r.status == Status::Ok));
        assert!(results.iter().any(|r| r.id.starts_with("driver_age:")));
        assert!(results.iter().any(|r| r.id.starts_with("pcie:")));
        let pref = results.iter().find(|r| r.id.starts_with("gpu_pref:")).expect("gpu_pref result");
        assert_eq!(pref.status, Status::Warn);
    }

    #[test]
    fn run_all_finds_games_from_gpu_prefs_and_user_paths() {
        use crate::library::{Launcher, Library};
        use crate::model::GpuAdapter;
        let gpu = |vendor, uma| GpuAdapter {
            name: format!("gpu{vendor}"),
            vendor_id: vendor,
            luid: 1,
            dedicated_vram: 0,
            uma: Some(uma),
            upload_heap: None,
            driver_version: None,
            driver_date: None,
            hags_supported: None,
            hags_enabled: None,
        };
        let steam_exe = r"E:\SteamLibrary\steamapps\common\Wildlands\GRW.exe";
        let p = FakeProbe {
            gpus: vec![gpu(0x8086, true), gpu(0x10de, false)],
            libraries: vec![Library { launcher: Launcher::Steam, root: r"E:\SteamLibrary\steamapps\common".into(), games: vec![] }],
            strings: vec![(Hive::CurrentUser, DX_PREFS_KEY.into(), steam_exe.into(), "AppStatus=0;".into())],
            ..Default::default()
        };
        let user = [PathBuf::from(r"C:\Tools\FakeGame\fake_game.exe")];
        let results = run_all(&p, &[], &user);
        let prefs: Vec<&str> = results.iter().filter(|r| r.id.starts_with("gpu_pref:")).map(|r| r.id.as_str()).collect();
        assert_eq!(prefs.len(), 2, "{prefs:?}");
        assert!(prefs.iter().any(|id| id.ends_with("GRW.exe")));
        assert!(prefs.iter().any(|id| id.ends_with("fake_game.exe")));
    }

    #[test]
    fn run_all_includes_hdd_check() {
        use crate::library::{Game, Launcher, Library};
        use crate::model::MediaType;
        let p = FakeProbe {
            libraries: vec![Library {
                launcher: Launcher::Steam,
                root: r"E:\SteamLibrary\steamapps\common".into(),
                games: vec![Game { name: "Wildlands".into(), install_dir: r"E:\SteamLibrary\steamapps\common\Wildlands".into(), exe: None, launcher: Launcher::Steam }],
            }],
            media: vec![('E', MediaType::Hdd)],
            ..Default::default()
        };
        let results = run_all(&p, &[], &[]);
        let hdd = results.iter().find(|r| r.id.starts_with("hdd:")).expect("hdd result");
        assert_eq!(hdd.status, Status::Warn);
    }

    #[test]
    fn result_serialises_with_kind_tags() {
        let r = registry::game_mode(Some(0));
        let json = serde_json::to_string(&r).unwrap();
        assert!(json.contains("\"status\":\"Warn\""), "{json}");
        assert!(json.contains("\"kind\":\"Fix\""), "{json}");
    }
}
