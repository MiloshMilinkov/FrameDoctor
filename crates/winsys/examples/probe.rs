//! Prints what FrameDoctor sees on this PC, then the Health Check results.
//! Usage: cargo run -p framedoctor-winsys --example probe [-- --json]

use framedoctor_core::checks::{DX_PREFS_KEY, run_all};
use framedoctor_core::model::Hive;
use framedoctor_core::traits::SystemProbe;
use framedoctor_winsys::probe::WinProbe;

fn show<T: serde::Serialize>(label: &str, r: Result<T, framedoctor_core::traits::ProbeError>) {
    match r {
        Ok(v) => println!("== {label}\n{}", serde_json::to_string_pretty(&v).unwrap()),
        Err(e) => println!("== {label}\nERROR: {e}"),
    }
}

fn main() {
    let p = WinProbe::new();
    if std::env::args().any(|a| a == "--json") {
        println!("{}", serde_json::to_string_pretty(&run_all(&p, &[], &[])).unwrap());
        return;
    }
    show("displays (active only, modes trimmed)", p.displays().map(|d| {
        d.into_iter()
            .filter(|d| d.active)
            .map(|mut d| {
                let cur = d.current;
                d.modes.retain(|m| m.width == cur.width && m.height == cur.height);
                d
            })
            .collect::<Vec<_>>()
    }));
    show("power schemes", p.power_schemes());
    show("memory", p.memory_modules());
    show("gpus", p.gpus());
    show("pcie", p.pcie_links());
    show("libraries", p.libraries());
    show("gpu preferences", p.reg_string_values(Hive::CurrentUser, DX_PREFS_KEY));
    println!("== health check");
    for r in run_all(&p, &[], &[]) {
        println!("[{:?}] {} — {}", r.status, r.title, r.summary);
        for e in &r.evidence {
            println!("        {e}");
        }
    }
}
