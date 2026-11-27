//! Runs the PresentMon sidecar (ETW only: nothing is loaded into the game) while recording.
//!
//! PresentMon's own `--terminate_on_proc_exit` proved unreliable, so FrameDoctor always ends the
//! trace itself: when the game exits or a stop is requested, it waits briefly for PresentMon to
//! finish, then ends the session with `--terminate_existing_session`, and kills PresentMon as a
//! last resort. Elevated recordings run that supervision inside a short-lived elevated copy of
//! FrameDoctor (`--elevated presentmon ...`), signalled through a named event, so stopping never
//! needs a second UAC prompt and no elevated PresentMon is left behind.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use framedoctor_core::presentmon::{args, stop_args};
use framedoctor_core::traits::ActionError;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, OpenEventW, PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
    WaitForMultipleObjects, WaitForSingleObject,
};

use crate::elevate::{shell_execute_runas, wait_code};
use crate::process::{OwnedHandle, open};
use crate::wide::to_wide;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FINISH_WAIT: Duration = Duration::from_secs(3);
const TERMINATE_WAIT: Duration = Duration::from_secs(5);
/// Exit code the elevated helper uses when its arguments are rejected.
pub const BAD_ARGS: u32 = 64;

#[derive(Debug, Clone, PartialEq)]
pub struct RunnerExit {
    pub code: i32,
    /// PresentMon's console output (from its log file).
    pub output: String,
}

fn quote(a: &str) -> String {
    if a.contains(' ') || a.is_empty() { format!("\"{a}\"") } else { a.to_string() }
}

fn spawn(exe: &Path, argv: &[String], log: Option<&Path>) -> io::Result<Child> {
    use std::os::windows::process::CommandExt;
    let out = |l: Option<&Path>| -> Stdio {
        l.and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok()).map(Stdio::from).unwrap_or_else(Stdio::null)
    };
    Command::new(exe).args(argv).creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stdout(out(log)).stderr(out(log)).spawn()
}

fn wait_child(child: &mut Child, limit: Duration) -> Option<i32> {
    let deadline = Instant::now() + limit;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status.code().unwrap_or(-1));
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Ends PresentMon cleanly: give it a moment to finish, then end its trace session, then kill it.
fn finish(child: &mut Child, exe: &Path) -> i32 {
    if let Some(code) = wait_child(child, FINISH_WAIT) {
        return code;
    }
    if let Ok(mut stopper) = spawn(exe, &stop_args(), None)
        && wait_child(&mut stopper, TERMINATE_WAIT).is_none()
    {
        let _ = stopper.kill();
    }
    if let Some(code) = wait_child(child, TERMINATE_WAIT) {
        return code;
    }
    let _ = child.kill();
    child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1)
}

enum Inner {
    /// PresentMon is our child (no elevation needed: Performance Log Users member).
    Child(Child),
    /// An elevated FrameDoctor helper supervises PresentMon; `stop` signals it.
    Helper { process: OwnedHandle, stop: OwnedHandle },
}

pub struct Runner {
    exe: PathBuf,
    log: PathBuf,
    inner: Inner,
    exit: Option<i32>,
}

fn event_name(pid: u32) -> String {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("Local\\FrameDoctorRec-{pid}-{nonce}")
}

impl Runner {
    /// Starts recording `pid` into `out` (CSV); console output goes to `log`.
    /// `elevated` runs it through the elevated helper (one UAC prompt).
    pub fn start(exe: &Path, pid: u32, out: &Path, log: &Path, elevated: bool) -> Result<Runner, ActionError> {
        let _ = std::fs::remove_file(log);
        let inner = if elevated {
            let name = event_name(pid);
            let wname = to_wide(&name);
            // SAFETY: named manual-reset event, unsignalled; closed by OwnedHandle.
            let stop = unsafe { CreateEventW(None, true, false, windows::core::PCWSTR(wname.as_ptr())) }
                .map_err(|e| ActionError::Failed(format!("couldn't create the stop event: {e}")))?;
            let stop = OwnedHandle(stop);
            let me = std::env::current_exe().map_err(|e| ActionError::Failed(e.to_string()))?;
            let params = ["--elevated".to_string(), "presentmon".into(), pid.to_string(), out.to_string_lossy().to_string(), name]
                .iter()
                .map(|a| quote(a))
                .collect::<Vec<_>>()
                .join(" ");
            let process = shell_execute_runas(&me, &params, false)?;
            Inner::Helper { process, stop }
        } else {
            Inner::Child(spawn(exe, &args(pid, out), Some(log)).map_err(|e| ActionError::Failed(format!("couldn't start PresentMon: {e}")))?)
        };
        Ok(Runner { exe: exe.to_path_buf(), log: log.to_path_buf(), inner, exit: None })
    }

    /// PresentMon's console output, plus the elevated helper's notes when there are any.
    fn output(&self) -> String {
        let mut text = std::fs::read(&self.log).map(|b| decode_output(&b)).unwrap_or_default();
        if let Ok(notes) = std::fs::read_to_string(helper_log(&self.log)) {
            text.push_str(&notes);
        }
        text
    }

    /// The exit, if PresentMon (or the helper) has already stopped.
    pub fn try_exit(&mut self) -> Option<RunnerExit> {
        if self.exit.is_none() {
            self.exit = match &mut self.inner {
                Inner::Child(c) => c.try_wait().ok().flatten().map(|s| s.code().unwrap_or(-1)),
                // SAFETY: zero-timeout wait on a valid handle.
                Inner::Helper { process, .. } => (unsafe { WaitForSingleObject(process.0, 0) } == WAIT_OBJECT_0).then(|| wait_code(process) as i32),
            };
        }
        self.exit.map(|code| RunnerExit { code, output: self.output() })
    }

    /// Stops the recording and waits (bounded) for PresentMon to end.
    pub fn stop(&mut self) -> RunnerExit {
        if let Some(e) = self.try_exit() {
            return e;
        }
        let code = match &mut self.inner {
            Inner::Child(c) => finish(c, &self.exe),
            Inner::Helper { process, stop } => {
                // SAFETY: signalling our own event, then a bounded wait on the helper.
                unsafe {
                    let _ = SetEvent(stop.0);
                    let limit = (FINISH_WAIT + TERMINATE_WAIT * 3).as_millis() as u32;
                    if WaitForSingleObject(process.0, limit) == WAIT_OBJECT_0 { wait_code(process) as i32 } else { -1 }
                }
            }
        };
        self.exit = Some(code);
        RunnerExit { code, output: self.output() }
    }
}

/// PresentMon writes UTF-16LE when its output is redirected to a file (sometimes with a BOM).
/// Anything without NUL bytes is read as UTF-8.
pub fn decode_output(bytes: &[u8]) -> String {
    let utf16 = bytes.starts_with(&[0xFF, 0xFE]) || (bytes.len() >= 2 && bytes[1] == 0);
    if !utf16 {
        return String::from_utf8_lossy(bytes).to_string();
    }
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    String::from_utf16_lossy(&units).trim_start_matches('\u{feff}').to_string()
}

/// Where the elevated helper writes its own notes (UTF-8), next to PresentMon's log.
fn helper_log(log: &Path) -> PathBuf {
    log.with_extension("helper.log")
}

/// FrameDoctor's in-progress recording files (`.recording-<pid>.csv` and its logs).
pub fn is_recording_file(name: &str) -> bool {
    name.starts_with(".recording-")
}

/// The sidecar next to FrameDoctor.exe (installed), else the fetched copy in the repo (dev).
pub fn sidecar_path() -> PathBuf {
    if let Ok(me) = std::env::current_exe()
        && let Some(dir) = me.parent()
    {
        let installed = dir.join("presentmon.exe");
        if installed.exists() {
            return installed;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(r"..\..\src-tauri\binaries\presentmon-x86_64-pc-windows-msvc.exe")
}

/// The elevated helper may only write `.recording-*.csv` files in FrameDoctor's sessions folder.
pub fn allowed_csv(csv: &Path, sessions: &Path) -> bool {
    let name = csv.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    csv.parent().is_some_and(|p| framedoctor_core::path::norm(p) == framedoctor_core::path::norm(sessions))
        && is_recording_file(&name)
        && name.ends_with(".csv")
}

fn allowed_event(name: &str) -> bool {
    name.strip_prefix("Local\\FrameDoctorRec-").is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '-'))
}

/// Body of `FrameDoctor.exe --elevated presentmon <pid> <csv> <event>`: runs PresentMon as a
/// child of this elevated process until the game exits or the event is set, then ends it.
pub fn elevated_helper(pid: &str, csv: &str, event: &str) -> u32 {
    let (Ok(pid), csv) = (pid.parse::<u32>(), PathBuf::from(csv)) else { return BAD_ARGS };
    if !allowed_csv(&csv, &crate::paths::sessions_dir()) || !allowed_event(event) {
        return BAD_ARGS;
    }
    let wname = to_wide(event);
    // SAFETY: opening an existing named event for waiting.
    let Ok(stop) = (unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE | EVENT_MODIFY_STATE, false, windows::core::PCWSTR(wname.as_ptr())) }) else {
        return BAD_ARGS;
    };
    let stop = OwnedHandle(stop);
    let exe = sidecar_path();
    let log = csv.with_extension("log");
    let note = |msg: String| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(helper_log(&log)) {
            let _ = writeln!(f, "[helper] {msg}");
        }
    };
    note(format!("PresentMon {} for pid {pid} -> {}", exe.display(), csv.display()));
    let mut child = match spawn(&exe, &args(pid, &csv), Some(&log)) {
        Ok(c) => c,
        Err(e) => {
            note(format!("couldn't start PresentMon: {e}"));
            return 2;
        }
    };
    match open(pid, PROCESS_SYNCHRONIZE) {
        Some(game) => {
            let handles: [HANDLE; 2] = [game.0, stop.0];
            // SAFETY: two valid handles; returns when the game exits or the stop event is set.
            let r = unsafe { WaitForMultipleObjects(&handles, false, u32::MAX) };
            note(format!("woke up: {}", if r.0 == 0 { "game exited" } else { "stop requested" }));
        }
        None => note("game process already gone".into()),
    }
    let code = finish(&mut child, &exe);
    note(format!("PresentMon ended with code {code}; csv exists: {}", csv.exists()));
    code as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf16_presentmon_output() {
        let utf16: Vec<u8> = "error: access denied.".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(decode_output(&utf16), "error: access denied.");
        let mut with_bom = vec![0xFF, 0xFE];
        with_bom.extend(&utf16);
        assert_eq!(decode_output(&with_bom), "error: access denied.");
        assert_eq!(decode_output("Miloš: ok".as_bytes()), "Miloš: ok");
    }

    #[test]
    fn helper_only_writes_recording_csvs_in_the_sessions_folder() {
        let s = Path::new(r"C:\Users\A\AppData\Local\FrameDoctor\sessions");
        assert!(allowed_csv(Path::new(r"C:\Users\A\AppData\Local\FrameDoctor\sessions\.recording-42.csv"), s));
        assert!(!allowed_csv(Path::new(r"C:\Windows\System32\.recording-42.csv"), s));
        assert!(!allowed_csv(Path::new(r"C:\Users\A\AppData\Local\FrameDoctor\sessions\evil.dll"), s));
        assert!(!allowed_csv(Path::new(r"C:\Users\A\AppData\Local\FrameDoctor\sessions\sub\.recording-1.csv"), s));
        assert!(allowed_event(r"Local\FrameDoctorRec-42-1795795140000000000"));
        assert!(!allowed_event(r"Global\Something"));
        assert!(!allowed_event(r"Local\FrameDoctorRec-"));
    }
}
