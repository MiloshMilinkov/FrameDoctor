//! Elevation, only for single operations. FrameDoctor itself never runs elevated: it starts a
//! copy of itself with `--elevated <op> <arg>` through the UAC prompt, which does that one
//! thing and exits. Performance Log Users membership is the only such operation today.

use std::path::Path;

use framedoctor_core::traits::ActionError;
use windows::Win32::Foundation::{ERROR_CANCELLED, HLOCAL, LocalFree};
use windows::Win32::NetworkManagement::NetManagement::{
    LG_INCLUDE_INDIRECT, LOCALGROUP_MEMBERS_INFO_0, LOCALGROUP_USERS_INFO_0, MAX_PREFERRED_LENGTH, NetApiBufferFree,
    NetLocalGroupAddMembers, NetLocalGroupDelMembers, NetUserGetLocalGroups,
};
use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameSamCompatible};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW};
use windows::Win32::Security::{
    CheckTokenMembership, CreateWellKnownSid, GetTokenInformation, LookupAccountSidW, PSID, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER, TokenUser,
    WinBuiltinPerfLoggingUsersSid,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcessToken, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{PCWSTR, PWSTR};

use crate::process::OwnedHandle;
use crate::wide::{from_wide, to_wide};

const ERROR_MEMBER_NOT_IN_ALIAS: u32 = 1377;
const ERROR_MEMBER_IN_ALIAS: u32 = 1378;

/// Starts `exe params` elevated (UAC prompt) and returns its process handle.
/// A declined prompt gives `NeedsElevation`.
pub fn shell_execute_runas(exe: &Path, params: &str, show: bool) -> Result<OwnedHandle, ActionError> {
    let file = to_wide(&exe.to_string_lossy());
    let params = to_wide(params);
    let verb = to_wide("runas");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: if show { 1 } else { SW_HIDE.0 },
        ..Default::default()
    };
    // SAFETY: info points at NUL-terminated strings that outlive the call.
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        if e.code() == ERROR_CANCELLED.to_hresult() {
            return Err(ActionError::NeedsElevation);
        }
        return Err(ActionError::Failed(format!("couldn't start an elevated helper: {e}")));
    }
    if info.hProcess.is_invalid() {
        return Err(ActionError::Failed("the elevated helper didn't start".into()));
    }
    Ok(OwnedHandle(info.hProcess))
}

/// Waits for a process handle and returns its exit code.
pub fn wait_code(h: &OwnedHandle) -> u32 {
    let mut code = 0u32;
    // SAFETY: valid handle and out-pointer.
    unsafe {
        WaitForSingleObject(h.0, INFINITE);
        let _ = GetExitCodeProcess(h.0, &mut code);
    }
    code
}

/// Runs this exe elevated with `--elevated <op> <arg>` and returns the exit code.
pub fn run_self_elevated(op: &str, arg: &str) -> Result<u32, ActionError> {
    let exe = std::env::current_exe().map_err(|e| ActionError::Failed(e.to_string()))?;
    let h = shell_execute_runas(&exe, &format!("--elevated {op} {arg}"), false)?;
    Ok(wait_code(&h))
}

/// The current user's SID as a string (`S-1-5-21-...`).
pub fn current_user_sid() -> Option<String> {
    // SAFETY: token opened for query and read into a sized buffer; strings freed with LocalFree.
    unsafe {
        let mut token = windows::Win32::Foundation::HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let token = OwnedHandle(token);
        let mut size = 0u32;
        let _ = GetTokenInformation(token.0, TokenUser, None, 0, &mut size);
        let mut buf = vec![0u8; size as usize];
        GetTokenInformation(token.0, TokenUser, Some(buf.as_mut_ptr() as *mut _), size, &mut size).ok()?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut s).ok()?;
        let out = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0 as *mut _)));
        out
    }
}

/// Localised name of the built-in Performance Log Users group (S-1-5-32-559).
pub fn perflog_group_name() -> Option<String> {
    // SAFETY: SID buffer sized by the API; names read into sized buffers.
    unsafe {
        let mut size = 0u32;
        let _ = CreateWellKnownSid(WinBuiltinPerfLoggingUsersSid, None, None, &mut size);
        let mut sid = vec![0u8; size as usize];
        CreateWellKnownSid(WinBuiltinPerfLoggingUsersSid, None, Some(PSID(sid.as_mut_ptr() as *mut _)), &mut size).ok()?;
        let mut name = vec![0u16; 256];
        let mut domain = vec![0u16; 256];
        let (mut nl, mut dl) = (name.len() as u32, domain.len() as u32);
        let mut kind = SID_NAME_USE::default();
        LookupAccountSidW(PCWSTR::null(), PSID(sid.as_mut_ptr() as *mut _), Some(PWSTR(name.as_mut_ptr())), &mut nl, Some(PWSTR(domain.as_mut_ptr())), &mut dl, &mut kind).ok()?;
        Some(from_wide(&name))
    }
}

/// Whether Performance Log Users membership is active in this sign-in (so PresentMon can
/// record without an admin prompt). False until the user signs out after being added.
pub fn perflog_active() -> bool {
    // SAFETY: SID buffer sized by the API; CheckTokenMembership on the current thread's token.
    unsafe {
        let mut size = 0u32;
        let _ = CreateWellKnownSid(WinBuiltinPerfLoggingUsersSid, None, None, &mut size);
        let mut sid = vec![0u8; size as usize];
        if CreateWellKnownSid(WinBuiltinPerfLoggingUsersSid, None, Some(PSID(sid.as_mut_ptr() as *mut _)), &mut size).is_err() {
            return false;
        }
        let mut member = windows::core::BOOL(0);
        CheckTokenMembership(None, PSID(sid.as_mut_ptr() as *mut _), &mut member).is_ok() && member.as_bool()
    }
}

/// Whether the current user is in Performance Log Users (the account setting, which
/// takes effect at the next sign-in).
pub fn is_perflog_member() -> bool {
    let Some(group) = perflog_group_name() else { return false };
    // SAFETY: name buffer sized; NetApi buffer freed with NetApiBufferFree.
    unsafe {
        let mut name = vec![0u16; 512];
        let mut len = name.len() as u32;
        if !GetUserNameExW(NameSamCompatible, Some(PWSTR(name.as_mut_ptr())), &mut len) {
            return false;
        }
        let user = to_wide(&from_wide(&name));
        let mut buf: *mut u8 = std::ptr::null_mut();
        let (mut read, mut total) = (0u32, 0u32);
        let rc = NetUserGetLocalGroups(PCWSTR::null(), PCWSTR(user.as_ptr()), 0, LG_INCLUDE_INDIRECT, &mut buf, MAX_PREFERRED_LENGTH, &mut read, &mut total);
        if rc != 0 || buf.is_null() {
            return false;
        }
        let groups = std::slice::from_raw_parts(buf as *const LOCALGROUP_USERS_INFO_0, read as usize);
        let found = groups.iter().any(|g| g.lgrui0_name.to_string().is_ok_and(|n| n.eq_ignore_ascii_case(&group)));
        NetApiBufferFree(Some(buf as *const _));
        found
    }
}

/// Adds (or removes) a user SID to Performance Log Users. Runs in the elevated helper.
fn set_perflog_member(sid: &str, member: bool) -> u32 {
    let Some(group) = perflog_group_name() else { return 2 };
    let group = to_wide(&group);
    let sid_w = to_wide(sid);
    // SAFETY: SID converted by the API and freed with LocalFree.
    unsafe {
        let mut psid = PSID::default();
        if ConvertStringSidToSidW(PCWSTR(sid_w.as_ptr()), &mut psid).is_err() {
            return 3;
        }
        let info = LOCALGROUP_MEMBERS_INFO_0 { lgrmi0_sid: psid };
        let rc = if member {
            NetLocalGroupAddMembers(PCWSTR::null(), PCWSTR(group.as_ptr()), 0, &info as *const _ as *const u8, 1)
        } else {
            NetLocalGroupDelMembers(PCWSTR::null(), PCWSTR(group.as_ptr()), 0, &info as *const _ as *const u8, 1)
        };
        let _ = LocalFree(Some(HLOCAL(psid.0)));
        match rc {
            0 | ERROR_MEMBER_IN_ALIAS | ERROR_MEMBER_NOT_IN_ALIAS => 0,
            other => other,
        }
    }
}

/// Handles `--elevated <op> <arg>` before anything else starts. Returns the exit code when
/// the arguments were an elevated operation, `None` otherwise.
pub fn handle_elevated_args(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some("--elevated") {
        return None;
    }
    if args.get(2).map(String::as_str) == Some("presentmon") {
        let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
        return Some(crate::presentmon::elevated_helper(arg(3), arg(4), arg(5)) as i32);
    }
    let sid = args.get(3).map(String::as_str).unwrap_or("");
    let valid_sid = sid.starts_with("S-1-") && sid.chars().all(|c| c.is_ascii_digit() || c == '-' || c == 'S');
    let code = match (args.get(2).map(String::as_str), valid_sid) {
        (Some("add-perflog-user"), true) => set_perflog_member(sid, true),
        (Some("remove-perflog-user"), true) => set_perflog_member(sid, false),
        _ => 64,
    };
    Some(code as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_and_user_lookup() {
        assert!(perflog_group_name().is_some_and(|n| !n.is_empty()));
        assert!(current_user_sid().is_some_and(|s| s.starts_with("S-1-5-")));
        let _ = is_perflog_member();
        let _ = perflog_active();
    }

    #[test]
    fn elevated_args_are_validated() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(handle_elevated_args(&a(&["fd.exe"])), None);
        assert_eq!(handle_elevated_args(&a(&["fd.exe", "--tray"])), None);
        assert_eq!(handle_elevated_args(&a(&["fd.exe", "--elevated", "rm-rf", "S-1-5-21-1"])), Some(64));
        assert_eq!(handle_elevated_args(&a(&["fd.exe", "--elevated", "add-perflog-user", "x; calc"])), Some(64));
    }
}
