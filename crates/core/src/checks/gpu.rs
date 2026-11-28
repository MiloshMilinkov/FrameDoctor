//! Checks 3, 5, 6, 8: laptop GPU preference, PCIe link, Resizable BAR, driver age.

use crate::checks::{CheckResult, DX_PREFS_KEY, Status};
use crate::model::{GpuAdapter, Hive, KnownGame, PcieLink, Ymd};
use crate::setting::Setting;

const MICROSOFT_VENDOR: u32 = 0x1414;
const INTEGRATED_VRAM_LIMIT: u64 = 512 * 1024 * 1024;

fn hardware(adapters: &[GpuAdapter]) -> impl Iterator<Item = &GpuAdapter> {
    adapters.iter().filter(|a| a.vendor_id != MICROSOFT_VENDOR)
}

/// Integrated when D3D12 says UMA; without that, when it has under 512 MiB of its own VRAM.
pub fn is_integrated(a: &GpuAdapter) -> bool {
    a.uma.unwrap_or(a.dedicated_vram < INTEGRATED_VRAM_LIMIT)
}

/// Two or more hardware GPUs, at least one integrated and one not (a hybrid laptop).
pub fn is_hybrid(adapters: &[GpuAdapter]) -> bool {
    let hw: Vec<_> = hardware(adapters).collect();
    hw.len() >= 2 && hw.iter().any(|a| is_integrated(a)) && hw.iter().any(|a| !is_integrated(a))
}

fn pairs(s: &str) -> Vec<(&str, &str)> {
    s.split(';').filter(|p| !p.trim().is_empty()).map(|p| p.split_once('=').unwrap_or((p, ""))).collect()
}

/// `GpuPreference` from a `UserGpuPreferences` value (`0` default, `1` power saving, `2` high performance).
pub fn pref_value(existing: Option<&str>) -> Option<u32> {
    pairs(existing?).into_iter().find(|(k, _)| k.trim() == "GpuPreference").and_then(|(_, v)| v.trim().parse().ok())
}

/// Sets `GpuPreference` in a `UserGpuPreferences` value, keeping the other fields and their order.
pub fn merge_pref(existing: Option<&str>, pref: u32) -> String {
    let mut out = String::new();
    let mut replaced = false;
    for (k, v) in pairs(existing.unwrap_or("")) {
        if k.trim() == "GpuPreference" {
            out.push_str(&format!("GpuPreference={pref};"));
            replaced = true;
        } else {
            out.push_str(&format!("{k}={v};"));
        }
    }
    if !replaced {
        out.push_str(&format!("GpuPreference={pref};"));
    }
    out
}

/// Check 3: on hybrid laptops, one result per known game.
/// `games` pairs each game with its current `UserGpuPreferences` value.
pub fn gpu_pref_checks(adapters: &[GpuAdapter], games: &[(KnownGame, Option<String>)]) -> Vec<CheckResult> {
    if !is_hybrid(adapters) {
        return Vec::new();
    }
    let why = "This laptop has two GPUs. Windows picks the low-power integrated one unless told otherwise, and a game on it can run several times slower.";
    games
        .iter()
        .map(|(g, existing)| {
            let exe = g.exe.to_string_lossy().to_string();
            let fix = Setting::RegString {
                hive: Hive::CurrentUser,
                key: DX_PREFS_KEY.into(),
                value: exe.clone(),
                data: Some(merge_pref(existing.as_deref(), 2)),
            };
            let id = format!("gpu_pref:{exe}");
            let title = format!("GPU for {}", g.name);
            let base = |status, summary: &str| CheckResult::new(id.clone(), title.clone(), status, summary).why(why).evidence(format!("Exe: {exe}"));
            match pref_value(existing.as_deref()) {
                Some(2) => base(Status::Ok, "Set to use the high-performance GPU."),
                Some(1) => base(Status::Warn, "Set to use the power-saving (integrated) GPU.").fix("Use the high-performance GPU", fix),
                _ => base(Status::Info, "Windows decides which GPU this game uses, and it may pick the integrated one.").fix("Use the high-performance GPU", fix),
            }
        })
        .collect()
}

/// Check 5 (idle part): lane width only, because GPUs lower link speed when idle.
pub fn pcie(links: &[PcieLink]) -> Vec<CheckResult> {
    let why = "A graphics card in the wrong slot, or sharing lanes with an M.2 drive, gets fewer PCIe lanes. Most games lose little at x8, but some (and cards with x8-only designs) lose more.";
    links
        .iter()
        .filter(|l| l.max_width > 4)
        .map(|l| {
            let id = format!("pcie:{}", l.gpu);
            let title = format!("PCIe link — {}", l.gpu);
            let evidence = format!("Link width x{} of x{} (PCIe gen {} of {} while idle)", l.current_width, l.max_width, l.current_gen, l.max_gen);
            if l.current_width < l.max_width {
                CheckResult::new(id, title, Status::Warn, format!("The GPU uses x{} lanes but supports x{}.", l.current_width, l.max_width))
                    .why(why)
                    .evidence(evidence)
                    .steps("Check the card is in the top full-length slot. Your motherboard manual lists which M.2 or PCIe slots share lanes with it; moving a drive can free them. Some CPUs or boards only provide x8, in which case nothing is wrong.")
            } else {
                CheckResult::new(id, title, Status::Ok, format!("The GPU uses all x{} lanes. Link speed is checked during a recording.", l.max_width))
                    .why(why)
                    .evidence(evidence)
            }
        })
        .collect()
}

/// Check 5 (load part): link speed read while a recorded game ran. Below the GPU's maximum
/// generation is Info, because the motherboard or CPU often caps it and the cost is small.
pub fn pcie_under_load(links: &[PcieLink]) -> Vec<CheckResult> {
    let why = "Under load a GPU should run its PCIe link at the highest generation both it and the motherboard support. One generation lower rarely costs more than a few percent.";
    links
        .iter()
        .filter(|l| l.max_width > 4)
        .map(|l| {
            let id = format!("pcie_load:{}", l.gpu);
            let title = format!("PCIe speed under load — {}", l.gpu);
            let evidence = format!("During the recording: PCIe gen {} x{} (the GPU supports gen {} x{})", l.current_gen, l.current_width, l.max_gen, l.max_width);
            if l.current_gen < l.max_gen {
                CheckResult::new(id, title, Status::Info, format!("While the game ran, the GPU linked at PCIe gen {} instead of gen {}.", l.current_gen, l.max_gen))
                    .why(why)
                    .evidence(evidence)
                    .steps(format!("Many motherboards and CPUs only support PCIe gen {}, and then nothing is wrong. If yours supports gen {}, check the BIOS PCIe slot setting (Auto or Gen{}) and that the card is in the CPU-connected top slot.", l.current_gen, l.max_gen, l.max_gen))
            } else {
                CheckResult::new(id, title, Status::Ok, format!("While the game ran, the GPU linked at its full PCIe gen {}.", l.max_gen)).why(why).evidence(evidence)
            }
        })
        .collect()
}

/// Check 11: hardware-accelerated GPU scheduling, from the driver of the main GPU. Windows
/// often leaves the `HwSchMode` registry value unset when the default is on, so the registry
/// value is only a fallback.
pub fn hags(adapters: &[GpuAdapter], registry: Option<u32>) -> CheckResult {
    let (id, title) = ("hags", "Hardware-accelerated GPU scheduling");
    let why = "Needed for DLSS Frame Generation and FSR frame generation. Otherwise its effect on frame rate is small and varies by game and driver, so FrameDoctor doesn't change it.";
    let steps = "If you use frame generation: Settings → System → Display → Graphics → Advanced graphics settings → turn on Hardware-accelerated GPU scheduling, then restart Windows.";
    let main = hardware(adapters).find(|a| !is_integrated(a) && a.hags_supported.is_some()).or_else(|| hardware(adapters).find(|a| a.hags_supported.is_some()));
    let Some(gpu) = main else { return crate::checks::registry::hags(registry) };
    let evidence = format!("Reported by the {} driver", gpu.name);
    match (gpu.hags_supported, gpu.hags_enabled) {
        (Some(true), Some(true)) => CheckResult::new(id, title, Status::Ok, "Hardware-accelerated GPU scheduling is on.").why(why).evidence(evidence),
        (Some(true), _) => CheckResult::new(id, title, Status::Info, "Hardware-accelerated GPU scheduling is off.").why(why).evidence(evidence).steps(steps),
        _ => CheckResult::new(id, title, Status::Info, format!("The {} driver doesn't support hardware-accelerated GPU scheduling.", gpu.name)).why(why).evidence(evidence),
    }
}

/// Check 6: Resizable BAR on the first discrete GPU.
pub fn rebar(adapters: &[GpuAdapter]) -> CheckResult {
    let (id, title) = ("rebar", "Resizable BAR");
    let why = "Resizable BAR lets the CPU reach all of the GPU's memory at once. Some games gain a few percent, some gain nothing, and a few run worse, so it's worth knowing but not a must.";
    let steps = "In the BIOS/UEFI, turn on \"Above 4G Decoding\" and \"Re-Size BAR Support\" (CSM must be off). Needs a supported CPU, motherboard and GPU.";
    let Some(d) = hardware(adapters).find(|a| !is_integrated(a)) else {
        return CheckResult::new(id, title, Status::Info, "No discrete GPU found, so Resizable BAR doesn't apply.").why(why);
    };
    match d.upload_heap {
        Some(true) => CheckResult::new(id, title, Status::Ok, format!("Resizable BAR is on for {}.", d.name)).why(why),
        Some(false) => CheckResult::new(id, title, Status::Info, format!("Resizable BAR appears off or unsupported for {}.", d.name)).why(why).steps(steps),
        None => CheckResult::new(id, title, Status::Info, format!("FrameDoctor can't tell whether Resizable BAR is on for {} (needs a newer driver or Windows build).", d.name)).why(why).steps(steps),
    }
}

/// Check 8: driver age per hardware adapter.
pub fn driver_age(adapters: &[GpuAdapter], today: Ymd) -> Vec<CheckResult> {
    let why = "New games often ship with driver fixes and optimisations, so a driver more than a year old can cost performance or stability in recent games. A newer driver is not always better for older games.";
    hardware(adapters)
        .map(|a| {
            let id = format!("driver_age:{}", a.name);
            let title = format!("Graphics driver — {}", a.name);
            let version = a.driver_version.clone().unwrap_or_else(|| "unknown".into());
            let Some(date) = a.driver_date else {
                return CheckResult::new(id, title, Status::Info, "Windows didn't report this driver's date.").why(why).evidence(format!("Version {version}"));
            };
            let age = today.days() - date.days();
            let months = match age / 30 {
                0 => "less than a month".to_string(),
                1 => "about 1 month".to_string(),
                n => format!("about {n} months"),
            };
            let evidence = format!("Version {version}, dated {}-{:02}-{:02}", date.y, date.m, date.d);
            let steps = "Get the latest driver from nvidia.com, amd.com or intel.com (or your laptop maker's site).";
            let status = match age {
                ..=183 => Status::Ok,
                184..=365 => Status::Info,
                _ => Status::Warn,
            };
            let summary = if status == Status::Ok { format!("The driver is {months} old.") } else { format!("The driver is {months} old; a newer one may help recent games.") };
            let r = CheckResult::new(id, title, status, summary).why(why).evidence(evidence);
            if status == Status::Ok { r } else { r.steps(steps) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{Action, DX_PREFS_KEY, Status};
    use crate::model::{GpuAdapter, Hive, KnownGame, PcieLink, Ymd};
    use crate::setting::Setting;
    use std::path::PathBuf;

    const MIB: u64 = 1024 * 1024;

    fn gpu(name: &str, vendor: u32, vram_mib: u64, uma: Option<bool>) -> GpuAdapter {
        GpuAdapter {
            name: name.into(),
            vendor_id: vendor,
            luid: 1,
            dedicated_vram: vram_mib * MIB,
            uma,
            upload_heap: None,
            driver_version: None,
            driver_date: None,
            hags_supported: None,
            hags_enabled: None,
        }
    }

    fn hybrid() -> Vec<GpuAdapter> {
        vec![
            gpu("Intel(R) Iris(R) Xe Graphics", 0x8086, 128, Some(true)),
            gpu("NVIDIA GeForce RTX 4060 Laptop GPU", 0x10de, 8192, Some(false)),
            gpu("Microsoft Basic Render Driver", 0x1414, 0, None),
        ]
    }

    fn game() -> KnownGame {
        KnownGame {
            name: "Wildlands".into(),
            exe: PathBuf::from(r"E:\SteamLibrary\steamapps\common\Wildlands\GRW.exe"),
            install_dir: PathBuf::from(r"E:\SteamLibrary\steamapps\common\Wildlands"),
        }
    }

    fn fix_of(r: &crate::checks::CheckResult) -> Option<Setting> {
        r.actions.iter().find_map(|a| match a {
            Action::Fix { after, .. } => Some(after.clone()),
            _ => None,
        })
    }

    #[test]
    fn integrated_detection() {
        assert!(is_integrated(&gpu("iGPU", 0x8086, 128, Some(true))));
        assert!(!is_integrated(&gpu("dGPU", 0x10de, 8192, Some(false))));
        assert!(is_integrated(&gpu("old iGPU", 0x8086, 128, None)));
        assert!(!is_integrated(&gpu("old dGPU", 0x1002, 4096, None)));
        assert!(is_hybrid(&hybrid()));
        assert!(!is_hybrid(&hybrid()[1..]));
    }

    #[test]
    fn merge_pref_keeps_other_fields() {
        assert_eq!(merge_pref(Some("AppStatus=0;"), 2), "AppStatus=0;GpuPreference=2;");
        assert_eq!(merge_pref(Some("GpuPreference=1;AppStatus=0;"), 2), "GpuPreference=2;AppStatus=0;");
        assert_eq!(merge_pref(None, 2), "GpuPreference=2;");
        assert_eq!(pref_value(Some("AppStatus=0;GpuPreference=2;")), Some(2));
        assert_eq!(pref_value(Some("AppStatus=0;")), None);
    }

    #[test]
    fn gpu_pref_only_on_hybrid() {
        let games = vec![(game(), None)];
        assert!(gpu_pref_checks(&hybrid()[1..], &games).is_empty());
    }

    #[test]
    fn gpu_pref_statuses() {
        let want_fix = Setting::RegString {
            hive: Hive::CurrentUser,
            key: DX_PREFS_KEY.into(),
            value: r"E:\SteamLibrary\steamapps\common\Wildlands\GRW.exe".into(),
            data: Some("GpuPreference=2;".into()),
        };
        let ok = &gpu_pref_checks(&hybrid(), &[(game(), Some("GpuPreference=2;".into()))])[0];
        assert_eq!(ok.status, Status::Ok);
        assert!(fix_of(ok).is_none());
        let saving = &gpu_pref_checks(&hybrid(), &[(game(), Some("GpuPreference=1;".into()))])[0];
        assert_eq!(saving.status, Status::Warn);
        assert_eq!(fix_of(saving), Some(want_fix.clone()));
        let unset = &gpu_pref_checks(&hybrid(), &[(game(), None)])[0];
        assert_eq!(unset.status, Status::Info);
        assert_eq!(fix_of(unset), Some(want_fix));
        assert!(unset.id.starts_with("gpu_pref:"));
    }

    #[test]
    fn pcie_width_below_max_warns() {
        let link = |cw, mw, cg, mg| PcieLink { gpu: "RTX".into(), current_width: cw, max_width: mw, current_gen: cg, max_gen: mg };
        assert_eq!(pcie(&[link(8, 16, 4, 4)])[0].status, Status::Warn);
        assert_eq!(pcie(&[link(16, 16, 4, 4)])[0].status, Status::Ok);
        assert!(pcie(&[link(4, 4, 3, 3)]).is_empty(), "eGPU / x4 links are skipped");
        assert_eq!(pcie(&[link(16, 16, 1, 4)])[0].status, Status::Ok, "idle link speed is not judged");
    }

    #[test]
    fn pcie_under_load_is_info_when_below_max_gen() {
        let link = |cg, mg, mw| PcieLink { gpu: "RTX".into(), current_width: 16, max_width: mw, current_gen: cg, max_gen: mg };
        let below = &pcie_under_load(&[link(4, 5, 16)])[0];
        assert_eq!(below.status, Status::Info);
        assert!(below.summary.contains("gen 4") && below.summary.contains("gen 5"), "{}", below.summary);
        assert_eq!(pcie_under_load(&[link(5, 5, 16)])[0].status, Status::Ok);
        assert!(pcie_under_load(&[link(1, 3, 4)]).is_empty());
    }

    fn with_hags(supported: Option<bool>, enabled: Option<bool>) -> Vec<GpuAdapter> {
        let mut d = gpu("RTX", 0x10de, 12288, Some(false));
        d.hags_supported = supported;
        d.hags_enabled = enabled;
        vec![gpu("iGPU", 0x8086, 128, Some(true)), d]
    }

    #[test]
    fn hags_on_per_driver_is_fine_even_without_registry_value() {
        let r = hags(&with_hags(Some(true), Some(true)), None);
        assert_eq!(r.status, Status::Ok);
        assert!(r.summary.contains("on"), "{}", r.summary);
        assert!(r.evidence.iter().any(|e| e.contains("driver")), "{:?}", r.evidence);
    }

    #[test]
    fn hags_off_but_supported_is_info_with_steps() {
        let r = hags(&with_hags(Some(true), Some(false)), Some(1));
        assert_eq!(r.status, Status::Info);
        assert!(r.summary.contains("off"));
        assert!(r.actions.iter().any(|a| matches!(a, Action::Steps { .. })));
    }

    #[test]
    fn hags_unsupported_has_no_steps() {
        let r = hags(&with_hags(Some(false), Some(false)), None);
        assert_eq!(r.status, Status::Info);
        assert!(r.summary.contains("doesn't support"), "{}", r.summary);
        assert!(r.actions.is_empty());
    }

    #[test]
    fn hags_unknown_falls_back_to_registry() {
        assert_eq!(hags(&with_hags(None, None), Some(2)).summary, crate::checks::registry::hags(Some(2)).summary);
        assert_eq!(hags(&[], None).status, Status::Info);
    }

    #[test]
    fn rebar_states() {
        let mut d = gpu("dGPU", 0x10de, 8192, Some(false));
        let i = gpu("iGPU", 0x8086, 128, Some(true));
        d.upload_heap = Some(true);
        assert_eq!(rebar(&[i.clone(), d.clone()]).status, Status::Ok);
        d.upload_heap = Some(false);
        assert_eq!(rebar(&[i.clone(), d.clone()]).status, Status::Info);
        d.upload_heap = None;
        let unknown = rebar(&[i.clone(), d]);
        assert_eq!(unknown.status, Status::Info);
        assert!(unknown.summary.contains("can't tell"));
        let mut only_igpu = i;
        only_igpu.upload_heap = Some(false);
        assert_eq!(rebar(&[only_igpu]).status, Status::Info);
    }

    #[test]
    fn driver_age_thresholds() {
        let today = Ymd { y: 2026, m: 11, d: 27 };
        let dated = |days_ago: i64| {
            let mut g = gpu("dGPU", 0x10de, 8192, Some(false));
            let d = today.days() - days_ago;
            g.driver_date = Some(from_days(d));
            g
        };
        assert_eq!(driver_age(&[dated(100)], today)[0].status, Status::Ok);
        assert!(driver_age(&[dated(40)], today)[0].summary.contains("about 1 month old"), "{}", driver_age(&[dated(40)], today)[0].summary);
        assert!(driver_age(&[dated(10)], today)[0].summary.contains("less than a month old"));
        assert_eq!(driver_age(&[dated(200)], today)[0].status, Status::Info);
        assert_eq!(driver_age(&[dated(400)], today)[0].status, Status::Warn);
        assert_eq!(driver_age(&[gpu("x", 0x10de, 8192, Some(false))], today)[0].status, Status::Info);
        assert!(driver_age(&[gpu("Microsoft Basic Render Driver", 0x1414, 0, None)], today).is_empty());
    }

    fn from_days(z: i64) -> Ymd {
        // Inverse of Ymd::days (civil_from_days), test helper only.
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        Ymd { y: (y + i64::from(m <= 2)) as i32, m: m as u32, d: d as u32 }
    }
}
