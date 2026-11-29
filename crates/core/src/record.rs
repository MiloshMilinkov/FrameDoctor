//! Recorded sessions on disk: `<id>.json` (everything) plus `<id>.summary.json` (for the list).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::analysis::{Analysis, Frame, Sample, analyze, rendered_frames};
use crate::model::PcieLink;
use crate::store::save_json;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionMeta {
    pub id: String,
    pub game: String,
    pub exe: PathBuf,
    pub started_unix: i64,
    pub duration_s: f32,
    /// Adapter the game used most for 3D.
    pub game_luid: Option<u64>,
    /// The recorded game's process id (0 in recordings made before it was stored).
    #[serde(default)]
    pub pid: u32,
    /// PCIe links read during the recording (under load).
    pub pcie: Vec<PcieLink>,
    /// Recorded with an admin prompt rather than group membership.
    pub elevated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub meta: SessionMeta,
    pub frames: Vec<Frame>,
    pub samples: Vec<Sample>,
    pub analysis: Analysis,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: String,
    pub game: String,
    pub started_unix: i64,
    pub duration_s: f32,
    pub avg_fps: f32,
    pub low1_fps: f32,
    pub spikes: usize,
    /// PCIe links read during the recording, so Health Check needn't load the whole session.
    #[serde(default)]
    pub pcie: Vec<PcieLink>,
}

fn slug(game: &str) -> String {
    let mut out = String::new();
    for c in game.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let s: String = out.trim_matches('-').chars().take(40).collect();
    if s.is_empty() { "game".into() } else { s.trim_end_matches('-').to_string() }
}

/// `yyyy-mm-dd-hhmmss-<game-slug>` in UTC.
pub fn session_id(started_unix: i64, game: &str) -> String {
    let days = started_unix.div_euclid(86_400);
    let secs = started_unix.rem_euclid(86_400);
    // civil_from_days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}-{:02}{:02}{:02}-{}", secs / 3600, secs % 3600 / 60, secs % 60, slug(game))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Saves the record and its summary, filling in `meta.id`. Returns the summary.
pub fn save(dir: &Path, mut r: SessionRecord) -> io::Result<SessionSummary> {
    let mut id = session_id(r.meta.started_unix, &r.meta.game);
    let mut n = 2;
    while dir.join(format!("{id}.json")).exists() {
        id = format!("{}-{n}", session_id(r.meta.started_unix, &r.meta.game));
        n += 1;
    }
    r.meta.id = id.clone();
    let summary = SessionSummary {
        id: id.clone(),
        game: r.meta.game.clone(),
        started_unix: r.meta.started_unix,
        duration_s: r.meta.duration_s,
        avg_fps: r.analysis.summary.avg_fps,
        low1_fps: r.analysis.summary.low1_fps,
        spikes: r.analysis.spikes.len(),
        pcie: r.meta.pcie.clone(),
    };
    let bytes = serde_json::to_vec(&r).map_err(io::Error::other)?;
    crate::store::write_atomic(&dir.join(format!("{id}.json")), &bytes)?;
    save_json(&dir.join(format!("{id}.summary.json")), &summary)?;
    Ok(summary)
}

/// Every readable session summary, newest first.
pub fn list(dir: &Path) -> Vec<SessionSummary> {
    let mut out: Vec<SessionSummary> = fs::read_dir(dir)
        .map(|it| {
            it.flatten()
                .map(|e| e.path())
                .filter(|p| p.to_string_lossy().ends_with(".summary.json"))
                .filter_map(|p| fs::read(p).ok())
                .filter_map(|b| serde_json::from_slice(&b).ok())
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.started_unix.cmp(&a.started_unix).then_with(|| b.id.cmp(&a.id)));
    out
}

pub fn load(dir: &Path, id: &str) -> io::Result<SessionRecord> {
    if !valid_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid session id"));
    }
    let bytes = fs::read(dir.join(format!("{id}.json")))?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

/// Runs the current analysis again on a saved recording (for recordings made by an older
/// version). Stored frames become the game's rendered frames; the game is the sampled process
/// with the recording's exe name.
pub fn reanalyze(mut r: SessionRecord) -> SessionRecord {
    r.analysis = analyze(&r.frames, &r.samples, game_pid(&r));
    r.frames = rendered_frames(&r.frames).0;
    r.meta.duration_s = r.analysis.summary.duration_s;
    r
}

/// The game's process id: the recorded one, or for older recordings the busiest sampled
/// process with the game's exe name.
pub fn game_pid(r: &SessionRecord) -> u32 {
    if r.meta.pid != 0 {
        return r.meta.pid;
    }
    let exe_name = crate::path::file_name(&r.meta.exe).map(|f| f.to_lowercase()).unwrap_or_default();
    r.samples
        .iter()
        .flat_map(|s| s.procs.iter())
        .filter(|p| p.name.to_lowercase() == exe_name || exe_name.is_empty())
        .max_by(|a, b| a.cpu_pct.total_cmp(&b.cpu_pct))
        .map(|p| p.pid)
        .unwrap_or(0)
}

/// Deletes all but the `keep` newest sessions, and any session file without a summary.
pub fn prune(dir: &Path, keep: usize) {
    let kept: Vec<String> = list(dir).into_iter().take(keep).map(|s| s.id).collect();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_suffix(".summary.json").or_else(|| name.strip_suffix(".json")) else { continue };
        if valid_id(id) && !kept.iter().any(|k| k == id) {
            let _ = fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{Analysis, Frame, Summary};
    use std::path::PathBuf;

    fn record(started_unix: i64, game: &str) -> SessionRecord {
        SessionRecord {
            meta: SessionMeta {
                id: String::new(),
                game: game.into(),
                exe: PathBuf::from(r"C:\Games\x.exe"),
                started_unix,
                duration_s: 30.0,
                game_luid: Some(7),
                pid: 0,
                pcie: vec![],
                elevated: true,
            },
            frames: vec![Frame { t_ms: 0.0, frame_ms: 16.7 }, Frame { t_ms: 16.7, frame_ms: 16.7 }],
            samples: vec![],
            analysis: Analysis {
                summary: Summary { frames: 2, duration_s: 0.03, avg_fps: 60.0, low1_fps: 59.0, low01_fps: 59.0, p99_ms: 16.7, frame_generation: false, presented_fps: 60.0 },
                spikes: vec![],
                offenders: vec![],
            },
        }
    }

    #[test]
    fn ids_are_dated_slugs() {
        assert_eq!(session_id(1_795_795_140, "Ghost Recon® Wildlands!"), "2026-11-27-155900-ghost-recon-wildlands");
        assert_eq!(session_id(0, "   "), "1970-01-01-000000-game");
    }

    #[test]
    fn save_list_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let saved = save(dir.path(), record(1_795_795_140, "Wildlands")).unwrap();
        assert!(dir.path().join(format!("{}.json", saved.id)).exists());
        let list = list(dir.path());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].game, "Wildlands");
        assert_eq!(list[0].avg_fps, 60.0);
        let loaded = load(dir.path(), &list[0].id).unwrap();
        assert_eq!(loaded.meta.id, list[0].id);
        assert_eq!(loaded.frames.len(), 2);
        assert!(load(dir.path(), "../../etc/passwd").is_err(), "ids can't escape the folder");
    }

    #[test]
    fn prune_keeps_20_newest() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..23 {
            save(dir.path(), record(1_795_000_000 + i * 60, "g")).unwrap();
        }
        prune(dir.path(), 20);
        let list = list(dir.path());
        assert_eq!(list.len(), 20);
        assert_eq!(list[0].started_unix, 1_795_000_000 + 22 * 60, "newest first");
        assert!(list.iter().all(|s| s.started_unix >= 1_795_000_000 + 3 * 60));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 40, "full + summary files");
    }

    #[test]
    fn prune_removes_orphan_full_files() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), record(1_795_000_000, "g")).unwrap();
        std::fs::write(dir.path().join("2020-01-01-000000-orphan.json"), b"{}").unwrap();
        prune(dir.path(), 20);
        assert!(!dir.path().join("2020-01-01-000000-orphan.json").exists());
        assert_eq!(list(dir.path()).len(), 1);
    }

    #[test]
    fn reanalyze_folds_generated_frames_and_finds_the_game() {
        use crate::analysis::{ProcSample, Sample};
        let mut r = record(1_795_795_140, "g");
        r.frames = (0..2000)
            .map(|i| Frame { t_ms: f64::from(i) * 8.5, frame_ms: if i % 2 == 0 { 0.5 } else { 16.5 } })
            .collect();
        r.samples = vec![Sample {
            t_ms: 0.0,
            procs: vec![ProcSample { pid: 77, name: "x.exe".into(), cpu_pct: 300.0, io_bps: 0.0, gpu_pct: 98.0 }],
            hard_faults_ps: 0.0,
            avail_mb: 16_000.0,
        }];
        let again = reanalyze(r);
        assert!(again.analysis.summary.frame_generation);
        assert!(again.frames.len() <= 1001);
        assert!(again.frames.iter().all(|f| f.frame_ms > 10.0));
        assert!((again.meta.duration_s - again.analysis.summary.duration_s).abs() < 0.01);
    }

    #[test]
    fn reanalyze_prefers_the_recorded_game_pid() {
        use crate::analysis::{ProcSample, Sample};
        let mut r = record(1, "g");
        r.meta.pid = 77;
        let p = |pid, name: &str, cpu| ProcSample { pid, name: name.into(), cpu_pct: cpu, io_bps: 0.0, gpu_pct: 0.0 };
        r.samples = vec![Sample { t_ms: 0.0, procs: vec![p(77, "launcher.exe", 5.0), p(9, "x.exe", 90.0)], hard_faults_ps: 0.0, avail_mb: 8000.0 }];
        assert_eq!(game_pid(&r), 77);
        r.meta.pid = 0;
        assert_eq!(game_pid(&r), 9, "old recordings fall back to the exe name");
    }

    #[test]
    fn list_skips_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), record(1_795_795_140, "ok")).unwrap();
        std::fs::write(dir.path().join("2026-01-01-000000-bad.summary.json"), b"{nope").unwrap();
        assert_eq!(list(dir.path()).len(), 1);
    }
}
