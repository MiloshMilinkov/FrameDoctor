//! Steam: `libraryfolders.vdf` and `appmanifest_*.acf`.

use std::path::PathBuf;

use crate::library::vdf;

/// Library root folders listed in `steamapps\libraryfolders.vdf`. Unparseable → empty.
pub fn library_paths(vdf_text: &str) -> Vec<PathBuf> {
    let Ok(root) = vdf::parse(vdf_text) else {
        return Vec::new();
    };
    let Some(folders) = root.get("libraryfolders") else {
        return Vec::new();
    };
    folders
        .entries()
        .iter()
        .filter_map(|(_, lib)| lib.get("path").and_then(vdf::VdfNode::as_str))
        .map(PathBuf::from)
        .collect()
}

/// `(name, installdir)` from an `appmanifest_<id>.acf`.
pub fn app_manifest(text: &str) -> Option<(String, String)> {
    let root = vdf::parse(text).ok()?;
    let app = root.get("AppState")?;
    let name = app.get("name")?.as_str()?.to_string();
    let dir = app.get("installdir")?.as_str()?.to_string();
    Some((name, dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn vdf_library_paths() {
        let text = include_str!("../../tests/fixtures/libraryfolders.vdf");
        assert_eq!(
            library_paths(text),
            vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"E:\SteamLibrary")]
        );
        assert!(library_paths("garbage {").is_empty());
    }

    #[test]
    fn vdf_app_manifest() {
        let text = include_str!("../../tests/fixtures/appmanifest_2231380.acf");
        assert_eq!(
            app_manifest(text),
            Some(("Ghost Recon Breakpoint".to_string(), "Ghost Recon Breakpoint".to_string()))
        );
        assert_eq!(app_manifest("\"AppState\" { \"name\" \"x\" }"), None);
    }
}
