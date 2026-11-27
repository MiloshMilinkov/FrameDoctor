//! Game libraries from Steam, Epic, GOG, the Xbox app and the user's own folders.

pub mod detect;
pub mod epic;
pub mod steam;
pub mod vdf;
pub mod xbox;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Launcher {
    Steam,
    Epic,
    Gog,
    Xbox,
    /// A folder or exe the user added, or a launcher FrameDoctor has no parser for.
    User,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub name: String,
    pub install_dir: PathBuf,
    /// Known only where a manifest names it (Epic, GOG) or the user added the exe.
    pub exe: Option<PathBuf>,
    pub launcher: Launcher,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
    pub launcher: Launcher,
    /// Folder whose subfolders are games (e.g. `E:\SteamLibrary\steamapps\common`).
    pub root: PathBuf,
    pub games: Vec<Game>,
}
