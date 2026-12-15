//! The terrain comparisons over the captured dumps, built with the `captures` feature only. Each
//! test fails when its dumps or replay are not on disk.
//!
//! Tile flags are compared on the high half only, with two narrow exclusions, both because the
//! init dump is taken after the starting units were placed:
//! - the occupied bit (0x08000000) on tiles the game marks occupied (building and resource
//!   footprints; map load never sets it, and a tile we mark that the game does not still fails);
//! - every bit of a tile creep spread rewrote (non-zero `creep_original_tiles`, the Hatchery's
//!   creep), whose original tile id is compared instead.

use super::check;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The dump directory under `assets/oracle/<name>`: its `dumps` subdirectory if present.
fn dumps(name: &str) -> PathBuf {
    let dir = repo().join("assets/oracle").join(name);
    let sub = dir.join("dumps");
    if sub.is_dir() { sub } else { dir }
}

fn run(name: &str, replay: &Path) {
    let dir = dumps(name);
    let init = dir.join("static-f000000-s000000-b0-init.bin");
    assert!(
        init.exists(),
        "{}: the capture's dump is not on disk",
        init.display()
    );
    assert!(
        replay.exists(),
        "{}: the replay is not on disk",
        replay.display()
    );
    let c = check(&dir, replay).expect("dumps decode and the map builds");
    println!(
        "{name}: {} regions, {} splits, contours {:?}, excluded: {:?}",
        c.region_count, c.split_count, c.contour_counts, c.exclusions
    );
    let mut failed = String::new();
    for (what, m) in [
        ("tiles", &c.tiles),
        ("regions", &c.regions),
        ("contours", &c.contours),
    ] {
        if !m.is_empty() {
            failed += &format!("{what}:\n{m}");
        }
    }
    assert!(failed.is_empty(), "{name} differs from the game:\n{failed}");
}

#[test]
fn pole_star_matches_the_game() {
    run(
        "runA",
        &repo().join("testdata/games/TvP-1v1-Pole_Star_1.1-1775940490.rep"),
    );
}

#[test]
fn anthem_matches_the_game() {
    run(
        "anthem-zvp",
        &repo().join("testdata/games/ZvP-1v1-Anthem_0.910-1774561239.rep"),
    );
}

#[test]
fn polypoid_matches_the_game() {
    run("mix-f0001", &repo().join("assets/oracle/mix-f0001/mix.rep"));
}

/// A ring of middle ground round a low plateau, whose first scan comes back round to its start
/// without a candidate as large as the last region: the seed stays, and the ring's right half is
/// numbered first.
#[test]
fn ring_seed_matches_the_game() {
    run(
        "aud-2603-f500",
        &repo().join("assets/oracle/aud-2603-f500/audit.rep"),
    );
}
