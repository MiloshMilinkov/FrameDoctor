//! Foreground-window watcher. `SetWinEventHook` with `WINEVENT_OUTOFCONTEXT` loads nothing
//! into other processes: Windows posts each event to this thread's message queue, and the
//! thread sleeps in `GetMessageW` in between, so it costs nothing until focus changes.

use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, MSG,
    PostThreadMessageW, TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_QUIT,
};

type Callback = Box<dyn Fn(u32) + Send>;

thread_local! {
    static CALLBACK: RefCell<Option<Callback>> = const { RefCell::new(None) };
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    let mut pid = 0u32;
    // SAFETY: reading the owner of a window handle Windows gave us.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid != 0 {
        CALLBACK.with(|cb| {
            if let Some(cb) = cb.borrow().as_ref() {
                cb(pid);
            }
        });
    }
}

/// Process id of the current foreground window, if any.
pub fn foreground_pid() -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: plain window queries.
    unsafe {
        let hwnd = GetForegroundWindow();
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    (pid != 0).then_some(pid)
}

pub struct ForegroundWatcher {
    thread_id: u32,
    handle: Option<JoinHandle<()>>,
}

impl ForegroundWatcher {
    /// Starts the watcher thread. `on_change` runs on that thread with the new foreground pid.
    pub fn start(on_change: Callback) -> ForegroundWatcher {
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::Builder::new()
            .name("foreground-watcher".into())
            .spawn(move || {
                CALLBACK.with(|cb| *cb.borrow_mut() = Some(on_change));
                // SAFETY: out-of-context hook with a static callback; unhooked before the thread ends.
                let hook = unsafe {
                    SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_FOREGROUND,
                        None,
                        Some(on_event),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    )
                };
                // SAFETY: plain FFI call.
                let _ = tx.send(unsafe { GetCurrentThreadId() });
                let mut msg = MSG::default();
                // SAFETY: standard message loop; GetMessageW blocks until a message arrives.
                unsafe {
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    if !hook.is_invalid() {
                        let _ = UnhookWinEvent(hook);
                    }
                }
                CALLBACK.with(|cb| *cb.borrow_mut() = None);
            })
            .expect("spawn foreground watcher");
        let thread_id = rx.recv().unwrap_or(0);
        ForegroundWatcher { thread_id, handle: Some(handle) }
    }

    /// Stops the watcher and waits for its thread to end.
    pub fn stop(mut self) {
        self.quit();
    }

    fn quit(&mut self) {
        if let Some(h) = self.handle.take() {
            // SAFETY: posting WM_QUIT to the watcher thread's queue.
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            let _ = h.join();
        }
    }
}

impl Drop for ForegroundWatcher {
    fn drop(&mut self) {
        self.quit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn starts_and_stops() {
        let w = ForegroundWatcher::start(Box::new(|_| {}));
        assert_ne!(w.thread_id, 0);
        w.stop();
    }

    #[test]
    #[ignore = "launches Character Map and needs an interactive desktop"]
    fn foreground_reports_charmap() {
        let (tx, rx) = mpsc::channel();
        let w = ForegroundWatcher::start(Box::new(move |pid| {
            let _ = tx.send(pid);
        }));
        let exe = std::path::PathBuf::from(r"C:\Windows\System32\charmap.exe");
        crate::process::launch(&exe, &[]).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut seen = false;
        while std::time::Instant::now() < deadline {
            if let Ok(pid) = rx.recv_timeout(Duration::from_millis(200))
                && crate::process::exe_path(pid).is_some_and(|p| p.ends_with("charmap.exe"))
            {
                seen = true;
                break;
            }
        }
        for pid in crate::process::pids_for_exe(&exe) {
            crate::process::close_windows(pid);
        }
        w.stop();
        assert!(seen, "no foreground event for charmap");
    }
}
