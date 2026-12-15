//! The vision spec's tile rules against the dumps under `assets/oracle`: every vision
//! bit of every tile at init, after each early step and across frames 96 to 104. Built with the
//! `captures` feature only; fails when a run's dumps or replay are not on disk. Run with
//! `--nocapture` for the per-claim counts.

use broodling_oracle::witness::{Outcome, witness_vision_dir};
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn vision_witness_over_checked_in_dumps() {
    let pole_star = repo().join("testdata/games/TvP-1v1-Pole_Star_1.1-1775940490.rep");
    let anthem = repo().join("testdata/games/ZvP-1v1-Anthem_0.910-1774561239.rep");
    let runs = [
        ("runA", pole_star.clone()),
        ("runB", pole_star),
        ("anthem-zvp/dumps", anthem),
    ];
    let mut failures = Vec::new();
    let mut ran = 0;
    for (dir, replay) in runs {
        let dir = repo().join("assets/oracle").join(dir);
        assert!(dir.is_dir(), "{}: the dumps are not on disk", dir.display());
        assert!(
            replay.exists(),
            "{}: the replay is not on disk",
            replay.display()
        );
        let claims = witness_vision_dir(&dir, &replay).expect("dumps and map load");
        for c in &claims {
            println!("{}: {c}", dir.display());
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
