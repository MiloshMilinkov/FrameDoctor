//! UTF-16 helpers for Win32 calls.

/// NUL-terminated UTF-16 copy of `s`.
pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// String from a UTF-16 buffer, stopping at the first NUL.
pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let w = to_wide("Miloš");
        assert_eq!(*w.last().unwrap(), 0);
        assert_eq!(from_wide(&w), "Miloš");
        assert_eq!(from_wide(&[0x41, 0, 0x42]), "A");
    }
}
