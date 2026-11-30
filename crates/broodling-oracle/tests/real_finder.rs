//! The unit finder spec against the dumps checked in under `assets/oracle`: static consistency
//! of every dump, insertion order at `init` and moves between consecutive steps. A directory
//! that is not present is skipped. Run with `--nocapture` for the per-claim counts.

use broodling_oracle::witness::{Outcome, witness_finder_dir};
use std::path::Path;

#[test]
fn finder_witness_over_checked_in_dumps() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/oracle");
    let mut ran = 0;
    let mut failures = Vec::new();
    for dir in ["runA", "runB", "anthem-zvp/dumps"] {
        let dir = root.join(dir);
        if !dir.is_dir() {
            eprintln!("{} is not present; skipping", dir.display());
            continue;
        }
        let claims = witness_finder_dir(&dir).expect("dump directory is readable");
        for c in &claims {
            println!("{c}");
            if matches!(c.outcome, Outcome::Fail(_)) {
                failures.push(c.to_string());
            }
        }
        ran += claims.len();
    }
    println!("{ran} claims");
    assert!(
        failures.is_empty(),
        "claims failed:\n{}",
        failures.join("\n")
    );
}
