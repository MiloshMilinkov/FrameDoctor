//! Activity sampler for Stutter Detective. Runs only while recording, every 500 ms:
//! per-process CPU and I/O (process times and I/O counters through limited handles),
//! per-process GPU use (PDH "GPU Engine" counters), and memory pressure (PDH).

use std::collections::HashMap;
use std::mem::size_of;
use std::time::Instant;

use framedoctor_core::analysis::{ProcSample, Sample};
use framedoctor_core::model::PcieLink;
use framedoctor_core::traits::ProbeError;
use windows::Win32::Foundation::STILL_ACTIVE;
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue,
    PdhOpenQueryW,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, GetProcessIoCounters, GetProcessTimes, IO_COUNTERS, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::core::{PCWSTR, w};

use crate::process::{OwnedHandle, filetime_u64, open, snapshot};

struct Tracked {
    handle: OwnedHandle,
    name: String,
    cpu: u64,
    io: u64,
}

struct Pdh {
    query: PDH_HQUERY,
    gpu: PDH_HCOUNTER,
    faults: PDH_HCOUNTER,
    avail: PDH_HCOUNTER,
}

impl Drop for Pdh {
    fn drop(&mut self) {
        // SAFETY: query opened by PdhOpenQueryW, closed once.
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

pub struct Sampler {
    game_pid: u32,
    procs: HashMap<u32, Tracked>,
    last: Instant,
    pdh: Option<Pdh>,
    /// Accumulated 3D-engine use of the game, per adapter LUID.
    game_3d: HashMap<u64, f64>,
}

fn times(h: &OwnedHandle) -> Option<(u64, u64)> {
    let (mut c, mut e, mut k, mut u) = Default::default();
    let mut io = IO_COUNTERS::default();
    // SAFETY: valid handle and out-pointers.
    unsafe {
        GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u).ok()?;
        GetProcessIoCounters(h.0, &mut io).ok()?;
    }
    Some((filetime_u64(k) + filetime_u64(u), io.ReadTransferCount + io.WriteTransferCount))
}

fn alive(h: &OwnedHandle) -> bool {
    let mut code = 0u32;
    // SAFETY: valid handle.
    unsafe { GetExitCodeProcess(h.0, &mut code) }.is_ok() && code == STILL_ACTIVE.0 as u32
}

fn add_counter(query: PDH_HQUERY, path: PCWSTR) -> Option<PDH_HCOUNTER> {
    let mut c = PDH_HCOUNTER::default();
    // SAFETY: valid query and NUL-terminated path.
    (unsafe { PdhAddEnglishCounterW(query, path, 0, &mut c) } == 0).then_some(c)
}

fn open_pdh() -> Option<Pdh> {
    let mut query = PDH_HQUERY::default();
    // SAFETY: out-pointer to a query handle.
    if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
        return None;
    }
    let gpu = add_counter(query, w!(r"\GPU Engine(*)\Utilization Percentage"));
    let faults = add_counter(query, w!(r"\Memory\Pages Input/sec"));
    let avail = add_counter(query, w!(r"\Memory\Available MBytes"));
    let (Some(gpu), Some(faults), Some(avail)) = (gpu, faults, avail) else {
        // SAFETY: closing the query we opened.
        unsafe { PdhCloseQuery(query) };
        return None;
    };
    // SAFETY: first collection primes the rate counters.
    unsafe { PdhCollectQueryData(query) };
    Some(Pdh { query, gpu, faults, avail })
}

fn single(counter: PDH_HCOUNTER) -> f64 {
    let mut v = PDH_FMT_COUNTERVALUE::default();
    // SAFETY: valid counter and out-pointer.
    if unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut v) } == 0 {
        // SAFETY: PDH_FMT_DOUBLE fills the double member.
        unsafe { v.Anonymous.doubleValue }
    } else {
        0.0
    }
}

/// `pid_1234_luid_0x00000000_0x0000F7FA_phys_0_eng_0_engtype_3D` → (pid, luid, engine type)
pub fn parse_engine_instance(name: &str) -> Option<(u32, u64, String)> {
    let parts: Vec<&str> = name.split('_').collect();
    let at = |key: &str| parts.iter().position(|p| *p == key);
    let pid = parts.get(at("pid")? + 1)?.parse().ok()?;
    let l = at("luid")?;
    let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok();
    let luid = (hex(parts.get(l + 1)?)? << 32) | hex(parts.get(l + 2)?)?;
    let engtype = parts.get(at("engtype")? + 1..)?.join("_");
    Some((pid, luid, engtype))
}

/// GPU use per pid: for each engine type, the sum over that pid's engines; then the max type.
fn gpu_by_pid(counter: PDH_HCOUNTER) -> Vec<(u32, u64, String, f64)> {
    let mut size = 0u32;
    let mut count = 0u32;
    // SAFETY: size query, then a buffer of that many bytes, aligned for the item struct.
    unsafe {
        let rc = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
        if rc != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        let items = (size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()) + 1;
        let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); items];
        let mut bytes = (buf.len() * size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()) as u32;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(buf.as_mut_ptr())) != 0 {
            return Vec::new();
        }
        buf.truncate(count as usize);
        buf.iter()
            .filter_map(|item| {
                let name = item.szName.to_string().ok()?;
                let (pid, luid, eng) = parse_engine_instance(&name)?;
                Some((pid, luid, eng, item.FmtValue.Anonymous.doubleValue))
            })
            .collect()
    }
}

impl Sampler {
    pub fn new(game_pid: u32) -> Result<Sampler, ProbeError> {
        let mut s = Sampler { game_pid, procs: HashMap::new(), last: Instant::now(), pdh: open_pdh(), game_3d: HashMap::new() };
        s.refresh();
        s.last = Instant::now();
        Ok(s)
    }

    /// Opens newly started processes and drops exited ones, keeping their CPU/IO baselines.
    fn refresh(&mut self) -> Vec<(u32, u64, u64)> {
        let mut deltas = Vec::new();
        let snap = snapshot();
        let live: std::collections::HashSet<u32> = snap.iter().map(|p| p.pid).collect();
        // alive() also catches a reused pid whose old process we still hold.
        self.procs.retain(|pid, t| live.contains(pid) && alive(&t.handle));
        for p in snap.iter().filter(|p| p.pid > 4) {
            match self.procs.get_mut(&p.pid) {
                Some(t) => {
                    if let Some((cpu, io)) = times(&t.handle) {
                        deltas.push((p.pid, cpu.saturating_sub(t.cpu), io.saturating_sub(t.io)));
                        t.cpu = cpu;
                        t.io = io;
                    }
                }
                None => {
                    if let Some(h) = open(p.pid, PROCESS_QUERY_LIMITED_INFORMATION)
                        && let Some((cpu, io)) = times(&h)
                    {
                        self.procs.insert(p.pid, Tracked { handle: h, name: p.name.clone(), cpu, io });
                    }
                }
            }
        }
        deltas
    }

    /// Activity since the previous call. `t_ms` is the sample's time on the recording clock.
    pub fn sample(&mut self, t_ms: f64) -> Sample {
        let elapsed = self.last.elapsed().as_secs_f64().max(0.001);
        self.last = Instant::now();
        let deltas = self.refresh();

        let mut gpu: HashMap<u32, f32> = HashMap::new();
        let (mut faults, mut avail) = (0.0f32, 0.0f32);
        if let Some(pdh) = &self.pdh {
            // SAFETY: valid query.
            unsafe { PdhCollectQueryData(pdh.query) };
            let mut per_type: HashMap<(u32, String), f64> = HashMap::new();
            for (pid, luid, eng, v) in gpu_by_pid(pdh.gpu) {
                if pid == self.game_pid && eng.eq_ignore_ascii_case("3D") {
                    *self.game_3d.entry(luid).or_default() += v;
                }
                *per_type.entry((pid, eng)).or_default() += v;
            }
            for ((pid, _), v) in per_type {
                let e = gpu.entry(pid).or_default();
                *e = e.max(v.min(100.0) as f32);
            }
            faults = single(pdh.faults) as f32;
            avail = single(pdh.avail) as f32;
        }

        let procs = deltas
            .into_iter()
            .filter_map(|(pid, cpu, io)| {
                let cpu_pct = (cpu as f64 / (elapsed * 1e7) * 100.0) as f32;
                let io_bps = io as f64 / elapsed;
                let gpu_pct = gpu.get(&pid).copied().unwrap_or(0.0);
                (cpu_pct > 0.0 || io_bps > 0.0 || gpu_pct > 0.0 || pid == self.game_pid).then(|| ProcSample {
                    pid,
                    name: self.procs.get(&pid).map(|t| t.name.clone()).unwrap_or_default(),
                    cpu_pct,
                    io_bps,
                    gpu_pct,
                })
            })
            .collect();
        Sample { t_ms, procs, hard_faults_ps: faults, avail_mb: avail }
    }

    /// The adapter the game used most for 3D, if any GPU use was seen.
    pub fn game_luid(&self) -> Option<u64> {
        self.game_3d.iter().filter(|(_, v)| **v > 0.0).max_by(|a, b| a.1.total_cmp(b.1)).map(|(luid, _)| *luid)
    }

    /// PCIe links right now (under load while the game runs).
    pub fn pcie_now(&self) -> Vec<PcieLink> {
        crate::gpu::pcie_links().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_instance_names() {
        assert_eq!(
            parse_engine_instance("pid_1234_luid_0x00000000_0x0000F7FA_phys_0_eng_0_engtype_3D"),
            Some((1234, 0xF7FA, "3D".to_string()))
        );
        assert_eq!(
            parse_engine_instance("pid_8_luid_0x00000001_0x00000002_phys_0_eng_3_engtype_VideoDecode"),
            Some((8, (1u64 << 32) | 2, "VideoDecode".to_string()))
        );
        assert_eq!(parse_engine_instance("garbage"), None);
    }

    #[test]
    fn samples_this_process() {
        let me = std::process::id();
        let mut s = Sampler::new(me).unwrap();
        let mut x = 0u64;
        for i in 0..20_000_000u64 {
            x = x.wrapping_mul(31).wrapping_add(i);
        }
        std::hint::black_box(x);
        let sample = s.sample(500.0);
        let mine = sample.procs.iter().find(|p| p.pid == me).expect("own process sampled");
        assert!(mine.cpu_pct > 0.0, "{mine:?}");
        assert!(sample.avail_mb > 0.0 || s.pdh.is_none());
    }
}
