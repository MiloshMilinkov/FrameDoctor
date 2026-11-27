//! Process queries through documented Win32 APIs. Limited-information handles only,
//! so nothing here can touch another process's memory.

use std::mem::size_of;

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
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

fn filetime_u64(ft: FILETIME) -> u64 {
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

#[cfg(test)]
mod tests {
    use super::*;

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
