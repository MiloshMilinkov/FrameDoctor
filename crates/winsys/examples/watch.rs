//! Prints the exe of each new foreground window. Usage: watch [--seconds N] (default: until Ctrl+C).

use std::time::Duration;

use framedoctor_winsys::foreground::ForegroundWatcher;
use framedoctor_winsys::process;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seconds: Option<u64> = args.iter().position(|a| a == "--seconds").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok());
    let watcher = ForegroundWatcher::start(Box::new(|pid| {
        let exe = process::exe_path(pid).map(|p| p.display().to_string()).unwrap_or_else(|| "?".into());
        println!("foreground: pid {pid} {exe}");
    }));
    println!("watching (pid {})", std::process::id());
    match seconds {
        Some(s) => std::thread::sleep(Duration::from_secs(s)),
        None => loop {
            std::thread::park();
        },
    }
    watcher.stop();
}
