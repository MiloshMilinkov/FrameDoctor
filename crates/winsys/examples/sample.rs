//! Runs the Stutter Detective sampler against a process every 500 ms and prints a summary.
//! Usage: sample --pid <game pid> [--seconds 60]

use std::time::{Duration, Instant};

use framedoctor_winsys::sampler::Sampler;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).and_then(|s| s.parse::<u64>().ok());
    let pid = get("--pid").expect("--pid required") as u32;
    let seconds = get("--seconds").unwrap_or(60);
    let mut s = Sampler::new(pid).expect("sampler");
    let start = Instant::now();
    let mut n = 0;
    let (mut game_cpu, mut game_gpu, mut procs) = (0.0f32, 0.0f32, 0usize);
    while start.elapsed().as_secs() < seconds {
        std::thread::sleep(Duration::from_millis(500));
        let sample = s.sample(start.elapsed().as_secs_f64() * 1000.0);
        n += 1;
        procs += sample.procs.len();
        if let Some(g) = sample.procs.iter().find(|p| p.pid == pid) {
            game_cpu += g.cpu_pct;
            game_gpu += g.gpu_pct;
        }
    }
    let n_f = n.max(1) as f32;
    println!(
        "{{\"samples\":{n},\"avg_active_procs\":{:.0},\"game_cpu_pct\":{:.1},\"game_gpu_pct\":{:.1},\"game_luid\":{:?},\"pcie\":{:?}}}",
        procs as f32 / n_f,
        game_cpu / n_f,
        game_gpu / n_f,
        s.game_luid(),
        s.pcie_now().iter().map(|l| format!("x{} gen{}/{}", l.current_width, l.current_gen, l.max_gen)).collect::<Vec<_>>()
    );
}
