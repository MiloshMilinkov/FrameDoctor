//! Is this exe a game, and which one? Plus the list of game exes FrameDoctor knows for sure.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::library::{Launcher, Library};
use crate::model::KnownGame;
use crate::path::{clean, is_under, norm};

/// A running (or seen) game: identity is its install folder, not its exe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameRef {
    pub name: String,
    pub install_dir: PathBuf,
    pub exe: PathBuf,
    pub launcher: Launcher,
}

/// Uninstallers, crash reporters and redistributable installers that live in game folders.
pub fn is_helper_exe(file_name: &str) -> bool {
    let n = file_name.to_lowercase();
    n.starts_with("unins")
        || n.contains("crash")
        || n.starts_with("vc_redist")
        || n == "dxsetup.exe"
        || n.starts_with("ue4prereqsetup")
        || n.starts_with("ueprereqsetup")
}

fn is_exe_path(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

fn folder_name(p: &Path) -> String {
    p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string())
}

/// For an exe under `root`, the game folder: `root` + the first path component below it,
/// in the exe's original spelling. An exe directly in `root` gives `root` itself.
fn game_dir_under(exe: &Path, root: &Path) -> Option<PathBuf> {
    if !is_under(exe, root) || norm(exe) == norm(root) {
        return None;
    }
    let depth = norm(root).split('\\').count();
    let original = exe.to_string_lossy().replace('/', "\\");
    let original = original.strip_prefix(r"\\?\").unwrap_or(&original).to_string();
    let parts: Vec<&str> = original.split('\\').collect();
    // parts[depth] is the first component below root; if it's the exe itself, the game is root.
    if parts.len() <= depth + 1 {
        Some(root.to_path_buf())
    } else {
        Some(root.join(parts[depth]))
    }
}

/// The game `exe` belongs to, if it is under a known game folder, a library root,
/// or a user path (a folder, or an exact exe). Helper exes are never games.
pub fn game_for_exe(exe: &Path, libs: &[Library], user_paths: &[PathBuf]) -> Option<GameRef> {
    let exe = &clean(exe);
    let file = exe.file_name()?.to_string_lossy().to_string();
    if is_helper_exe(&file) {
        return None;
    }
    let make = |name: String, install_dir: PathBuf, launcher| Some(GameRef { name, install_dir, exe: exe.to_path_buf(), launcher });

    let best = libs
        .iter()
        .flat_map(|l| l.games.iter())
        .filter(|g| is_under(exe, &g.install_dir))
        .max_by_key(|g| norm(&g.install_dir).len());
    if let Some(g) = best {
        return make(g.name.clone(), g.install_dir.clone(), g.launcher);
    }
    for lib in libs {
        if let Some(dir) = game_dir_under(exe, &lib.root) {
            return make(folder_name(&dir), dir, lib.launcher);
        }
    }
    for user in user_paths {
        if is_exe_path(user) {
            if norm(user) == norm(exe) {
                let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
                let name = exe.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                return make(name, dir, Launcher::User);
            }
        } else if let Some(dir) = game_dir_under(exe, user) {
            return make(folder_name(&dir), dir, Launcher::User);
        }
    }
    None
}

/// True when `other_exe` belongs to the same game (it lives under the game's install folder).
pub fn same_game(game: &GameRef, other_exe: &Path) -> bool {
    is_under(other_exe, &game.install_dir)
}

fn push_unique(out: &mut Vec<KnownGame>, k: KnownGame) {
    if !out.iter().any(|o| norm(&o.exe) == norm(&k.exe)) {
        out.push(k);
    }
}

/// Game exes FrameDoctor knows for sure (spec check 3): exes named by launcher manifests,
/// games seen running, exes the user listed, and existing `UserGpuPreferences` values
/// whose path is a game. Steam folders are never scanned for exes.
pub fn known_games(
    libs: &[Library],
    seen: &[KnownGame],
    user_paths: &[PathBuf],
    pref_values: &[(String, String)],
) -> Vec<KnownGame> {
    let mut out = Vec::new();
    for g in libs.iter().flat_map(|l| l.games.iter()) {
        if let Some(exe) = &g.exe {
            push_unique(&mut out, KnownGame { name: g.name.clone(), exe: exe.clone(), install_dir: g.install_dir.clone() });
        }
    }
    for s in seen {
        push_unique(&mut out, s.clone());
    }
    for u in user_paths.iter().filter(|u| is_exe_path(u)) {
        let name = u.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let dir = u.parent().map(Path::to_path_buf).unwrap_or_default();
        push_unique(&mut out, KnownGame { name, exe: u.clone(), install_dir: dir });
    }
    for (value_name, _) in pref_values {
        let exe = Path::new(value_name);
        if !is_exe_path(exe) {
            continue;
        }
        if let Some(g) = game_for_exe(exe, libs, &[]) {
            push_unique(&mut out, KnownGame { name: g.name, exe: exe.to_path_buf(), install_dir: g.install_dir });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Game, Launcher, Library};
    use crate::model::KnownGame;
    use crate::path::norm;
    use std::path::{Path, PathBuf};

    fn steam_lib() -> Library {
        Library {
            launcher: Launcher::Steam,
            root: PathBuf::from(r"E:\SteamLibrary\steamapps\common"),
            games: vec![
                Game {
                    name: "Ghost Recon Wildlands".into(),
                    install_dir: PathBuf::from(r"E:\SteamLibrary\steamapps\common\Wildlands"),
                    exe: None,
                    launcher: Launcher::Steam,
                },
                Game {
                    name: "Assassin's Creed Mirage".into(),
                    install_dir: PathBuf::from(r"E:\SteamLibrary\steamapps\common\Assassin's Creed Mirage"),
                    exe: None,
                    launcher: Launcher::Steam,
                },
            ],
        }
    }

    fn epic_lib() -> Library {
        Library {
            launcher: Launcher::Epic,
            root: PathBuf::from(r"D:\Epic Games"),
            games: vec![Game {
                name: "Alan Wake 2".into(),
                install_dir: PathBuf::from(r"D:\Epic Games\AlanWake2"),
                exe: Some(PathBuf::from(r"D:\Epic Games\AlanWake2\AlanWake2.exe")),
                launcher: Launcher::Epic,
            }],
        }
    }

    #[test]
    fn detects_steam_game_install_dir() {
        let g = game_for_exe(Path::new(r"E:\SteamLibrary\steamapps\common\Wildlands\GRW.exe"), &[steam_lib()], &[]).unwrap();
        assert_eq!(norm(&g.install_dir), r"e:\steamlibrary\steamapps\common\wildlands");
        assert_eq!(g.name, "Ghost Recon Wildlands");
        assert_eq!(g.launcher, Launcher::Steam);
    }

    #[test]
    fn unlisted_folder_under_library_root_is_a_game() {
        let g = game_for_exe(Path::new(r"E:\SteamLibrary\steamapps\common\NewGame\bin\x64\NewGame.exe"), &[steam_lib()], &[]).unwrap();
        assert_eq!(norm(&g.install_dir), r"e:\steamlibrary\steamapps\common\newgame");
        assert_eq!(g.name, "NewGame");
    }

    #[test]
    fn detects_with_odd_paths() {
        let g = game_for_exe(
            Path::new(r"\\?\E:/steamlibrary/STEAMAPPS/common/Assassin's Creed Mirage/ACMirage.exe"),
            &[steam_lib()],
            &[],
        )
        .unwrap();
        assert_eq!(g.name, "Assassin's Creed Mirage");
        let user = [PathBuf::from(r"D:\Igre\Miloš")];
        let g = game_for_exe(Path::new(r"d:\igre\MILOŠ\Neka Igra\igra.exe"), &[], &user).unwrap();
        assert_eq!(norm(&g.install_dir), r"d:\igre\miloš\neka igra");
        assert_eq!(g.launcher, Launcher::User);
    }

    #[test]
    fn excludes_helpers() {
        let base = r"E:\SteamLibrary\steamapps\common\Wildlands\";
        for name in ["unins000.exe", "UnityCrashHandler64.exe", "vc_redist.x64.exe", "UE4PrereqSetup_x64.exe", "dxsetup.exe", "CrashReportClient.exe"] {
            assert!(is_helper_exe(name), "{name}");
            assert!(game_for_exe(&PathBuf::from(format!("{base}{name}")), &[steam_lib()], &[]).is_none(), "{name}");
        }
        assert!(!is_helper_exe("GRW.exe"));
    }

    #[test]
    fn outside_libraries_none() {
        assert!(game_for_exe(Path::new(r"C:\Windows\notepad.exe"), &[steam_lib(), epic_lib()], &[]).is_none());
    }

    #[test]
    fn epic_game_matches_its_install_dir() {
        let g = game_for_exe(Path::new(r"D:\Epic Games\AlanWake2\AlanWake2.exe"), &[epic_lib()], &[]).unwrap();
        assert_eq!(g.name, "Alan Wake 2");
        assert_eq!(g.launcher, Launcher::Epic);
    }

    #[test]
    fn user_exe_entry() {
        let user = [PathBuf::from(r"C:\Tools\FakeGame\fake_game.exe")];
        let g = game_for_exe(Path::new(r"c:\tools\fakegame\FAKE_GAME.exe"), &[], &user).unwrap();
        assert_eq!(norm(&g.install_dir), r"c:\tools\fakegame");
        assert!(game_for_exe(Path::new(r"C:\Tools\FakeGame\other.exe"), &[], &user).is_none());
    }

    #[test]
    fn same_game_launcher_handoff() {
        let g = game_for_exe(Path::new(r"E:\SteamLibrary\steamapps\common\Wildlands\Launcher.exe"), &[steam_lib()], &[]).unwrap();
        assert!(same_game(&g, Path::new(r"E:\SteamLibrary\steamapps\common\Wildlands\bin\GRW.exe")));
        assert!(!same_game(&g, Path::new(r"E:\SteamLibrary\steamapps\common\WildlandsX\a.exe")));
    }

    #[test]
    fn known_games_sources() {
        let prefs = vec![
            (r"E:\SteamLibrary\steamapps\common\Wildlands\GRW.exe".to_string(), "AppStatus=0;".to_string()),
            (r"C:\Windows\notepad.exe".to_string(), "GpuPreference=2;".to_string()),
            ("DirectXUserGlobalSettings".to_string(), "VRROptimizeEnable=1;".to_string()),
        ];
        let seen_game = KnownGame {
            name: "Alan Wake 2".into(),
            exe: PathBuf::from(r"d:\epic games\alanwake2\ALANWAKE2.exe"),
            install_dir: PathBuf::from(r"D:\Epic Games\AlanWake2"),
        };
        let known = known_games(&[steam_lib(), epic_lib()], &[seen_game.clone(), seen_game], &[], &prefs);
        let mut exes: Vec<String> = known.iter().map(|k| norm(&k.exe)).collect();
        exes.sort();
        assert_eq!(
            exes,
            vec![
                r"d:\epic games\alanwake2\alanwake2.exe".to_string(),
                r"e:\steamlibrary\steamapps\common\wildlands\grw.exe".to_string(),
            ]
        );
        let grw = known.iter().find(|k| norm(&k.exe).ends_with("grw.exe")).unwrap();
        assert_eq!(grw.name, "Ghost Recon Wildlands");
    }

    #[test]
    fn known_games_include_user_exes() {
        let user = [PathBuf::from(r"C:\Tools\FakeGame\fake_game.exe"), PathBuf::from(r"D:\Igre")];
        let known = known_games(&[], &[], &user, &[]);
        assert_eq!(known.len(), 1);
        assert_eq!(known[0].name, "fake_game");
    }
}
