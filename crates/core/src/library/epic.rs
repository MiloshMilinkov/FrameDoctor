//! Epic Games Launcher: `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item`.

use std::path::PathBuf;

use crate::library::{Game, Launcher};
use crate::path::clean;

/// A game from one Epic manifest (JSON). Needs `InstallLocation`; the exe is
/// `InstallLocation` + `LaunchExecutable` when the manifest names one.
pub fn parse_item(json: &str) -> Option<Game> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let install = v.get("InstallLocation")?.as_str()?.trim();
    if install.is_empty() {
        return None;
    }
    let install_dir = PathBuf::from(install);
    let exe = v
        .get("LaunchExecutable")
        .and_then(|e| e.as_str())
        .filter(|e| !e.trim().is_empty())
        .map(|e| clean(&install_dir.join(e)));
    let name = v
        .get("DisplayName")
        .and_then(|n| n.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| install_dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default());
    Some(Game { name, install_dir, exe, launcher: Launcher::Epic })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Launcher;
    use std::path::PathBuf;

    #[test]
    fn epic_item() {
        let g = parse_item(include_str!("../../tests/fixtures/epic.item")).unwrap();
        assert_eq!(g.name, "Alan Wake 2");
        assert_eq!(g.install_dir, PathBuf::from(r"D:\Epic Games\AlanWake2"));
        assert_eq!(g.exe, Some(PathBuf::from(r"D:\Epic Games\AlanWake2\Binaries\AlanWake2.exe")));
        assert_eq!(g.launcher, Launcher::Epic);
        assert!(parse_item("{ not json").is_none());
        assert!(parse_item("{\"DisplayName\": \"x\"}").is_none(), "needs InstallLocation");
    }
}
