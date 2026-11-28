//! Path normalisation for comparisons.

use std::path::{Path, PathBuf};

/// Lowercase, `\` separators, no `\\?\` prefix, no trailing separator.
pub fn norm(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    s.trim_end_matches('\\').to_lowercase()
}

/// Same path in its original case, with `\` separators and no `\\?\` prefix, so
/// `Path` methods work (Windows treats `/` literally inside `\\?\` paths).
pub fn clean(p: &Path) -> PathBuf {
    let s = p.to_string_lossy().replace('/', "\\");
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
}

// Windows paths split on both `\` and `/` on any host. Rust's `Path` only splits on `\` when
// compiled for Windows, and core also runs (and is tested) on Linux.

fn split_last(p: &Path) -> (Option<String>, String) {
    let s = p.to_string_lossy();
    let s = s.trim_end_matches(['\\', '/']);
    match s.rfind(['\\', '/']) {
        Some(i) => (Some(s[..i].to_string()), s[i + 1..].to_string()),
        None => (None, s.to_string()),
    }
}

/// Last component of a Windows path (`C:\Games\x.exe` → `x.exe`).
pub fn file_name(p: &Path) -> Option<String> {
    let (_, name) = split_last(p);
    (!name.is_empty()).then_some(name)
}

/// Everything before the last component, or `None` for a bare name.
pub fn parent(p: &Path) -> Option<PathBuf> {
    split_last(p).0.filter(|d| !d.is_empty()).map(PathBuf::from)
}

/// File name without its last extension (`x.exe` → `x`).
pub fn file_stem(p: &Path) -> Option<String> {
    let name = file_name(p)?;
    Some(match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => name,
    })
}

/// True when the file name ends in `.ext` (case-insensitive).
pub fn has_extension(p: &Path, ext: &str) -> bool {
    file_name(p).and_then(|n| n.rsplit_once('.').map(|(_, e)| e.eq_ignore_ascii_case(ext))).unwrap_or(false)
}

/// True when `child` is `parent` or inside it (normalised, component-wise).
pub fn is_under(child: &Path, parent: &Path) -> bool {
    let (c, p) = (norm(child), norm(parent));
    !p.is_empty() && (c == p || c.starts_with(&format!("{p}\\")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn norm_handles_prefix_case_and_separators() {
        assert_eq!(norm(Path::new(r"\\?\E:/SteamLibrary/Common\")), r"e:\steamlibrary\common");
        assert_eq!(norm(Path::new(r"D:\Igre\Miloš")), r"d:\igre\miloš");
    }

    #[test]
    fn clean_keeps_case_and_fixes_separators() {
        let c = clean(Path::new(r"\\?\E:/SteamLibrary/Game/a.exe"));
        assert_eq!(c, PathBuf::from(r"E:\SteamLibrary\Game\a.exe"));
        assert_eq!(file_name(&c).as_deref(), Some("a.exe"));
    }

    #[test]
    fn windows_parts_split_on_any_host() {
        let p = Path::new(r"C:\Tools\FakeGame\fake_game.exe");
        assert_eq!(file_name(p).as_deref(), Some("fake_game.exe"));
        assert_eq!(file_stem(p).as_deref(), Some("fake_game"));
        assert_eq!(parent(p), Some(PathBuf::from(r"C:\Tools\FakeGame")));
        assert!(has_extension(p, "EXE"));
        assert!(!has_extension(Path::new(r"D:\Igre"), "exe"));
        assert_eq!(file_name(Path::new("E:/SteamLibrary/Game/a.exe")).as_deref(), Some("a.exe"));
        assert_eq!(file_name(Path::new(r"D:\Igre\")).as_deref(), Some("Igre"));
        assert_eq!(parent(Path::new("game.exe")), None);
        assert_eq!(file_stem(Path::new(r"C:\x\archive.tar.gz")).as_deref(), Some("archive.tar"));
    }

    #[test]
    fn is_under_is_component_wise() {
        assert!(is_under(Path::new(r"E:\Games\Foo\a.exe"), Path::new(r"e:\games\foo")));
        assert!(!is_under(Path::new(r"E:\Games\FooBar\a.exe"), Path::new(r"E:\Games\Foo")));
        assert!(!is_under(Path::new(r"E:\x.exe"), Path::new("")));
    }
}
