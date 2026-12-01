//! Import, then compare with the same dump: zero differences in every class, on every dump of
//! every capture. The proof that the import and the comparison cover the same state.
//!
//! Prints the classes checked with their counts (`--nocapture`). Skipped when no capture is on
//! disk, but fails if captures are on disk and none loads, or if a capture holds fewer dumps than
//! its [`DUMP_FLOOR`] (a truncated folder). A release build checks every dump (about 40 s); a
//! debug build checks every tenth. `BROODLING_ROUND_TRIP_STRIDE=n` checks every nth dump.

mod common;

use broodling_core::Game;
use broodling_oracle::compare::{Comparison, compare_all};
use broodling_oracle::import::state_image;
use broodling_oracle::{Dump, Snapshot};
use std::collections::BTreeMap;

/// The dumps each capture holds; a capture with fewer is incomplete on this disk.
const DUMP_FLOOR: &[(&str, usize)] = &[
    ("anthem-f10895", 106),
    ("anthem-f14195", 79),
    ("anthem-f2700", 233),
    ("anthem-f2900", 101),
    ("anthem-long", 225),
    ("anthem-windows", 164),
    ("anthem-zvp", 3),
    ("dlair-f10695", 105),
    ("dlair-long", 205),
    ("dragons-lair-zvp", 3),
    ("fighting-spirit-2v2", 3),
    ("fs2v2-f10745", 91),
    ("fs2v2-f5295", 106),
    ("fs2v2-f9795", 105),
    ("fs2v2-long", 191),
    ("fs2v2-windows", 93),
    ("mix-f0001", 106),
    ("mix-f9495", 106),
    ("mix-long", 520),
    ("polestar-f1000", 101),
    ("polestar-f10495", 106),
    ("polestar-f11995", 105),
    ("polestar-f1290", 71),
    ("polestar-f13545", 255),
    ("polestar-f14095", 105),
    ("polestar-f14495", 81),
    ("polestar-f2200", 101),
    ("polestar-f250", 13),
    ("polestar-f3300", 101),
    ("polestar-f3700", 101),
    ("polestar-f3800", 101),
    ("polestar-f4395", 206),
    ("polestar-f4595", 206),
    ("polestar-f5095", 106),
    ("polestar-f6295", 106),
    ("polestar-f7095", 206),
    ("polestar-f9895", 106),
    ("polestar-long", 228),
    ("polestar-windows", 205),
    ("pvp-long", 188),
    ("pvt-long", 346),
    ("pvz-f12170", 91),
    ("pvz-f9295", 306),
    ("pvz-long", 273),
    ("runA", 21),
    ("runB", 21),
    ("tvz-f11495", 105),
    ("tvz-f13995", 84),
    ("tvz-f16295", 105),
    ("tvz-f16790", 76),
    ("tvz-f8295", 106),
    ("tvz-long", 265),
    ("tvz2-long", 386),
    ("tvz2-windows", 290),
];

#[test]
fn every_dump_survives_import_and_comparison() {
    let stride: usize = std::env::var("BROODLING_ROUND_TRIP_STRIDE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(if cfg!(debug_assertions) { 10 } else { 1 })
        .max(1);
    let mut failures = Vec::new();
    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut dumps = 0;
    for capture in common::captures() {
        let (setup, _) = capture.load();
        let terrain = common::terrain(&setup);
        let files = capture.dump_files();
        if let Some(&(_, floor)) = DUMP_FLOOR.iter().find(|(n, _)| *n == capture.name)
            && files.len() < floor
        {
            failures.push(format!(
                "{}: {} dumps, fewer than {floor}",
                capture.name,
                files.len()
            ));
        }
        let mut n = 0;
        for file in files.iter().step_by(stride) {
            let dump = Dump::load(&file.stem).expect("dump loads");
            let snap = Snapshot::read(&dump).expect("dump decodes");
            let image = match state_image(&snap) {
                Ok(i) => i,
                Err(e) => {
                    failures.push(format!("{}: {e}", file.stem.display()));
                    continue;
                }
            };
            let game = match Game::import(&setup, Some(terrain.clone()), &image) {
                Ok(g) => g,
                Err(e) => {
                    failures.push(format!("{}: import: {e}", file.stem.display()));
                    continue;
                }
            };
            let c: Comparison = compare_all(&game, &snap);
            for (class, count) in &c.checked {
                *totals.entry(class.clone()).or_default() += count;
            }
            if !c.diffs.is_empty() {
                failures.push(format!(
                    "{}:\n{}",
                    file.stem.display(),
                    c.summary(3)
                        .lines()
                        .filter(|l| !l.starts_with("pass:"))
                        .collect::<Vec<_>>()
                        .join("\n")
                ));
            }
            n += 1;
        }
        println!("{}: {n} dumps round-tripped", capture.name);
        dumps += n;
    }
    println!("{dumps} dumps, {} classes:", totals.len());
    for (class, count) in &totals {
        println!("    {class}: {count}");
    }
    for f in failures.iter().take(20) {
        println!("{f}");
    }
    if common::oracle_has_captures() {
        assert!(dumps > 0, "captures are on disk but no dump was checked");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
}
