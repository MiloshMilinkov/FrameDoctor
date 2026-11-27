//! Records one process with PresentMon until it exits, then prints the CSV path and output.
//! Usage: record --pid <pid> --out <file.csv> [--elevated]

use std::path::PathBuf;

use framedoctor_winsys::presentmon::{Runner, sidecar_path};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = framedoctor_winsys::elevate::handle_elevated_args(&args) {
        std::process::exit(code);
    }
    let get = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    let pid: u32 = get("--pid").and_then(|s| s.parse().ok()).expect("--pid required");
    let out = PathBuf::from(get("--out").expect("--out required"));
    let elevated = args.iter().any(|a| a == "--elevated");
    let exe = sidecar_path();
    println!("PresentMon: {}", exe.display());
    let log = out.with_extension("log");
    let mut runner = Runner::start(&exe, pid, &out, &log, elevated).expect("start PresentMon");
    let _ = framedoctor_winsys::process::wait_exit(pid);
    let exit = runner.stop();
    println!("exit code {}\n{}", exit.code, exit.output);
    println!("csv: {} (exists: {})", out.display(), out.exists());
}
