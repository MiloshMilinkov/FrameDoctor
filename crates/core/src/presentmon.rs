//! PresentMon command line and CSV contract (PresentMon 2.6.0 console app).

use std::path::Path;

use crate::analysis::Frame;

/// Arguments to record one process into a CSV, stopping when it exits.
pub fn args(pid: u32, out: &Path) -> Vec<String> {
    vec![
        "--process_id".into(),
        pid.to_string(),
        "--output_file".into(),
        out.to_string_lossy().to_string(),
        "--terminate_on_proc_exit".into(),
        "--session_name".into(),
        "FrameDoctor".into(),
        "--stop_existing_session".into(),
        "--no_console_stats".into(),
        "--qpc_time".into(),
    ]
}

/// Arguments that end FrameDoctor's trace session.
pub fn stop_args() -> Vec<String> {
    vec!["--terminate_existing_session".into(), "--session_name".into(), "FrameDoctor".into()]
}

/// Frames from a PresentMon CSV. Columns are found by name (`CPUStartQPC`, `MsBetweenPresents`);
/// `NA` and truncated rows are skipped; frames that started before `start_qpc` are dropped.
/// `t_ms` is measured from `start_qpc` using the QPC frequency `qpc_freq`.
pub fn parse_csv(text: &str, qpc_freq: u64, start_qpc: u64) -> Result<Vec<Frame>, String> {
    let mut lines = text.lines();
    let header = lines.next().ok_or("PresentMon wrote an empty file")?;
    let header = header.trim_start_matches('\u{feff}');
    let cols: Vec<&str> = header.split(',').map(str::trim).collect();
    let find = |name: &str| cols.iter().position(|c| *c == name).ok_or(format!("PresentMon CSV has no {name} column"));
    let (qpc_col, ms_col) = (find("CPUStartQPC")?, find("MsBetweenPresents")?);
    if qpc_freq == 0 {
        return Err("QPC frequency is zero".into());
    }
    let freq = qpc_freq as f64;
    let mut out = Vec::new();
    for line in lines {
        let fields: Vec<&str> = line.split(',').collect();
        let (Some(qpc), Some(ms)) = (fields.get(qpc_col), fields.get(ms_col)) else { continue };
        let (Ok(qpc), Ok(ms)) = (qpc.trim().parse::<u64>(), ms.trim().parse::<f32>()) else { continue };
        if qpc < start_qpc || !ms.is_finite() || ms <= 0.0 {
            continue;
        }
        out.push(Frame { t_ms: (qpc - start_qpc) as f64 * 1000.0 / freq, frame_ms: ms });
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PmFailure {
    /// Needs admin or Performance Log Users membership.
    AccessDenied,
    Other(String),
}

/// Why PresentMon exited without recording.
pub fn classify_failure(exit_code: i32, output: &str) -> PmFailure {
    let lower = output.to_lowercase();
    if exit_code == 6 || lower.contains("access denied") || lower.contains("performance log users") {
        return PmFailure::AccessDenied;
    }
    let first_error = output.lines().find(|l| l.contains("error")).unwrap_or(output).trim().to_string();
    PmFailure::Other(if first_error.is_empty() { format!("PresentMon exited with code {exit_code}") } else { first_error })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/presentmon_fake_game.csv");
    const FREQ: u64 = 10_000_000;
    const FIRST_QPC: u64 = 304_092_424_268;

    #[test]
    fn parse_fixture() {
        let frames = parse_csv(FIXTURE, FREQ, FIRST_QPC).unwrap();
        assert_eq!(frames.len(), 999);
        assert!(frames.iter().all(|f| f.frame_ms > 0.0));
        assert!(frames.windows(2).all(|w| w[1].t_ms >= w[0].t_ms));
        assert_eq!(frames[0].t_ms, 0.0);
        assert!((17_000.0..17_300.0).contains(&frames.last().unwrap().t_ms), "{}", frames.last().unwrap().t_ms);
        let mut ms: Vec<f32> = frames.iter().map(|f| f.frame_ms).collect();
        ms.sort_by(f32::total_cmp);
        assert!((15.0..19.0).contains(&ms[ms.len() / 2]));
        assert!(frames.iter().filter(|f| f.frame_ms >= 80.0).count() >= 3);
    }

    #[test]
    fn parse_skips_truncated_and_na_rows() {
        let header = FIXTURE.lines().next().unwrap();
        let good = FIXTURE.lines().nth(1).unwrap();
        let na = good.replacen("17.00830000000000", "NA", 1);
        let text = format!("{header}\n{good}\n{na}\nfake_game.exe,1515\n");
        assert_eq!(parse_csv(&text, FREQ, FIRST_QPC).unwrap().len(), 1);
    }

    #[test]
    fn frames_before_start_dropped() {
        let all = parse_csv(FIXTURE, FREQ, FIRST_QPC).unwrap();
        let later = parse_csv(FIXTURE, FREQ, FIRST_QPC + FREQ).unwrap(); // start 1 s later
        assert!(later.len() < all.len());
        assert!(later[0].t_ms >= 0.0);
    }

    #[test]
    fn parse_missing_column_errors() {
        assert!(parse_csv("Application,ProcessID,CPUStartQPC\nx,1,2\n", FREQ, 0).is_err());
        assert!(parse_csv("", FREQ, 0).is_err());
    }

    #[test]
    fn parse_empty_is_empty_vec() {
        let header = FIXTURE.lines().next().unwrap();
        assert_eq!(parse_csv(header, FREQ, 0).unwrap(), vec![]);
    }

    #[test]
    fn classify_access_denied() {
        let out = "error: failed to start trace session: access denied.\n       PresentMon requires either administrative privileges or to be run by a user in the\n       \"Performance Log Users\" user group.";
        assert_eq!(classify_failure(6, out), PmFailure::AccessDenied);
        assert_eq!(classify_failure(6, ""), PmFailure::AccessDenied);
        assert!(matches!(classify_failure(1, "error: something else"), PmFailure::Other(s) if s.contains("something else")));
    }

    #[test]
    fn args_exact() {
        assert_eq!(
            args(42, Path::new(r"C:\x\out.csv")),
            vec![
                "--process_id", "42", "--output_file", r"C:\x\out.csv", "--terminate_on_proc_exit", "--session_name", "FrameDoctor",
                "--stop_existing_session", "--no_console_stats", "--qpc_time",
            ]
        );
        assert_eq!(stop_args(), vec!["--terminate_existing_session", "--session_name", "FrameDoctor"]);
    }
}
