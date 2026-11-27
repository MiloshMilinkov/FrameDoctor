//! Rules for background apps Session Mode may close: how to close them politely,
//! how to reopen them, and which ones are game launchers.

use serde::{Deserialize, Serialize};

use crate::library::Launcher;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum CloseMethod {
    /// Post WM_CLOSE to its top-level windows and wait.
    Windows,
    /// Run the app's own exe with these arguments (its documented way to quit).
    Command { args: Vec<String> },
    /// No polite way to close it; Session Mode won't offer it.
    Unsupported,
}

/// How to close an app politely. Apps with windows get WM_CLOSE; tray-only apps need a
/// known command; anything else can't be closed safely.
pub fn close_method(exe_name: &str, has_windows: bool) -> CloseMethod {
    if has_windows {
        return CloseMethod::Windows;
    }
    match exe_name.to_lowercase().as_str() {
        "onedrive.exe" => CloseMethod::Command { args: vec!["/shutdown".into()] },
        _ => CloseMethod::Unsupported,
    }
}

/// Arguments to reopen an app the way it normally starts (in the background for sync apps).
pub fn reopen_args(exe_name: &str) -> Vec<String> {
    match exe_name.to_lowercase().as_str() {
        "onedrive.exe" => vec!["/background".into()],
        _ => Vec::new(),
    }
}

/// FrameDoctor itself and its PresentMon sidecar: never offered for closing and never a stutter cause.
pub fn is_own_tool(exe_name: &str) -> bool {
    let n = exe_name.to_lowercase();
    n.starts_with("presentmon") || n == "framedoctor.exe"
}

/// The launcher an exe belongs to, if it is one. Launchers without a library parser map to `User`.
pub fn launcher_of(exe_name: &str) -> Option<Launcher> {
    match exe_name.to_lowercase().as_str() {
        "steam.exe" | "steamwebhelper.exe" => Some(Launcher::Steam),
        "epicgameslauncher.exe" => Some(Launcher::Epic),
        "galaxyclient.exe" => Some(Launcher::Gog),
        "xboxpcapp.exe" => Some(Launcher::Xbox),
        "eadesktop.exe" | "ealauncher.exe" | "ubisoftconnect.exe" | "upc.exe" | "battle.net.exe" | "rockstarlauncher.exe" => {
            Some(Launcher::User)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Launcher;

    #[test]
    fn onedrive_close_method() {
        assert_eq!(close_method("OneDrive.exe", false), CloseMethod::Command { args: vec!["/shutdown".into()] });
        assert_eq!(reopen_args("onedrive.exe"), vec!["/background".to_string()]);
        assert_eq!(close_method("mystery.exe", false), CloseMethod::Unsupported);
        assert_eq!(close_method("Dropbox.exe", true), CloseMethod::Windows);
        assert!(reopen_args("Dropbox.exe").is_empty());
    }

    #[test]
    fn launchers_known() {
        assert_eq!(launcher_of("steam.exe"), Some(Launcher::Steam));
        assert_eq!(launcher_of("EpicGamesLauncher.exe"), Some(Launcher::Epic));
        assert_eq!(launcher_of("GalaxyClient.exe"), Some(Launcher::Gog));
        for name in ["EADesktop.exe", "UbisoftConnect.exe", "upc.exe", "Battle.net.exe"] {
            assert!(launcher_of(name).is_some(), "{name}");
        }
        assert_eq!(launcher_of("OneDrive.exe"), None);
    }
}
