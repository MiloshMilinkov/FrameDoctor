//! Re-runs the current analysis on saved recordings (for ones made by an older version).
//! Usage: reanalyze [<session id>]   (no id: every saved session)

use std::fs;

use framedoctor_core::record;
use framedoctor_winsys::paths;

fn main() {
    let dir = paths::sessions_dir();
    let wanted = std::env::args().nth(1);
    for s in record::list(&dir) {
        if wanted.as_deref().is_some_and(|w| w != s.id) {
            continue;
        }
        let Ok(old) = record::load(&dir, &s.id) else {
            eprintln!("{}: couldn't read it, skipped", s.id);
            continue;
        };
        let new = record::reanalyze(old);
        // Remove the old files first so the session keeps its id.
        let _ = fs::remove_file(dir.join(format!("{}.json", s.id)));
        let _ = fs::remove_file(dir.join(format!("{}.summary.json", s.id)));
        match record::save(&dir, new) {
            Ok(saved) => println!("{}: {} spikes (was {}), {:.1} fps", saved.id, saved.spikes, s.spikes, saved.avg_fps),
            Err(e) => eprintln!("{}: couldn't save: {e}", s.id),
        }
    }
}
