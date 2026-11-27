//! Process queries through documented Win32 APIs. Limited-information handles only,
//! so nothing here can touch another process's memory.

use std::io;
use std::mem::size_of;
use std::path::{Path, PathBuf};

use framedoctor_core::path::norm;
use framedoctor_core::session::RunningApp;
use windows::Win32::Foundation::{
    CloseHandle, FILETIME, HANDLE, HWND, LPARAM, STILL_ACTIVE, TRUE, WPARAM,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, INFINITE, PROCESS_NAME_WIN32, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
    WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};
use windows::core::{BOOL, PWSTR};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_VM_READ,
};

/// One row of a Toolhelp32 process snapshot.
#[derive(Debug, Clone)]
pub struct ProcEntry {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
}

/// Owned process handle, closed on drop.
pub struct OwnedHandle(pub HANDLE);

// SAFETY: kernel object handles are process-wide and usable from any thread.
unsafe impl Send for OwnedHandle {}
// SAFETY: as above; the handle is only read.
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenProcess/CreateToolhelp32Snapshot and is closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<OwnedHandle> {
    // SAFETY: plain FFI call; failure returns Err and no handle.
    unsafe { OpenProcess(access, false, pid).ok().map(OwnedHandle) }
}

/// All running processes.
pub fn snapshot() -> Vec<ProcEntry> {
    let mut out = Vec::new();
    // SAFETY: the snapshot handle is closed by OwnedHandle; the entry struct carries its size.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let snap = OwnedHandle(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap.0, &mut entry).is_ok();
        while ok {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            out.push(ProcEntry {
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                name: String::from_utf16_lossy(&entry.szExeFile[..len]),
            });
            ok = Process32NextW(snap.0, &mut entry).is_ok();
        }
    }
    out
}

/// Every descendant of `pid` (children, grandchildren, ...), not including `pid`.
pub fn children_of(pid: u32) -> Vec<u32> {
    descendants(&snapshot(), pid)
}

/// Descendants of `root` within an existing snapshot.
pub fn descendants(procs: &[ProcEntry], root: u32) -> Vec<u32> {
    let mut found = Vec::new();
    let mut frontier = vec![root];
    while let Some(parent) = frontier.pop() {
        for p in procs.iter().filter(|p| p.parent == parent && p.pid != root && p.pid != 0) {
            if !found.contains(&p.pid) {
                found.push(p.pid);
                frontier.push(p.pid);
            }
        }
    }
    found
}

/// Process ids whose exe file name equals `name` (case-insensitive).
pub fn find_by_name(name: &str) -> Vec<u32> {
    snapshot()
        .into_iter()
        .filter(|p| p.name.eq_ignore_ascii_case(name))
        .map(|p| p.pid)
        .collect()
}

pub(crate) fn filetime_u64(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

/// (creation time, kernel + user CPU time), both in 100 ns units.
pub fn times(pid: u32) -> Option<(u64, u64)> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let (mut created, mut exited, mut kernel, mut user) = Default::default();
    // SAFETY: valid handle and out-pointers.
    unsafe { GetProcessTimes(h.0, &mut created, &mut exited, &mut kernel, &mut user).ok()? };
    Some((filetime_u64(created), filetime_u64(kernel) + filetime_u64(user)))
}

/// Total kernel + user CPU time of the process, in 100 ns units.
pub fn cpu_time_100ns(pid: u32) -> Option<u64> {
    times(pid).map(|(_, cpu)| cpu)
}

/// Private bytes (commit charge) of the process.
pub fn private_bytes(pid: u32) -> Option<u64> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ)?;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: the EX struct starts with PROCESS_MEMORY_COUNTERS and cb carries its real size.
    unsafe {
        GetProcessMemoryInfo(
            h.0,
            &mut counters as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        )
        .ok()?;
    }
    Some(counters.PrivateUsage as u64)
}

/// Full exe path of a process (works for most processes with a limited handle).
pub fn exe_path(pid: u32) -> Option<PathBuf> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let query = |buf: &mut [u16]| {
        let mut len = buf.len() as u32;
        // SAFETY: buffer and length match.
        unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }
            .ok()
            .map(|_| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    };
    // Almost every path fits on the stack; only very long paths need the 32K-character buffer.
    query(&mut [0u16; 520]).or_else(|| query(&mut vec![0u16; 32_768]))
}

/// Creation time (100 ns units) — together with the pid it identifies one process.
pub fn start_time(pid: u32) -> Option<u64> {
    times(pid).map(|(created, _)| created)
}

/// True when the process `pid` exists, has not exited, and started at `start_time`.
pub fn is_running(pid: u32, start_time: u64) -> bool {
    let Some(h) = open(pid, PROCESS_QUERY_LIMITED_INFORMATION) else { return false };
    let mut code = 0u32;
    // SAFETY: valid handle and out-pointer.
    let alive = unsafe { GetExitCodeProcess(h.0, &mut code) }.is_ok() && code == STILL_ACTIVE.0 as u32;
    alive && self::start_time(pid) == Some(start_time)
}

/// Pids of every process whose exe path equals `exe` (normalised).
pub fn pids_for_exe(exe: &Path) -> Vec<u32> {
    let want = norm(exe);
    let name = exe.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    snapshot()
        .into_iter()
        .filter(|p| p.name.eq_ignore_ascii_case(&name))
        .filter(|p| exe_path(p.pid).is_some_and(|e| norm(&e) == want))
        .map(|p| p.pid)
        .collect()
}

unsafe extern "system" fn collect_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the &mut Vec passed by top_level_windows for the duration of EnumWindows.
    let out = unsafe { &mut *(lparam.0 as *mut Vec<(HWND, u32)>) };
    // SAFETY: plain window queries on a handle Windows gave us.
    unsafe {
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        if IsWindowVisible(hwnd).as_bool() && owner.is_invalid() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            out.push((hwnd, pid));
        }
    }
    TRUE
}

/// Visible, unowned top-level windows with their process ids.
pub fn top_level_windows() -> Vec<(HWND, u32)> {
    let mut out: Vec<(HWND, u32)> = Vec::new();
    // SAFETY: the callback only runs during this call and writes into `out`.
    unsafe {
        let _ = EnumWindows(Some(collect_window), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

/// Running processes with an exe path, marking those that own a visible window.
pub fn running_apps() -> Vec<RunningApp> {
    let windows: std::collections::HashSet<u32> = top_level_windows().into_iter().map(|(_, pid)| pid).collect();
    snapshot()
        .into_iter()
        .filter(|p| p.pid > 4)
        .filter_map(|p| {
            let exe = exe_path(p.pid)?;
            Some(RunningApp { pid: p.pid, exe, exe_name: p.name, has_windows: windows.contains(&p.pid) })
        })
        .collect()
}

/// Posts WM_CLOSE to every visible top-level window of `pid`. Returns how many were asked.
pub fn close_windows(pid: u32) -> usize {
    let mut n = 0;
    for (hwnd, owner) in top_level_windows() {
        if owner == pid {
            // SAFETY: posting a message to a window handle; failure is harmless.
            if unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok() {
                n += 1;
            }
        }
    }
    n
}

/// Blocks until the process exits (zero CPU while waiting). Errors if it can't be opened.
pub fn wait_exit(pid: u32) -> io::Result<()> {
    let h = open(pid, PROCESS_SYNCHRONIZE).ok_or_else(|| io::Error::other(format!("can't wait on process {pid}")))?;
    // SAFETY: valid handle.
    unsafe { WaitForSingleObject(h.0, INFINITE) };
    Ok(())
}

/// Starts `exe` as the current user, without waiting for it.
pub fn launch(exe: &Path, args: &[String]) -> io::Result<()> {
    std::process::Command::new(exe).args(args).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_identity() {
        let me = std::process::id();
        let exe = exe_path(me).unwrap();
        assert!(exe.is_absolute());
        let started = start_time(me).unwrap();
        assert!(is_running(me, started));
        assert!(!is_running(me, started + 1));
        assert!(pids_for_exe(&exe).contains(&me));
    }

    #[test]
    fn descendants_walks_the_tree() {
        let p = |pid, parent| ProcEntry { pid, parent, name: String::new() };
        let procs = vec![p(10, 1), p(11, 10), p(12, 11), p(13, 99), p(14, 10)];
        let mut d = descendants(&procs, 10);
        d.sort();
        assert_eq!(d, vec![11, 12, 14]);
    }

    #[test]
    fn current_process_has_cpu_and_memory() {
        let me = std::process::id();
        assert!(cpu_time_100ns(me).is_some());
        assert!(private_bytes(me).unwrap() > 0);
    }
}
