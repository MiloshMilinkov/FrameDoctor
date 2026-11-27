//! QueryPerformanceCounter: the clock PresentMon's `CPUStartQPC` column uses, so samples line up with frames.

use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

pub fn now() -> u64 {
    let mut v = 0i64;
    // SAFETY: out-pointer to an i64.
    let _ = unsafe { QueryPerformanceCounter(&mut v) };
    v as u64
}

pub fn freq() -> u64 {
    let mut v = 0i64;
    // SAFETY: out-pointer to an i64.
    let _ = unsafe { QueryPerformanceFrequency(&mut v) };
    v as u64
}

#[cfg(test)]
mod tests {
    #[test]
    fn clock_moves() {
        let a = super::now();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(super::now() > a);
        assert!(super::freq() > 0);
    }
}
