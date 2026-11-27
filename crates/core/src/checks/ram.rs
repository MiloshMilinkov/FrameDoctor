//! Check 2: RAM running below its rated speed (XMP / EXPO off).
//!
//! WMI's `Speed` is often the JEDEC base speed, not the XMP/EXPO rating, so the
//! rated speed is also decoded from the module's part number where the vendor
//! encodes it. An unknown part number decodes to nothing, never to a guess.

use crate::checks::{CheckResult, Status};
use crate::model::MemoryModule;

const DDR4_JEDEC: [u32; 7] = [2133, 2400, 2666, 2667, 2933, 2934, 3200];
const DDR5_JEDEC: [u32; 3] = [4800, 5200, 5600];

const WHY: &str = "RAM kits are sold at their XMP or EXPO speed, but most motherboards run them at a slower base speed until that profile is turned on in the BIOS. In CPU-limited games the difference is often 5–15 % in average and 1 % low frame rates.";

const STEPS: &str = "Restart into the BIOS/UEFI setup (usually Del or F2 at boot), find XMP (Intel boards) or EXPO/DOCP (AMD boards), select Profile 1, save and exit. If the PC doesn't boot afterwards, the board restores defaults after a few tries.";

/// Digits starting at `i`, as a number, with how many digits there were.
fn digits_at(s: &[u8], i: usize) -> (u32, usize) {
    let mut n = 0u32;
    let mut len = 0;
    while let Some(c) = s.get(i + len).filter(|c| c.is_ascii_digit()) {
        n = n.saturating_mul(10).saturating_add(u32::from(c - b'0'));
        len += 1;
    }
    (n, len)
}

/// First 4-digit run in `s` that is directly followed by `suffix`.
fn four_digits_before(s: &[u8], suffix: &[u8]) -> Option<u32> {
    let mut i = 0;
    while i < s.len() {
        let (n, len) = digits_at(s, i);
        if len == 0 {
            i += 1;
            continue;
        }
        if len == 4 && s[i + len..].starts_with(suffix) {
            return Some(n);
        }
        i += len;
    }
    None
}

/// Two digits between `G` and `C` (Crucial / Ballistix: `BL8G32C16`, `CT16G48C40`) → ×100.
fn crucial_g_c(s: &[u8]) -> Option<u32> {
    s.windows(4)
        .find(|w| w[0] == b'G' && w[1].is_ascii_digit() && w[2].is_ascii_digit() && w[3] == b'C')
        .map(|w| u32::from(w[1] - b'0') * 1000 + u32::from(w[2] - b'0') * 100)
}

/// Crucial DDR4 `CT..G4DF<letters><2 digits>[letter]` (e.g. `CT16G4DFRA32A`) → ×100.
fn crucial_dfr(s: &[u8]) -> Option<u32> {
    let pos = s.windows(4).position(|w| w == b"G4DF")? + 4;
    let rest = &s[pos..];
    let letters = rest.iter().take_while(|c| c.is_ascii_alphabetic()).count();
    let (n, len) = digits_at(rest, letters);
    let tail = &rest[letters + len..];
    (len == 2 && tail.len() <= 1 && tail.iter().all(|c| c.is_ascii_alphabetic())).then_some(n * 100)
}

/// Rated speed in MT/s decoded from a module part number, or `None` when unknown.
pub fn rated_from_part(part: &str) -> Option<u32> {
    let up = part.trim().to_ascii_uppercase();
    let s = up.as_bytes();
    let v = if up.starts_with("F4-") || up.starts_with("F5-") {
        // G.Skill: F4-3600C16..., F5-6000J3038...
        let (n, len) = digits_at(s, 3);
        (len == 4).then_some(n)
    } else if up.starts_with("KF") || up.starts_with("HX") {
        // Kingston Fury / HyperX: KF3600C17 (4 digits) or KF432C16 / KF556C40 (gen + speed/100).
        let (n, len) = digits_at(s, 2);
        let followed_by_c = s.get(2 + len) == Some(&b'C');
        match (len, followed_by_c) {
            (4, true) => Some(n),
            (3, true) => Some((n % 100) * 100),
            _ => None,
        }
    } else if up.starts_with("BL") || up.starts_with("CT") {
        crucial_g_c(s).or_else(|| crucial_dfr(s))
    } else if up.starts_with("CM") {
        // Corsair: CMK16GX4M2B3200C16
        four_digits_before(s, b"C")
    } else if up.starts_with('T') {
        // TeamGroup: TF3D416G3200HC16F01
        four_digits_before(s, b"HC")
    } else {
        None
    };
    v.filter(|n| (1600..=12000).contains(n))
}

fn is_jedec(speed: u32, smbios_type: u32) -> bool {
    let near = |list: &[u32]| list.iter().any(|b| speed.abs_diff(*b) <= 2);
    match smbios_type {
        26 => near(&DDR4_JEDEC),
        34 => near(&DDR5_JEDEC),
        _ => near(&DDR4_JEDEC) || near(&DDR5_JEDEC),
    }
}

pub fn check(modules: &[MemoryModule]) -> Vec<CheckResult> {
    let title = "RAM speed";
    if modules.is_empty() {
        return vec![CheckResult::new("ram_speed", title, Status::Info, "Windows reported no memory modules, so FrameDoctor can't check RAM speed.")];
    }
    let configured: Option<u32> = modules.iter().map(|m| m.configured_speed).collect::<Option<Vec<_>>>().and_then(|v| v.into_iter().min());
    let decoded: Vec<Option<u32>> = modules.iter().map(|m| rated_from_part(&m.part_number)).collect();
    // A module's rating is the higher of what the firmware and the part number say;
    // the kit can only run as fast as its slowest module.
    let rated: Option<u32> = modules
        .iter()
        .zip(&decoded)
        .map(|(m, d)| m.speed.max(*d))
        .collect::<Option<Vec<_>>>()
        .and_then(|v| v.into_iter().min());

    // Some firmware reports ConfiguredClockSpeed in MHz (half the MT/s rate).
    let configured = match (configured, rated) {
        (Some(c), Some(r)) if f64::from(c * 2).max(f64::from(r)) / f64::from(c * 2).min(f64::from(r)) < 1.05 => Some(c * 2),
        _ => configured,
    };
    let mut out = Vec::new();
    let main = match (configured, rated) {
        (Some(c), Some(r)) if f64::from(c) < f64::from(r) * 0.95 => {
            let source = if decoded.iter().any(Option::is_some) { "part number" } else { "firmware" };
            CheckResult::new("ram_speed", title, Status::Warn, format!("RAM runs at {c} MT/s but is rated for {r} MT/s. XMP/EXPO is probably off."))
                .why(WHY)
                .evidence(format!("Running at {c} MT/s"))
                .evidence(format!("Rated {r} MT/s (from the {source})"))
                .steps(STEPS)
        }
        (Some(c), _) if decoded.iter().all(Option::is_none) && is_jedec(c, modules[0].smbios_type) => {
            CheckResult::new("ram_speed", title, Status::Info, format!("RAM runs at {c} MT/s, a standard base speed. FrameDoctor can't confirm the kit's rated speed from its part number."))
                .why(WHY)
                .evidence(format!("Running at {c} MT/s"))
                .evidence(format!("Part number: {}", modules[0].part_number.trim()))
                .steps(format!("If your RAM box or listing says a higher speed than {c} MT/s: {STEPS}"))
        }
        (Some(c), _) => CheckResult::new("ram_speed", title, Status::Ok, format!("RAM runs at {c} MT/s, its rated speed."))
            .why(WHY)
            .evidence(format!("Running at {c} MT/s")),
        (None, _) => CheckResult::new("ram_speed", title, Status::Info, "Windows didn't report the RAM's current speed, so FrameDoctor can't check it."),
    };
    out.push(main);
    if modules.len() == 1 {
        out.push(
            CheckResult::new("ram_single_channel", "Single memory module", Status::Info, "Only one RAM module is installed, so memory runs in single-channel mode.")
                .why("Two matching modules run in dual channel and roughly double memory bandwidth, which raises frame rates in many CPU-limited games.")
                .steps("Add a second identical module, in the slots your motherboard manual marks for dual channel (often A2 and B2)."),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{Action, Status};
    use crate::model::MemoryModule;

    fn module(part: &str, speed: Option<u32>, configured: Option<u32>, smbios: u32) -> MemoryModule {
        MemoryModule {
            manufacturer: "Test".into(),
            part_number: part.into(),
            speed,
            configured_speed: configured,
            smbios_type: smbios,
        }
    }

    #[test]
    fn decode_known_parts() {
        let cases = [
            ("CMK16GX4M2B3200C16", Some(3200)),
            ("F4-3600C16D-16GVKC", Some(3600)),
            ("F5-6000J3038F16G", Some(6000)),
            ("KF432C16BB/8", Some(3200)),
            ("KF556C40BB-16", Some(5600)),
            ("KF3600C17D4/16GX", Some(3600)),
            ("BL8G32C16U4B", Some(3200)),
            ("TF3D416G3200HC16F01", Some(3200)),
            ("CT16G4DFRA32A", Some(3200)),
            ("CT16G48C40U5", Some(4800)),
            ("CT8G4DFS824A", None),
            ("M378A1K43EB2-CWE", None),
            ("", None),
            ("  F4-3200C16-8GIS  ", Some(3200)),
        ];
        for (part, want) in cases {
            assert_eq!(rated_from_part(part), want, "part {part:?}");
        }
    }

    #[test]
    fn xmp_off_warns() {
        let m = module("F4-3600C16D-16GVKC", Some(2133), Some(2133), 26);
        let r = check(&[m.clone(), m]);
        let main = r.iter().find(|r| r.id == "ram_speed").unwrap();
        assert_eq!(main.status, Status::Warn);
        assert!(main.evidence.iter().any(|e| e.contains("2133")));
        assert!(main.evidence.iter().any(|e| e.contains("3600")));
        assert!(main.actions.iter().any(|a| matches!(a, Action::Steps { text } if text.contains("XMP"))));
    }

    #[test]
    fn xmp_on_ok() {
        let m = module("F4-3600C16D-16GVKC", Some(2133), Some(3600), 26);
        assert_eq!(check(&[m.clone(), m])[0].status, Status::Ok);
    }

    #[test]
    fn jedec_unknown_part_info() {
        let m = module("M425R1GB4BB0-CQKOD", Some(4800), Some(4800), 34);
        let r = check(&[m.clone(), m]);
        assert_eq!(r[0].status, Status::Info);
        assert!(r[0].summary.to_lowercase().contains("can't confirm"));
    }

    #[test]
    fn speed_field_higher_than_configured() {
        let m = module("UNKNOWN-PART", Some(3200), Some(2400), 26);
        assert_eq!(check(&[m.clone(), m])[0].status, Status::Warn);
    }

    #[test]
    fn slowest_module_decides() {
        let fast = module("F4-3600C16D-16GVKC", Some(2133), Some(3200), 26);
        let slow = module("F4-3200C16D-16GVKC", Some(2133), Some(3200), 26);
        // Rated 3600 and 3200; the pair can only run at 3200, which it does.
        assert_eq!(check(&[fast, slow])[0].status, Status::Ok);
    }

    #[test]
    fn mhz_reporting_firmware_is_not_a_warning() {
        let m = module("F4-3200C16D-16GVKC", Some(3200), Some(1600), 26);
        assert_eq!(check(&[m.clone(), m])[0].status, Status::Ok);
    }

    #[test]
    fn single_module_info() {
        let r = check(&[module("F4-3600C16D-16GVKC", Some(2133), Some(3600), 26)]);
        let single = r.iter().find(|r| r.id == "ram_single_channel").expect("single-channel result");
        assert_eq!(single.status, Status::Info);
        assert_eq!(check(&[module("x", Some(3200), Some(3200), 26), module("x", Some(3200), Some(3200), 26)]).len(), 1);
    }

    #[test]
    fn missing_speeds_no_panic() {
        let r = check(&[module("", None, None, 0), module("", None, None, 0)]);
        assert_eq!(r[0].status, Status::Info);
        assert_eq!(check(&[])[0].status, Status::Info);
    }
}
