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
        assert_eq!(c.file_name().unwrap(), "a.exe");
    }

    #[test]
    fn is_under_is_component_wise() {
        assert!(is_under(Path::new(r"E:\Games\Foo\a.exe"), Path::new(r"e:\games\foo")));
        assert!(!is_under(Path::new(r"E:\Games\FooBar\a.exe"), Path::new(r"E:\Games\Foo")));
        assert!(!is_under(Path::new(r"E:\x.exe"), Path::new("")));
    }
}
