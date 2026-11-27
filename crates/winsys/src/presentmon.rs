//! Runs the PresentMon sidecar (ETW only: nothing is loaded into the game) while recording.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use framedoctor_core::presentmon::{args, stop_args};
use framedoctor_core::traits::ActionError;

use crate::elevate::{shell_execute_runas, wait_code};
use crate::process::OwnedHandle;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq)]
pub struct RunnerExit {
    pub code: i32,
    /// stdout + stderr (empty for elevated runs, whose output can't be captured).
    pub output: String,
}

enum Inner {
    Child(Child),
    Elevated(OwnedHandle),
}

pub struct Runner {
    exe: PathBuf,
    elevated: bool,
    inner: Inner,
}

fn quote(a: &str) -> String {
    if a.contains(' ') || a.is_empty() { format!("\"{a}\"") } else { a.to_string() }
}

fn start_process(exe: &Path, argv: &[String], elevated: bool) -> Result<Inner, ActionError> {
    if elevated {
        let params = argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ");
        return shell_execute_runas(exe, &params, false).map(Inner::Elevated);
    }
    use std::os::windows::process::CommandExt;
    Command::new(exe)
        .args(argv)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(Inner::Child)
        .map_err(|e| ActionError::Failed(format!("couldn't start PresentMon: {e}")))
}

impl Runner {
    /// Starts recording `pid` into `out` (CSV). PresentMon stops on its own when the game exits.
    pub fn start(exe: &Path, pid: u32, out: &Path, elevated: bool) -> Result<Runner, ActionError> {
        let inner = start_process(exe, &args(pid, out), elevated)?;
        Ok(Runner { exe: exe.to_path_buf(), elevated, inner })
    }

    /// Asks PresentMon to end its trace session (elevated recordings need a second UAC prompt).
    pub fn stop(&mut self) -> Result<(), ActionError> {
        match start_process(&self.exe, &stop_args(), self.elevated)? {
            Inner::Child(mut c) => {
                let _ = c.wait();
            }
            Inner::Elevated(h) => {
                let _ = wait_code(&h);
            }
        }
        Ok(())
    }

    /// Waits for PresentMon to exit.
    pub fn wait(self) -> io::Result<RunnerExit> {
        match self.inner {
            Inner::Child(c) => {
                let out = c.wait_with_output()?;
                let mut text = String::from_utf8_lossy(&out.stdout).to_string();
                text.push_str(&String::from_utf8_lossy(&out.stderr));
                Ok(RunnerExit { code: out.status.code().unwrap_or(-1), output: text })
            }
            Inner::Elevated(h) => Ok(RunnerExit { code: wait_code(&h) as i32, output: String::new() }),
        }
    }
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
