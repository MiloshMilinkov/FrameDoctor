//! Full Stutter Detective pipeline on one process: PresentMon + sampler + analysis + saved session.
//! Usage: record_session --pid <pid> --name <game> [--elevated] [--dir <sessions dir>]
//! Stops when the process exits; prints the session summary and top spikes.

use std::path::PathBuf;

use framedoctor_core::record;
use framedoctor_winsys::recorder::Recorder;
use framedoctor_winsys::{paths, process};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = framedoctor_winsys::elevate::handle_elevated_args(&args) {
        std::process::exit(code);
    }
    let get = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    let pid: u32 = get("--pid").and_then(|s| s.parse().ok()).expect("--pid required");
    let name = get("--name").unwrap_or_else(|| "game".into());
    let dir = get("--dir").map(PathBuf::from).unwrap_or_else(paths::sessions_dir);
    let exe = process::exe_path(pid).unwrap_or_default();
    let rec = match Recorder::start(&dir, pid, &name, &exe, args.iter().any(|a| a == "--elevated")) {
        Ok(r) => r,
        Err(e) => {
            println!("start failed: {e:?}");
            return;
        }
    };
    eprintln!("[record_session] waiting for pid {pid} to exit");
    let waited = process::wait_exit(pid);
    eprintln!("[record_session] game exited ({waited:?}); stopping");
    match rec.stop() {
        Ok(summary) => {
            println!("{}", serde_json::to_string_pretty(&summary).unwrap());
            let full = record::load(&dir, &summary.id).unwrap();
            for s in full.analysis.spikes.iter().take(8) {
                let causes: Vec<String> = s.causes.iter().map(|c| format!("{:?}: {}", c.kind, c.evidence)).collect();
                println!("spike at {:.1} s: {:.1} ms (baseline {:.1}) -> {}", s.t_ms / 1000.0, s.frame_ms, s.baseline_ms, causes.join(" | "));
            }
            println!("offenders: {:?}\npcie: {:?}\nluid: {:?}\nsamples: {}", full.analysis.offenders, full.meta.pcie, full.meta.game_luid, full.samples.len());
        }
        Err(e) => println!("stop failed: {e:?}"),
    }
}
