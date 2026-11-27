//! Check 4: games installed on a hard drive.

use crate::checks::{CheckResult, Status};
use crate::library::{Launcher, Library};
use crate::model::MediaType;
use crate::traits::ProbeError;

const WHY: &str = "Hard drives read game files many times slower than SSDs. Games on them load slowly and can stutter when they stream textures and levels while you play.";

fn drive_letter(lib: &Library) -> Option<char> {
    let s = lib.root.to_string_lossy();
    let mut chars = s.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    (letter.is_ascii_alphabetic() && chars.next() == Some(':')).then_some(letter)
}

fn move_steps(launcher: Launcher) -> &'static str {
    match launcher {
        Launcher::Steam => "Steam: Library → right-click the game → Properties → Installed Files → Move install folder, and pick a library on an SSD (add one under Settings → Storage first).",
        Launcher::Epic => "Epic Games Launcher: Epic can't move installs. Uninstall, then install again to a folder on an SSD (or move the folder and use Verify after pointing the install there).",
        Launcher::Gog => "GOG Galaxy: uninstall the game, then install it again to a folder on an SSD.",
        Launcher::Xbox => "Xbox app: right-click the game → Manage → Files → Move, and choose an SSD.",
        Launcher::User => "Move the game's folder to an SSD with its launcher's move option, or reinstall it there.",
    }
}

/// One result per library with games and a drive letter. `media` looks up a drive's media type.
pub fn check(libs: &[Library], media: &dyn Fn(char) -> Result<MediaType, ProbeError>) -> Vec<CheckResult> {
    libs.iter()
        .filter(|l| !l.games.is_empty())
        .filter_map(|lib| {
            let letter = drive_letter(lib)?;
            let root = lib.root.to_string_lossy().to_string();
            let id = format!("hdd:{root}");
            let title = format!("Game storage — {root}");
            let n = lib.games.len();
            Some(match media(letter) {
                Ok(MediaType::Hdd) => {
                    let mut r = CheckResult::new(id, title, Status::Warn, format!("{n} game(s) are installed on a hard drive ({letter}:)."))
                        .why(WHY)
                        .steps(move_steps(lib.launcher));
                    for g in &lib.games {
                        r = r.evidence(g.name.clone());
                    }
                    r
                }
                Ok(MediaType::Ssd) | Ok(MediaType::Scm) => {
                    CheckResult::new(id, title, Status::Ok, format!("{n} game(s) on a solid-state drive ({letter}:).")).why(WHY)
                }
                Ok(MediaType::Unspecified) => CheckResult::new(id, title, Status::Info, format!("Windows doesn't report what kind of drive {letter}: is (common with RAID or Storage Spaces)."))
                    .why(WHY),
                Err(e) => CheckResult::error(&id, &title, &e),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::Status;
    use crate::library::{Game, Launcher, Library};
    use crate::model::MediaType;
    use crate::traits::ProbeError;
    use std::path::PathBuf;

    fn lib() -> Library {
        let game = |n: &str| Game {
            name: n.into(),
            install_dir: PathBuf::from(format!(r"E:\SteamLibrary\steamapps\common\{n}")),
            exe: None,
            launcher: Launcher::Steam,
        };
        Library {
            launcher: Launcher::Steam,
            root: PathBuf::from(r"E:\SteamLibrary"),
            games: vec![game("Wildlands"), game("Ghost Recon Breakpoint")],
        }
    }

    #[test]
    fn hdd_library_warns() {
        let hdd = check(&[lib()], &|c| {
            assert_eq!(c, 'E');
            Ok(MediaType::Hdd)
        });
        assert_eq!(hdd[0].status, Status::Warn);
        assert!(hdd[0].evidence.iter().any(|e| e.contains("Wildlands")));
        assert!(hdd[0].evidence.iter().any(|e| e.contains("Ghost Recon Breakpoint")));
        assert_eq!(check(&[lib()], &|_| Ok(MediaType::Ssd))[0].status, Status::Ok);
        assert_eq!(check(&[lib()], &|_| Ok(MediaType::Unspecified))[0].status, Status::Info);
        assert_eq!(check(&[lib()], &|_| Err(ProbeError("boom".into())))[0].status, Status::Error);
    }

    #[test]
    fn empty_libraries_and_unc_paths_are_skipped() {
        let mut empty = lib();
        empty.games.clear();
        assert!(check(&[empty], &|_| Ok(MediaType::Hdd)).is_empty());
        let mut unc = lib();
        unc.root = PathBuf::from(r"\\nas\games");
        assert!(check(&[unc], &|_| Ok(MediaType::Hdd)).is_empty());
    }
}
