//! Xbox app / Microsoft Store: the `.GamingRoot` file at a drive's root lists game folders.
//! Layout: `RGBX` magic, u32 LE count, then `count` NUL-terminated UTF-16LE relative paths.

/// Folder names (relative to the drive root) listed in a `.GamingRoot` file.
pub fn parse_gaming_root(bytes: &[u8]) -> Vec<String> {
    if bytes.len() < 8 || &bytes[..4] != b"RGBX" {
        return Vec::new();
    }
    let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let units: Vec<u16> = bytes[8..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    units
        .split(|&u| u == 0)
        .filter(|s| !s.is_empty())
        .take(count)
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaming_root() {
        let bytes = include_bytes!("../../tests/fixtures/GamingRoot.bin");
        assert_eq!(parse_gaming_root(bytes), vec!["XboxGames".to_string()]);
        let mut wrong = bytes.to_vec();
        wrong[0] = b'X';
        assert!(parse_gaming_root(&wrong).is_empty());
        assert!(parse_gaming_root(&bytes[..6]).is_empty());
    }
}
