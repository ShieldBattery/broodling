//! The creep spec's growth and placement against the checked-in Zerg-vs-Protoss init dump: the
//! starting Hatchery's creep on every tile, and the draw count of its set-up. Skipped when the
//! dump or replay is not on disk. Run with `--nocapture` for the counts.

use broodling_oracle::witness::witness_creep_dir;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn creep_witness_over_checked_in_dumps() {
    let run = repo().join("assets/oracle/anthem-zvp");
    let (dir, replay) = (
        run.join("dumps"),
        run.join("ZvP-1v1-Anthem_0.910-1774561239.rep"),
    );
    if !dir.join("state-f000000-s000000-b0-init.bin").exists() || !replay.exists() {
        eprintln!("{}: dump or replay not on disk; skipping", run.display());
        return;
    }
    let claims = witness_creep_dir(&dir, &replay).expect("dump and map load");
    for c in &claims {
        println!("{c}");
    }
    let failures: Vec<String> = claims
        .iter()
        .filter(|c| c.failed())
        .map(ToString::to_string)
        .collect();
    assert!(
        failures.is_empty(),
        "claims failed:\n{}",
        failures.join("\n")
    );
}
