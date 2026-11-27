//! Stutter Detective analysis: frame-time summary, spikes, and the likely cause of each.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// One presented frame: when it started (ms since recording start) and its frame time.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub t_ms: f64,
    pub frame_ms: f32,
}

/// One process's activity during a sample interval.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcSample {
    pub pid: u32,
    pub name: String,
    /// Percent of one CPU core (100 = one full core).
    pub cpu_pct: f32,
    /// Disk and other I/O, bytes per second.
    pub io_bps: f64,
    /// Highest GPU engine use, percent.
    pub gpu_pct: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub t_ms: f64,
    pub procs: Vec<ProcSample>,
    /// Hard page faults per second (Windows reading memory back from disk).
    pub hard_faults_ps: f32,
    pub avail_mb: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CauseKind {
    WindowsUpdate,
    Antivirus,
    Sync,
    Indexer,
    OtherProcess,
    MemoryPressure,
    GameItself,
    NoneFound,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cause {
    pub kind: CauseKind,
    pub process: Option<String>,
    pub evidence: String,
    /// How far above its threshold the activity was (1.0 = just at it).
    pub score: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spike {
    pub t_ms: f64,
    pub frame_ms: f32,
    pub baseline_ms: f32,
    pub causes: Vec<Cause>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub frames: usize,
    pub duration_s: f32,
    pub avg_fps: f32,
    pub low1_fps: f32,
    pub low01_fps: f32,
    pub p99_ms: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offender {
    pub name: String,
    pub spikes: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    pub summary: Summary,
    pub spikes: Vec<Spike>,
    pub offenders: Vec<Offender>,
}

const WINDOW_MS: f64 = 1000.0;
const MERGE_MS: f64 = 250.0;
const CAUSE_BEFORE_MS: f64 = 1000.0;
const CAUSE_AFTER_MS: f64 = 500.0;
const CPU_MIN: f32 = 15.0;
const IO_MIN: f64 = 5.0 * 1024.0 * 1024.0;
const GPU_MIN: f32 = 10.0;
const HARD_FAULTS_MIN: f32 = 1000.0;
const OFFENDER_MIN: u32 = 3;

/// The kind of outside cause an exe name points to.
pub fn category(exe_name: &str) -> CauseKind {
    let n = exe_name.to_lowercase();
    let n = n.trim_end_matches(".exe");
    match n {
        "tiworker" | "trustedinstaller" | "mousocoreworker" | "usoclient" | "waasmedicagent" | "wuauclt" | "musnotification" => {
            CauseKind::WindowsUpdate
        }
        "msmpeng" | "mpdefendercoreservice" | "nissrv" | "mpcmdrun" | "avp" | "ekrn" | "bdservicehost" | "avastsvc" | "avgsvc"
        | "mbamservice" | "nortonsecurity" | "mcshield" => CauseKind::Antivirus,
        "onedrive" | "dropbox" | "googledrivefs" | "icloud" | "iclouddrive" | "megasync" | "synctrayzor" | "syncthing" => CauseKind::Sync,
        "searchindexer" | "searchprotocolhost" | "searchfilterhost" => CauseKind::Indexer,
        _ => CauseKind::OtherProcess,
    }
}

/// FrameDoctor and its PresentMon sidecar: their own work while recording is never a cause.
fn is_own_tool(exe_name: &str) -> bool {
    let n = exe_name.to_lowercase();
    n.starts_with("presentmon") || n == "framedoctor.exe"
}

fn summarize(frames: &[Frame]) -> Summary {
    let n = frames.len();
    if n == 0 {
        return Summary::default();
    }
    let total_ms: f64 = frames.iter().map(|f| f64::from(f.frame_ms)).sum();
    let mut sorted: Vec<f32> = frames.iter().map(|f| f.frame_ms).collect();
    sorted.sort_by(|a, b| b.total_cmp(a)); // slowest first
    let low = |pct: f64| {
        let k = ((n as f64 * pct).ceil() as usize).clamp(1, n);
        let mean = sorted[..k].iter().map(|v| f64::from(*v)).sum::<f64>() / k as f64;
        if mean > 0.0 { (1000.0 / mean) as f32 } else { 0.0 }
    };
    let p99_index = ((n - 1) as f64 * 0.01).round() as usize;
    Summary {
        frames: n,
        duration_s: (total_ms / 1000.0) as f32,
        avg_fps: if total_ms > 0.0 { (n as f64 / (total_ms / 1000.0)) as f32 } else { 0.0 },
        low1_fps: low(0.01),
        low01_fps: low(0.001),
        p99_ms: sorted[p99_index],
    }
}

/// Frames that are at least 2× the median of the previous second and at least 4 ms over it.
/// The first second is not judged (no baseline yet). Spikes within 250 ms merge into the largest.
fn find_spikes(frames: &[Frame]) -> Vec<Spike> {
    let Some(first) = frames.first() else { return Vec::new() };
    let mut window: Vec<f32> = Vec::new();
    let mut start = 0;
    let mut out: Vec<Spike> = Vec::new();
    for (i, f) in frames.iter().enumerate() {
        while start < i && frames[start].t_ms < f.t_ms - WINDOW_MS {
            let v = frames[start].frame_ms;
            let idx = window.partition_point(|x| x.total_cmp(&v).is_lt());
            if idx < window.len() {
                window.remove(idx);
            }
            start += 1;
        }
        if f.t_ms - first.t_ms >= WINDOW_MS && window.len() >= 5 {
            let median = window[window.len() / 2];
            if f.frame_ms >= 2.0 * median && f.frame_ms >= median + 4.0 {
                let spike = Spike { t_ms: f.t_ms, frame_ms: f.frame_ms, baseline_ms: median, causes: Vec::new() };
                match out.last_mut() {
                    Some(last) if spike.t_ms - last.t_ms <= MERGE_MS => {
                        if spike.frame_ms > last.frame_ms {
                            *last = spike;
                        }
                    }
                    _ => out.push(spike),
                }
            }
        }
        let idx = window.partition_point(|x| x.total_cmp(&f.frame_ms).is_lt());
        window.insert(idx, f.frame_ms);
    }
    out
}

/// One process's activity across all samples (0 where it wasn't active).
struct Series {
    name: String,
    cpu: Vec<f32>,
    io: Vec<f64>,
    gpu: Vec<f32>,
    cpu_median: f32,
    io_median: f64,
}

fn median_f32(v: &[f32]) -> f32 {
    let mut c = v.to_vec();
    if c.is_empty() {
        return 0.0;
    }
    let mid = c.len() / 2;
    *c.select_nth_unstable_by(mid, |a, b| a.total_cmp(b)).1
}

fn median_f64(v: &[f64]) -> f64 {
    let mut c = v.to_vec();
    if c.is_empty() {
        return 0.0;
    }
    let mid = c.len() / 2;
    *c.select_nth_unstable_by(mid, |a, b| a.total_cmp(b)).1
}

fn series(samples: &[Sample]) -> HashMap<u32, Series> {
    let n = samples.len();
    let mut map: HashMap<u32, Series> = HashMap::new();
    for (i, s) in samples.iter().enumerate() {
        for p in &s.procs {
            let e = map.entry(p.pid).or_insert_with(|| Series {
                name: p.name.clone(),
                cpu: vec![0.0; n],
                io: vec![0.0; n],
                gpu: vec![0.0; n],
                cpu_median: 0.0,
                io_median: 0.0,
            });
            e.cpu[i] = p.cpu_pct;
            e.io[i] = p.io_bps;
            e.gpu[i] = p.gpu_pct;
        }
    }
    for s in map.values_mut() {
        s.cpu_median = median_f32(&s.cpu);
        s.io_median = median_f64(&s.io);
    }
    map
}

const MB: f64 = 1024.0 * 1024.0;

/// Scores one process in samples `lo..hi`; `None` when nothing crossed its thresholds.
fn score(s: &Series, lo: usize, hi: usize, with_gpu: bool) -> Option<(f32, f32, f64, f32)> {
    let cpu = s.cpu[lo..hi].iter().copied().fold(0.0f32, f32::max);
    let io = s.io[lo..hi].iter().copied().fold(0.0f64, f64::max);
    let gpu = s.gpu[lo..hi].iter().copied().fold(0.0f32, f32::max);
    let cpu_thr = (3.0 * s.cpu_median).max(CPU_MIN);
    let io_thr = (3.0 * s.io_median).max(IO_MIN);
    let mut best = 0.0f32;
    if cpu >= cpu_thr {
        best = best.max(cpu / cpu_thr);
    }
    if io >= io_thr {
        best = best.max((io / io_thr) as f32);
    }
    if with_gpu && gpu >= GPU_MIN {
        best = best.max(gpu / GPU_MIN);
    }
    (best > 0.0).then_some((best, cpu, io, gpu))
}

fn causes_for(spike: &Spike, samples: &[Sample], procs: &HashMap<u32, Series>, game_pid: u32) -> Vec<Cause> {
    let lo = samples.partition_point(|s| s.t_ms < spike.t_ms - CAUSE_BEFORE_MS);
    let hi = samples.partition_point(|s| s.t_ms <= spike.t_ms + CAUSE_AFTER_MS);
    let mut causes = Vec::new();
    if lo < hi {
        for s in procs.iter().filter(|(pid, s)| **pid != game_pid && !is_own_tool(&s.name)).map(|(_, s)| s) {
            if let Some((score, cpu, io, gpu)) = score(s, lo, hi, true) {
                let gpu_text = if gpu >= 1.0 { format!(", {gpu:.0} % GPU") } else { String::new() };
                causes.push(Cause {
                    kind: category(&s.name),
                    process: Some(s.name.clone()),
                    evidence: format!("{}: {cpu:.0} % CPU, {:.0} MB/s disk{gpu_text}", s.name, io / MB),
                    score,
                });
            }
        }
        let window = &samples[lo..hi];
        let faults = window.iter().map(|s| s.hard_faults_ps).fold(0.0f32, f32::max);
        if faults >= HARD_FAULTS_MIN {
            let avail = window.iter().map(|s| s.avail_mb).fold(f32::INFINITY, f32::min);
            causes.push(Cause {
                kind: CauseKind::MemoryPressure,
                process: None,
                evidence: format!("Windows read {faults:.0} pages/s back from disk (hard faults); {avail:.0} MB of RAM free"),
                score: faults / HARD_FAULTS_MIN,
            });
        }
    }
    causes.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.evidence.cmp(&b.evidence)));
    causes.truncate(2);
    if causes.is_empty()
        && lo < hi
        && let Some(game) = procs.get(&game_pid)
        && let Some((score, cpu, io, _)) = score(game, lo, hi, false)
    {
        causes.push(Cause {
            kind: CauseKind::GameItself,
            process: Some(game.name.clone()),
            evidence: format!("{} (the game): {cpu:.0} % CPU, {:.0} MB/s disk — probably loading or compiling shaders", game.name, io / MB),
            score,
        });
    }
    if causes.is_empty() {
        causes.push(Cause {
            kind: CauseKind::NoneFound,
            process: None,
            evidence: "No other process, disk or memory activity stood out around this frame.".into(),
            score: 0.0,
        });
    }
    causes
}

/// Summary, spikes with their likely causes, and processes behind 3 or more spikes.
pub fn analyze(frames: &[Frame], samples: &[Sample], game_pid: u32) -> Analysis {
    let summary = summarize(frames);
    let mut spikes = find_spikes(frames);
    let procs = series(samples);
    let mut counts: HashMap<String, u32> = HashMap::new();
    for spike in &mut spikes {
        spike.causes = causes_for(spike, samples, &procs, game_pid);
        let mut named: Vec<&String> = spike.causes.iter().filter(|c| c.kind != CauseKind::GameItself).filter_map(|c| c.process.as_ref()).collect();
        named.dedup();
        for name in named {
            *counts.entry(name.clone()).or_default() += 1;
        }
    }
    let mut offenders: Vec<Offender> = counts.into_iter().filter(|(_, n)| *n >= OFFENDER_MIN).map(|(name, spikes)| Offender { name, spikes }).collect();
    offenders.sort_by(|a, b| b.spikes.cmp(&a.spikes).then_with(|| a.name.cmp(&b.name)));
    Analysis { summary, spikes, offenders }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: u32 = 100;

    fn steady(seconds: f64, ms: f32) -> Vec<Frame> {
        let mut out = Vec::new();
        let mut t = 0.0;
        while t < seconds * 1000.0 {
            t += f64::from(ms);
            out.push(Frame { t_ms: t, frame_ms: ms });
        }
        out
    }

    /// Replaces the frame closest to `at_ms` with one of `ms`.
    fn put(frames: &mut [Frame], at_ms: f64, ms: f32) {
        let i = frames.iter().position(|f| f.t_ms >= at_ms).unwrap();
        frames[i].frame_ms = ms;
    }

    fn proc_(pid: u32, name: &str, cpu: f32, io_mb: f64, gpu: f32) -> ProcSample {
        ProcSample { pid, name: name.into(), cpu_pct: cpu, io_bps: io_mb * 1024.0 * 1024.0, gpu_pct: gpu }
    }

    /// Samples every 500 ms for `seconds`; `f(t_ms)` gives the processes active in each.
    fn samples(seconds: f64, f: impl Fn(f64) -> Vec<ProcSample>) -> Vec<Sample> {
        let mut out = Vec::new();
        let mut t = 0.0;
        while t <= seconds * 1000.0 {
            out.push(Sample { t_ms: t, procs: f(t), hard_faults_ps: 0.0, avail_mb: 8000.0 });
            t += 500.0;
        }
        out
    }

    fn quiet(t: f64) -> Vec<ProcSample> {
        let _ = t;
        vec![proc_(GAME, "game.exe", 80.0, 1.0, 90.0), proc_(7, "MsMpEng.exe", 1.0, 0.1, 0.0)]
    }

    #[test]
    fn summary_steady() {
        let a = analyze(&steady(60.0, 16.7), &[], GAME);
        assert!((59.8..=60.0).contains(&a.summary.avg_fps), "{}", a.summary.avg_fps);
        assert!((a.summary.p99_ms - 16.7).abs() < 0.01);
        assert!(a.spikes.is_empty());
        assert!((59.0..=61.0).contains(&a.summary.duration_s));
    }

    #[test]
    fn lows_follow_slowest_frames() {
        let mut f = steady(10.0, 10.0);
        for i in 0..6 {
            f[100 + i * 100].frame_ms = 50.0; // 6 of ~1000 frames
        }
        let a = analyze(&f, &[], GAME);
        assert!((a.summary.low1_fps - 1000.0 / ((6.0 * 50.0 + 4.0 * 10.0) / 10.0)).abs() < 1.0, "{}", a.summary.low1_fps);
        assert!((a.summary.low01_fps - 20.0).abs() < 0.5, "{}", a.summary.low01_fps);
    }

    #[test]
    fn detects_hitch_and_merges() {
        let mut f = steady(60.0, 16.7);
        put(&mut f, 10_000.0, 80.0);
        put(&mut f, 20_000.0, 50.0);
        put(&mut f, 20_100.0, 60.0);
        let a = analyze(&f, &[], GAME);
        assert_eq!(a.spikes.len(), 2, "{:?}", a.spikes);
        assert_eq!(a.spikes[0].frame_ms, 80.0);
        assert_eq!(a.spikes[1].frame_ms, 60.0);
        assert!((a.spikes[0].baseline_ms - 16.7).abs() < 0.01);
    }

    #[test]
    fn small_jitter_not_spike() {
        let mut f = steady(30.0, 16.7);
        put(&mut f, 10_000.0, 30.0);
        assert!(analyze(&f, &[], GAME).spikes.is_empty());
    }

    #[test]
    fn plus_4ms_rule_at_very_high_fps() {
        let mut f = steady(10.0, 2.0);
        put(&mut f, 5_000.0, 5.0);
        assert!(analyze(&f, &[], GAME).spikes.is_empty(), "below median + 4 ms");
        put(&mut f, 7_000.0, 6.5);
        assert_eq!(analyze(&f, &[], GAME).spikes.len(), 1);
    }

    #[test]
    fn first_second_not_judged() {
        let mut f = steady(10.0, 16.7);
        f[2].frame_ms = 200.0; // shader compile on the very first frames
        assert!(analyze(&f, &[], GAME).spikes.is_empty());
    }

    #[test]
    fn names_antivirus() {
        let mut f = steady(60.0, 16.7);
        put(&mut f, 10_000.0, 80.0);
        let s = samples(60.0, |t| {
            let mut v = quiet(t);
            if (9_500.0..=10_000.0).contains(&t) {
                v[1].cpu_pct = 45.0;
                v[1].io_bps = 30.0 * 1024.0 * 1024.0;
            }
            v
        });
        let a = analyze(&f, &s, GAME);
        let c = &a.spikes[0].causes[0];
        assert_eq!(c.kind, CauseKind::Antivirus);
        assert_eq!(c.process.as_deref(), Some("MsMpEng.exe"));
        assert!(c.evidence.contains("MsMpEng.exe") && c.evidence.contains("45"), "{}", c.evidence);
    }

    #[test]
    fn game_itself_when_only_game_active() {
        let mut f = steady(60.0, 16.7);
        put(&mut f, 10_000.0, 80.0);
        let s = samples(60.0, |t| {
            let mut v = quiet(t);
            if (9_500.0..=10_000.0).contains(&t) {
                v[0].io_bps = 200.0 * 1024.0 * 1024.0;
            }
            v
        });
        assert_eq!(analyze(&f, &s, GAME).spikes[0].causes[0].kind, CauseKind::GameItself);
    }

    #[test]
    fn memory_pressure() {
        let mut f = steady(60.0, 16.7);
        put(&mut f, 10_000.0, 80.0);
        let mut s = samples(60.0, quiet);
        for x in s.iter_mut().filter(|x| (9_500.0..=10_000.0).contains(&x.t_ms)) {
            x.hard_faults_ps = 2500.0;
        }
        assert_eq!(analyze(&f, &s, GAME).spikes[0].causes[0].kind, CauseKind::MemoryPressure);
    }

    #[test]
    fn none_found() {
        let mut f = steady(60.0, 16.7);
        put(&mut f, 10_000.0, 80.0);
        let a = analyze(&f, &samples(60.0, quiet), GAME);
        assert_eq!(a.spikes[0].causes.len(), 1);
        assert_eq!(a.spikes[0].causes[0].kind, CauseKind::NoneFound);
    }

    #[test]
    fn at_most_two_causes_ranked() {
        let mut f = steady(60.0, 16.7);
        put(&mut f, 10_000.0, 80.0);
        let s = samples(60.0, |t| {
            let mut v = quiet(t);
            if (9_500.0..=10_000.0).contains(&t) {
                v.push(proc_(8, "OneDrive.exe", 20.0, 0.0, 0.0));
                v.push(proc_(9, "SearchIndexer.exe", 90.0, 0.0, 0.0));
                v.push(proc_(10, "chrome.exe", 30.0, 0.0, 0.0));
            }
            v
        });
        let causes = &analyze(&f, &s, GAME).spikes[0].causes;
        assert_eq!(causes.len(), 2);
        assert_eq!(causes[0].kind, CauseKind::Indexer);
        assert_eq!(causes[1].process.as_deref(), Some("chrome.exe"));
    }

    #[test]
    fn offenders_counted() {
        let mut f = steady(60.0, 16.7);
        for at in [10_000.0, 20_000.0, 30_000.0] {
            put(&mut f, at, 80.0);
        }
        let s = samples(60.0, |t| {
            let mut v = quiet(t);
            if [10_000.0, 20_000.0, 30_000.0].iter().any(|at| (at - 500.0..=*at).contains(&t)) {
                v.push(proc_(8, "OneDrive.exe", 40.0, 20.0, 0.0));
            }
            v
        });
        let a = analyze(&f, &s, GAME);
        assert_eq!(a.offenders, vec![Offender { name: "OneDrive.exe".into(), spikes: 3 }]);
    }

    #[test]
    fn own_tools_are_never_a_cause() {
        let mut f = steady(60.0, 16.7);
        put(&mut f, 10_000.0, 80.0);
        let s = samples(60.0, |t| {
            let mut v = quiet(t);
            if (9_500.0..=10_000.0).contains(&t) {
                v.push(proc_(11, "presentmon-x86_64-pc-windows-msvc.exe", 40.0, 0.0, 0.0));
                v.push(proc_(12, "FrameDoctor.exe", 40.0, 0.0, 0.0));
            }
            v
        });
        assert_eq!(analyze(&f, &s, GAME).spikes[0].causes[0].kind, CauseKind::NoneFound);
    }

    #[test]
    fn categories() {
        assert_eq!(category("TiWorker.exe"), CauseKind::WindowsUpdate);
        assert_eq!(category("msmpeng.exe"), CauseKind::Antivirus);
        assert_eq!(category("GoogleDriveFS.exe"), CauseKind::Sync);
        assert_eq!(category("SearchProtocolHost.exe"), CauseKind::Indexer);
        assert_eq!(category("chrome.exe"), CauseKind::OtherProcess);
    }

    #[test]
    fn empty_input() {
        let a = analyze(&[], &[], GAME);
        assert_eq!(a.summary.frames, 0);
        assert_eq!(a.summary.avg_fps, 0.0);
        assert!(a.spikes.is_empty());
    }

    #[test]
    #[cfg_attr(debug_assertions, ignore = "timing check; run with --release")]
    fn long_session_fast() {
        let mut f = steady(3.0 * 3600.0, 6.94);
        for i in (1000..f.len()).step_by(20_000) {
            f[i].frame_ms = 40.0;
        }
        let s = samples(3.0 * 3600.0, quiet);
        let t = std::time::Instant::now();
        let a = analyze(&f, &s, GAME);
        assert!(t.elapsed().as_secs_f64() < 2.0, "took {:?}", t.elapsed());
        assert!(a.spikes.len() > 50);
    }
}
