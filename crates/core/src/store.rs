//! Crash-safe JSON files: atomic replace, and quarantine of unreadable files.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Writes `bytes` to a temp file next to `path`, flushes it to disk, then renames it
/// over `path`, so readers see either the old or the new file, never half of one.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path.file_name().ok_or_else(|| io::Error::other("path has no file name"))?;
    let tmp = dir.join(format!(".{}.tmp", name.to_string_lossy()));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

/// Serialises `value` as pretty JSON and writes it with [`write_atomic`].
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    write_atomic(path, &bytes)
}

#[derive(Debug)]
pub struct LoadResult<T> {
    pub value: T,
    /// Set when the file existed but could not be read; it was moved here.
    pub quarantined: Option<PathBuf>,
}

/// Loads JSON from `path`. A missing file gives `T::default()`. An unreadable or
/// corrupt file is renamed to `<name>.corrupt` (kept for the user) and also gives
/// `T::default()`, so the app can start.
pub fn load_json_or_quarantine<T: DeserializeOwned + Default>(path: &Path) -> LoadResult<T> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return LoadResult { value: T::default(), quarantined: None };
        }
        Err(_) => return LoadResult { value: T::default(), quarantined: quarantine(path) },
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => LoadResult { value, quarantined: None },
        Err(_) => LoadResult { value: T::default(), quarantined: quarantine(path) },
    }
}

/// Moves an unreadable file to `<name>.corrupt` and returns the new path.
pub fn quarantine(path: &Path) -> Option<PathBuf> {
    let mut target = path.as_os_str().to_owned();
    target.push(".corrupt");
    let target = PathBuf::from(target);
    let _ = fs::remove_file(&target);
    fs::rename(path, &target).ok().map(|_| target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
    struct Doc {
        n: u32,
    }

    #[test]
    fn write_atomic_replaces_existing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        write_atomic(&path, b"a").unwrap();
        write_atomic(&path, b"b").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "b");
        let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names.len(), 1, "temp files left behind: {names:?}");
    }

    #[test]
    fn load_missing_gives_default() {
        let dir = tempfile::tempdir().unwrap();
        let r: LoadResult<Doc> = load_json_or_quarantine(&dir.path().join("missing.json"));
        assert_eq!(r.value, Doc::default());
        assert!(r.quarantined.is_none());
    }

    #[test]
    fn load_corrupt_quarantines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("changes.json");
        std::fs::write(&path, b"{\"n\": 4").unwrap();
        let r: LoadResult<Doc> = load_json_or_quarantine(&path);
        assert_eq!(r.value, Doc::default());
        let q = r.quarantined.expect("quarantined path");
        assert!(q.to_string_lossy().ends_with("changes.json.corrupt"), "{q:?}");
        assert!(q.exists());
        assert!(!path.exists());
    }

    #[test]
    fn load_valid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ok.json");
        save_json(&path, &Doc { n: 7 }).unwrap();
        let r: LoadResult<Doc> = load_json_or_quarantine(&path);
        assert_eq!(r.value, Doc { n: 7 });
    }
}
