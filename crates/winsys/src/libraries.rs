//! Finds game libraries on disk: Steam, Epic, GOG, the Xbox app, and the user's folders.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use framedoctor_core::library::{Game, Launcher, Library, epic, steam, xbox};
use framedoctor_core::model::Hive;
use framedoctor_core::path::norm;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows::core::PCWSTR;

use crate::registry;
use crate::wide::to_wide;

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|it| it.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default()
}

fn folder_name(p: &Path) -> String {
    p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()
}

fn steam() -> Vec<Library> {
    let Ok(Some(steam_path)) = registry::get_string(Hive::CurrentUser, r"Software\Valve\Steam", "SteamPath") else {
        return Vec::new();
    };
    let steam_path = PathBuf::from(steam_path.replace('/', "\\"));
    let Ok(vdf) = fs::read_to_string(steam_path.join(r"steamapps\libraryfolders.vdf")) else {
        return Vec::new();
    };
    steam::library_paths(&vdf)
        .into_iter()
        .map(|lib| {
            let apps = lib.join("steamapps");
            let root = apps.join("common");
            let games = fs::read_dir(&apps)
                .map(|it| {
                    it.flatten()
                        .map(|e| e.path())
                        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("appmanifest_")))
                        .filter_map(|p| fs::read_to_string(p).ok())
                        .filter_map(|text| steam::app_manifest(&text))
                        // Steam's shared redistributables folder is not a game.
                        .filter(|(_, dir)| !dir.eq_ignore_ascii_case("Steamworks Shared"))
                        .map(|(name, dir)| Game { name, install_dir: root.join(dir), exe: None, launcher: Launcher::Steam })
                        .filter(|g| g.install_dir.is_dir())
                        .collect()
                })
                .unwrap_or_default();
            Library { launcher: Launcher::Steam, root, games }
        })
        .collect()
}

/// Groups games into one library per parent folder (Epic and GOG install anywhere).
fn by_parent(launcher: Launcher, games: Vec<Game>) -> Vec<Library> {
    let mut groups: BTreeMap<String, Library> = BTreeMap::new();
    for g in games {
        let parent = g.install_dir.parent().map(Path::to_path_buf).unwrap_or_else(|| g.install_dir.clone());
        groups
            .entry(norm(&parent))
            .or_insert_with(|| Library { launcher, root: parent, games: Vec::new() })
            .games
            .push(g);
    }
    groups.into_values().collect()
}

fn epic_games() -> Vec<Library> {
    let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    let dir = base.join(r"Epic\EpicGamesLauncher\Data\Manifests");
    let games: Vec<Game> = fs::read_dir(dir)
        .map(|it| {
            it.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("item")))
                .filter_map(|p| fs::read_to_string(p).ok())
                .filter_map(|json| epic::parse_item(&json))
                .collect()
        })
        .unwrap_or_default();
    by_parent(Launcher::Epic, games)
}

fn gog() -> Vec<Library> {
    let key = r"SOFTWARE\WOW6432Node\GOG.com\Games";
    let games: Vec<Game> = registry::subkeys(Hive::LocalMachine, key)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| {
            let sub = format!(r"{key}\{id}");
            let path = registry::get_string(Hive::LocalMachine, &sub, "path").ok().flatten()?;
            let exe = registry::get_string(Hive::LocalMachine, &sub, "exe").ok().flatten().map(PathBuf::from);
            let name = registry::get_string(Hive::LocalMachine, &sub, "gameName").ok().flatten().unwrap_or_else(|| id.clone());
            Some(Game { name, install_dir: PathBuf::from(path), exe, launcher: Launcher::Gog })
        })
        .collect();
    by_parent(Launcher::Gog, games)
}

fn fixed_drives() -> Vec<char> {
    // SAFETY: plain FFI calls with NUL-terminated root paths.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .filter(|c| {
            let root = to_wide(&format!("{c}:\\"));
            unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) == 3 } // DRIVE_FIXED
        })
        .collect()
}

fn folder_library(launcher: Launcher, root: PathBuf) -> Library {
    let games = subdirs(&root)
        .into_iter()
        .map(|d| Game { name: folder_name(&d), install_dir: d, exe: None, launcher })
        .collect();
    Library { launcher, root, games }
}

fn xbox_games() -> Vec<Library> {
    let mut out = Vec::new();
    for c in fixed_drives() {
        let drive = PathBuf::from(format!("{c}:\\"));
        let Ok(bytes) = fs::read(drive.join(".GamingRoot")) else { continue };
        for folder in xbox::parse_gaming_root(&bytes) {
            let root = drive.join(folder.trim_start_matches('\\'));
            if root.is_dir() {
                out.push(folder_library(Launcher::Xbox, root));
            }
        }
    }
    out
}

/// Every library found. User folders become libraries whose subfolders are games;
/// user exe entries are matched by `detect::game_for_exe` instead.
pub fn discover(user_paths: &[PathBuf]) -> Vec<Library> {
    let mut libs = steam();
    libs.extend(epic_games());
    libs.extend(gog());
    libs.extend(xbox_games());
    for p in user_paths.iter().filter(|p| p.is_dir()) {
        libs.push(folder_library(Launcher::User, p.clone()));
    }
    libs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads the real launcher configuration"]
    fn libraries_finds_steam_or_none() {
        let libs = discover(&[]);
        for l in &libs {
            assert!(l.root.is_absolute(), "{l:?}");
        }
        println!("{libs:#?}");
    }
}
