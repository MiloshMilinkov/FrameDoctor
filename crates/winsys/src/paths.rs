//! Where FrameDoctor keeps its files: `%LOCALAPPDATA%\FrameDoctor\`.

use std::path::PathBuf;

/// `%LOCALAPPDATA%\FrameDoctor`, created if missing.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join("FrameDoctor");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn changes_file() -> PathBuf {
    data_dir().join("changes.json")
}

pub fn journal_file() -> PathBuf {
    data_dir().join("journal.json")
}

pub fn sessions_dir() -> PathBuf {
    let d = data_dir().join("sessions");
    let _ = std::fs::create_dir_all(&d);
    d
}
