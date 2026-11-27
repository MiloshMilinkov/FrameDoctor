//! Measures the CPU and private memory of a process and all its descendants.
//! Usage: measure (--name FrameDoctor.exe | --pid 1234) [--seconds 300] [--list]
//! Prints one JSON line: { seconds, cpu_pct_one_core, private_mb_total, process_count }.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use framedoctor_winsys::process;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn tree(root: u32) -> Vec<u32> {
    let mut pids = vec![root];
    pids.extend(process::children_of(root));
    pids
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seconds: u64 = arg(&args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(300);
    let root: u32 = match (arg(&args, "--pid"), arg(&args, "--name")) {
        (Some(pid), _) => pid.parse().expect("--pid must be a number"),
        (None, Some(name)) => *process::find_by_name(&name).first().unwrap_or_else(|| {
            eprintln!("no process named {name}");
            std::process::exit(1)
        }),
        _ => {
            eprintln!("usage: measure (--name <exe> | --pid <pid>) [--seconds N]");
            std::process::exit(2)
        }
    };

    // Per pid: first CPU value seen and latest one; the sum of deltas is the tree's CPU use.
    let mut first: HashMap<u32, u64> = HashMap::new();
    let mut last: HashMap<u32, u64> = HashMap::new();
    let start = Instant::now();
    let end = start + Duration::from_secs(seconds);
    loop {
        for pid in tree(root) {
            if let Some(cpu) = process::cpu_time_100ns(pid) {
                first.entry(pid).or_insert(cpu);
                last.insert(pid, cpu);
            }
        }
        let now = Instant::now();
        if now >= end {
            break;
        }
        std::thread::sleep(Duration::from_secs(1).min(end - now));
    }
    let elapsed = start.elapsed().as_secs_f64();
    let cpu_100ns: u64 = last.iter().map(|(pid, v)| v - first[pid]).sum();
    let cpu_pct = cpu_100ns as f64 / (elapsed * 1e7) * 100.0;
    let alive = tree(root);
    if args.iter().any(|a| a == "--list") {
        let names = process::snapshot();
        for pid in &alive {
            let name = names.iter().find(|p| p.pid == *pid).map(|p| p.name.as_str()).unwrap_or("?");
            let mb = process::private_bytes(*pid).unwrap_or(0) as f64 / 1_048_576.0;
            eprintln!("  {pid:>6} {name:<28} {mb:>7.1} MB private");
        }
    }
    let private: u64 = alive.iter().filter_map(|&p| process::private_bytes(p)).sum();
    println!(
        "{{\"seconds\":{:.1},\"cpu_pct_one_core\":{:.4},\"private_mb_total\":{:.1},\"process_count\":{}}}",
        elapsed,
        cpu_pct,
        private as f64 / 1_048_576.0,
        alive.len()
    );
}
