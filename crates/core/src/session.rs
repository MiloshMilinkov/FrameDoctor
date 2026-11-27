//! Session Mode settings, per-game profiles, and planning what a session changes.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::apps::{CloseMethod, close_method, launcher_of, reopen_args};
use crate::checks::power::{HIGH_PERFORMANCE, ULTIMATE};
use crate::library::Launcher;
use crate::library::detect::GameRef;
use crate::model::{KnownGame, PowerScheme};
use crate::path::norm;
use crate::setting::Setting;

/// A background app the user picked, by exe name (and full path once seen).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRef {
    pub exe_name: String,
    #[serde(default)]
    pub exe: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Switch to Ultimate / High performance while the game runs.
    pub raise_power_plan: bool,
    /// Apps to close politely and reopen afterwards.
    pub close_apps: Vec<AppRef>,
    /// Record frame times with Stutter Detective.
    pub record: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Profile { raise_power_plan: true, close_apps: Vec::new(), record: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameOverride {
    pub enabled: bool,
    #[serde(default)]
    pub profile: Option<Profile>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Global Session Mode switch (off by default).
    pub session_mode: bool,
    pub default_profile: Profile,
    /// Keyed by the game's normalised install folder.
    pub overrides: BTreeMap<String, GameOverride>,
    /// The user's own game folders or exes.
    pub user_paths: Vec<PathBuf>,
    /// Games Session Mode has seen running.
    pub known_games: Vec<KnownGame>,
    /// Start FrameDoctor in the tray when Windows starts.
    pub autostart: bool,
}

/// A process with an exe path; `has_windows` when it owns a visible top-level window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningApp {
    pub pid: u32,
    pub exe: PathBuf,
    pub exe_name: String,
    pub has_windows: bool,
}

/// The profile to apply for `game`, or `None` when Session Mode is off or the game is switched off.
pub fn profile_for(s: &Settings, game: &GameRef) -> Option<Profile> {
    if !s.session_mode {
        return None;
    }
    match s.overrides.get(&norm(&game.install_dir)) {
        Some(o) if !o.enabled => None,
        Some(o) => Some(o.profile.clone().unwrap_or_else(|| s.default_profile.clone())),
        None => Some(s.default_profile.clone()),
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanOutcome {
    /// The `after` settings to apply, in order.
    pub settings: Vec<Setting>,
    /// Things skipped, in words for the user.
    pub notes: Vec<String>,
}

fn performance_scheme(schemes: &[PowerScheme]) -> Option<&PowerScheme> {
    let is = |s: &&PowerScheme, guid: &str, word: &str| s.guid.eq_ignore_ascii_case(guid) || s.name.to_lowercase().contains(word);
    schemes.iter().find(|s| is(s, ULTIMATE, "ultimate")).or_else(|| schemes.iter().find(|s| is(s, HIGH_PERFORMANCE, "high performance")))
}

/// What a session for `game` should change, given what is running now.
pub fn plan(profile: &Profile, game: &GameRef, active_scheme: &str, schemes: &[PowerScheme], running: &[RunningApp]) -> PlanOutcome {
    let mut out = PlanOutcome::default();
    if profile.raise_power_plan {
        match performance_scheme(schemes) {
            Some(s) if s.guid.eq_ignore_ascii_case(active_scheme) => {}
            Some(s) => out.settings.push(Setting::PowerScheme { guid: s.guid.clone() }),
            None => out.notes.push("This PC has no High performance power plan, so the plan was left as it is.".into()),
        }
    }
    for pick in &profile.close_apps {
        let instances: Vec<&RunningApp> = running.iter().filter(|r| r.exe_name.eq_ignore_ascii_case(&pick.exe_name)).collect();
        let Some(first) = instances.first() else { continue };
        if let Some(l) = launcher_of(&pick.exe_name)
            && (l == game.launcher || game.launcher == Launcher::User)
        {
            out.notes.push(format!("Left {} running: {} may need its launcher.", pick.exe_name, game.name));
            continue;
        }
        let has_windows = instances.iter().any(|r| r.has_windows);
        if close_method(&pick.exe_name, has_windows) == CloseMethod::Unsupported {
            out.notes.push(format!("Left {} running: it has no window and no safe way to close it.", pick.exe_name));
            continue;
        }
        let after = Setting::AppRunning { exe: first.exe.clone(), args: reopen_args(&pick.exe_name), running: false };
        if !out.settings.iter().any(|s| s.same_target(&after)) {
            out.settings.push(after);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::power::{BALANCED, HIGH_PERFORMANCE, ULTIMATE};
    use crate::library::Launcher;
    use crate::library::detect::GameRef;
    use crate::model::PowerScheme;
    use crate::path::norm;
    use crate::setting::Setting;
    use std::path::PathBuf;

    fn game(launcher: Launcher) -> GameRef {
        GameRef {
            name: "Wildlands".into(),
            install_dir: PathBuf::from(r"E:\SteamLibrary\steamapps\common\Wildlands"),
            exe: PathBuf::from(r"E:\SteamLibrary\steamapps\common\Wildlands\GRW.exe"),
            launcher,
        }
    }

    fn scheme(guid: &str, name: &str) -> PowerScheme {
        PowerScheme { guid: guid.into(), name: name.into() }
    }

    fn app(name: &str, has_windows: bool) -> RunningApp {
        RunningApp { pid: 1, exe: PathBuf::from(format!(r"C:\Apps\{name}")), exe_name: name.into(), has_windows }
    }

    fn pick(names: &[&str]) -> Vec<AppRef> {
        names.iter().map(|n| AppRef { exe_name: (*n).into(), exe: None }).collect()
    }

    #[test]
    fn profile_off_by_default() {
        let mut s = Settings::default();
        assert!(profile_for(&s, &game(Launcher::Steam)).is_none());
        s.session_mode = true;
        assert_eq!(profile_for(&s, &game(Launcher::Steam)), Some(s.default_profile.clone()));
        s.overrides.insert(norm(&game(Launcher::Steam).install_dir), GameOverride { enabled: false, profile: None });
        assert!(profile_for(&s, &game(Launcher::Steam)).is_none());
        let custom = Profile { raise_power_plan: false, close_apps: pick(&["Dropbox.exe"]), record: true };
        s.overrides.insert(norm(&game(Launcher::Steam).install_dir), GameOverride { enabled: true, profile: Some(custom.clone()) });
        assert_eq!(profile_for(&s, &game(Launcher::Steam)), Some(custom));
    }

    #[test]
    fn default_profile_raises_power_only() {
        let p = Profile::default();
        assert!(p.raise_power_plan);
        assert!(p.close_apps.is_empty());
        assert!(!p.record);
    }

    #[test]
    fn plan_raises_to_high_performance() {
        let p = Profile::default();
        let g = game(Launcher::Steam);
        let all = vec![scheme(BALANCED, "Balanced"), scheme(HIGH_PERFORMANCE, "High performance"), scheme(ULTIMATE, "Ultimate Performance")];
        assert_eq!(plan(&p, &g, BALANCED, &all, &[]).settings, vec![Setting::PowerScheme { guid: ULTIMATE.into() }]);
        let no_ult = &all[..2];
        assert_eq!(plan(&p, &g, BALANCED, no_ult, &[]).settings, vec![Setting::PowerScheme { guid: HIGH_PERFORMANCE.into() }]);
        let none = plan(&p, &g, BALANCED, &all[..1], &[]);
        assert!(none.settings.is_empty());
        assert_eq!(none.notes.len(), 1);
        assert!(plan(&p, &g, ULTIMATE, &all, &[]).settings.is_empty(), "already active");
    }

    #[test]
    fn plan_ultimate_by_name() {
        let all = vec![scheme(BALANCED, "Balanced"), scheme("fc2d9fec-7fd5-4dfb-89c1-4988851a814c", "Ultimate Performance")];
        let out = plan(&Profile::default(), &game(Launcher::Steam), BALANCED, &all, &[]);
        assert_eq!(out.settings, vec![Setting::PowerScheme { guid: "fc2d9fec-7fd5-4dfb-89c1-4988851a814c".into() }]);
    }

    #[test]
    fn plan_closes_running_picked_apps_only() {
        let p = Profile { raise_power_plan: false, close_apps: pick(&["OneDrive.exe", "Dropbox.exe"]), record: false };
        let running = vec![app("OneDrive.exe", false), app("notepad.exe", true)];
        let out = plan(&p, &game(Launcher::Steam), BALANCED, &[], &running);
        assert_eq!(
            out.settings,
            vec![Setting::AppRunning { exe: PathBuf::from(r"C:\Apps\OneDrive.exe"), args: vec!["/background".into()], running: false }]
        );
    }

    #[test]
    fn plan_closes_each_exe_once() {
        let p = Profile { raise_power_plan: false, close_apps: pick(&["chrome.exe"]), record: false };
        let running = vec![app("chrome.exe", false), app("chrome.exe", true), app("chrome.exe", false)];
        let out = plan(&p, &game(Launcher::Steam), BALANCED, &[], &running);
        assert_eq!(out.settings.len(), 1);
        assert!(out.notes.is_empty(), "one instance has windows, so it can be closed: {:?}", out.notes);
    }

    #[test]
    fn plan_never_closes_games_launcher() {
        let p = Profile { raise_power_plan: false, close_apps: pick(&["steam.exe", "EpicGamesLauncher.exe"]), record: false };
        let running = vec![app("steam.exe", true), app("EpicGamesLauncher.exe", true)];
        let out = plan(&p, &game(Launcher::Steam), BALANCED, &[], &running);
        assert_eq!(out.settings.len(), 1, "Epic may close while a Steam game runs");
        assert!(out.notes.iter().any(|n| n.contains("steam.exe")));
        let user_game = plan(&p, &game(Launcher::User), BALANCED, &[], &running);
        assert!(user_game.settings.is_empty(), "for user-added games any launcher may be the game's");
    }

    #[test]
    fn plan_skips_unsupported_apps() {
        let p = Profile { raise_power_plan: false, close_apps: pick(&["mystery.exe"]), record: false };
        let out = plan(&p, &game(Launcher::Steam), BALANCED, &[], &[app("mystery.exe", false)]);
        assert!(out.settings.is_empty());
        assert!(out.notes.iter().any(|n| n.contains("mystery.exe")));
    }

    #[test]
    fn settings_tolerate_missing_fields() {
        let s: Settings = serde_json::from_str("{\"session_mode\": true}").unwrap();
        assert!(s.session_mode);
        assert!(s.default_profile.raise_power_plan);
    }
}
