//! One Stutter Detective recording: PresentMon for frame times plus the activity sampler,
//! then analysis and a saved session file. Runs only while recording.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use framedoctor_core::analysis::{Sample, analyze, rendered_frames};
use framedoctor_core::model::PcieLink;
use framedoctor_core::presentmon::{PmFailure, classify_failure, parse_csv};
use framedoctor_core::record::{self, SessionMeta, SessionRecord, SessionSummary};
use framedoctor_core::traits::ActionError;

use framedoctor_core::clock::unix_now;

use crate::presentmon::{Runner, RunnerExit, is_recording_file, sidecar_path};
use crate::qpc;
use crate::sampler::Sampler;

pub const KEEP_SESSIONS: usize = 20;

/// Progress lines for diagnosing recordings, printed when `FRAMEDOCTOR_TRACE` is set.
fn trace(msg: &str) {
    if std::env::var_os("FRAMEDOCTOR_TRACE").is_some() {
        eprintln!("[recorder] {msg}");
    }
}
const SAMPLE_EVERY: Duration = Duration::from_millis(500);
const FIRST_PCIE_AFTER: Duration = Duration::from_secs(10);
const PCIE_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordError {
    /// PresentMon needs admin or Performance Log Users membership.
    AccessDenied,
    /// The user declined the UAC prompt.
    Declined,
    /// PresentMon ran but recorded no frames (game closed at once, or not a DirectX/Vulkan/OpenGL game).
    NoFrames,
    Other(String),
}

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordError::AccessDenied => f.write_str("Recording needs permission (admin or Performance Log Users)."),
            RecordError::Declined => f.write_str("The administrator prompt was declined."),
            RecordError::NoFrames => f.write_str("No frames were recorded."),
            RecordError::Other(s) => f.write_str(s),
        }
    }
}

struct SamplerOut {
    samples: Vec<Sample>,
    luid: Option<u64>,
    pcie: Vec<PcieLink>,
}

pub struct Recorder {
    dir: PathBuf,
    runner: Runner,
    pid: u32,
    game: String,
    exe: PathBuf,
    csv: PathBuf,
    log: PathBuf,
    start_qpc: u64,
    started_unix: i64,
    elevated: bool,
    stop: Arc<AtomicBool>,
    sampler: Option<JoinHandle<SamplerOut>>,
}

/// Keeps, per GPU, the reading with the highest link generation seen.
fn merge_pcie(best: &mut Vec<PcieLink>, now: Vec<PcieLink>) {
    for l in now {
        match best.iter_mut().find(|b| b.gpu == l.gpu) {
            Some(b) if l.current_gen > b.current_gen || (l.current_gen == b.current_gen && l.current_width > b.current_width) => *b = l,
            Some(_) => {}
            None => best.push(l),
        }
    }
}

/// Removes leftovers of recordings that never finished (`.recording-*` older than a day,
/// or any whose PresentMon is gone).
fn clean_stale(dir: &Path) {
    let day = Duration::from_secs(24 * 3600);
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > day);
        if is_recording_file(&name) && (old || name.ends_with(".csv")) {
            let _ = fs::remove_file(e.path());
        }
    }
}


fn failure(exit: &RunnerExit) -> RecordError {
    match classify_failure(exit.code, &exit.output) {
        PmFailure::AccessDenied => RecordError::AccessDenied,
        PmFailure::Other(s) => RecordError::Other(s),
    }
}

impl Recorder {
    /// Starts recording process `pid`. Without `elevated`, an access error is reported within ~1.5 s.
    pub fn start(dir: &Path, pid: u32, game: &str, exe: &Path, elevated: bool) -> Result<Recorder, RecordError> {
        fs::create_dir_all(dir).map_err(|e| RecordError::Other(e.to_string()))?;
        clean_stale(dir);
        let csv = dir.join(format!(".recording-{pid}.csv"));
        let log = dir.join(format!(".recording-{pid}.log"));
        let _ = fs::remove_file(&csv);
        let start_qpc = qpc::now();
        trace(&format!("starting PresentMon for pid {pid} (elevated: {elevated})"));
        let mut runner = Runner::start(&sidecar_path(), pid, &csv, &log, elevated).map_err(|e| match e {
            ActionError::NeedsElevation => RecordError::Declined,
            other => RecordError::Other(other.to_string()),
        })?;
        if !elevated {
            let deadline = Instant::now() + Duration::from_millis(1500);
            while Instant::now() < deadline {
                if let Some(exit) = runner.try_exit() {
                    return Err(failure(&exit));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        trace("PresentMon started");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let sampler = std::thread::Builder::new()
            .name("stutter-sampler".into())
            .spawn(move || {
                let freq = qpc::freq().max(1) as f64;
                let mut sampler = Sampler::new(pid).ok();
                let mut out = SamplerOut { samples: Vec::new(), luid: None, pcie: Vec::new() };
                let started = Instant::now();
                let mut next_pcie = started + FIRST_PCIE_AFTER;
                while !stop_flag.load(Ordering::Relaxed) {
                    std::thread::sleep(SAMPLE_EVERY);
                    let Some(s) = sampler.as_mut() else { continue };
                    let t_ms = qpc::now().saturating_sub(start_qpc) as f64 * 1000.0 / freq;
                    out.samples.push(s.sample(t_ms));
                    if Instant::now() >= next_pcie {
                        merge_pcie(&mut out.pcie, s.pcie_now());
                        next_pcie = Instant::now() + PCIE_EVERY;
                    }
                }
                if let Some(s) = sampler {
                    out.luid = s.game_luid();
                }
                out
            })
            .map_err(|e| RecordError::Other(e.to_string()))?;
        Ok(Recorder {
            dir: dir.to_path_buf(),
            runner,
            pid,
            game: game.to_string(),
            exe: exe.to_path_buf(),
            csv,
            log,
            start_qpc,
            started_unix: unix_now(),
            elevated,
            stop,
            sampler: Some(sampler),
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn game(&self) -> &str {
        &self.game
    }

    pub fn started_unix(&self) -> i64 {
        self.started_unix
    }

    /// Ends the recording (whether or not the game is still running), analyses it and saves the session.
    pub fn stop(mut self) -> Result<SessionSummary, RecordError> {
        let exit = self.runner.stop();
        trace(&format!("PresentMon exit code {}", exit.code));
        self.stop.store(true, Ordering::Relaxed);
        let sampled = self.sampler.take().and_then(|h| h.join().ok()).unwrap_or(SamplerOut { samples: Vec::new(), luid: None, pcie: Vec::new() });
        trace(&format!("sampler joined: {} samples", sampled.samples.len()));
        let text = fs::read_to_string(&self.csv);
        trace(&format!("csv read: {}; PresentMon output:\n{}", text.is_ok(), exit.output.trim_end()));
        let _ = fs::remove_file(&self.csv);
        if text.as_ref().is_ok_and(|t| t.lines().count() > 1) {
            let _ = fs::remove_file(&self.log);
        }
        let text = match text {
            Ok(t) => t,
            Err(_) if !self.elevated && exit.code != 0 => return Err(failure(&exit)),
            Err(_) => return Err(RecordError::NoFrames),
        };
        let frames = parse_csv(&text, qpc::freq(), self.start_qpc).map_err(RecordError::Other)?;
        trace(&format!("parsed {} frames", frames.len()));
        if frames.is_empty() {
            return Err(RecordError::NoFrames);
        }
        let analysis = analyze(&frames, &sampled.samples, self.pid);
        // Keep the frames the game rendered, so the chart matches the analysis.
        let frames = rendered_frames(&frames).0;
        let rec = SessionRecord {
            meta: SessionMeta {
                id: String::new(),
                game: self.game.clone(),
                exe: self.exe.clone(),
                started_unix: self.started_unix,
                duration_s: analysis.summary.duration_s,
                game_luid: sampled.luid,
                pid: self.pid,
                pcie: sampled.pcie,
                elevated: self.elevated,
            },
            frames,
            samples: sampled.samples,
            analysis,
        };
        let summary = record::save(&self.dir, rec).map_err(|e| RecordError::Other(format!("couldn't save the session: {e}")))?;
        record::prune(&self.dir, KEEP_SESSIONS);
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcie_merge_keeps_best_reading() {
        let l = |gpu: &str, g, w| PcieLink { gpu: gpu.into(), current_width: w, max_width: 16, current_gen: g, max_gen: 5 };
        let mut best = vec![];
        merge_pcie(&mut best, vec![l("a", 1, 16)]);
        merge_pcie(&mut best, vec![l("a", 4, 16), l("b", 3, 8)]);
        merge_pcie(&mut best, vec![l("a", 2, 16)]);
        assert_eq!(best, vec![l("a", 4, 16), l("b", 3, 8)]);
    }
}
