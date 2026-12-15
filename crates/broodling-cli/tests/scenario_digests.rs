//! Every scenario under `scenarios/`, built from its text and the game's maps and played to its
//! end, gives the digests checked in as `scenarios/digests.tsv` (`scenario_digests.rs`), so a
//! machine with a StarCraft install and no captures holds the engine to the states its captures
//! verified. The maps folder is `BROODLING_MAPS`, else a standard install's; without the folder the
//! test prints a notice and passes, unless `BROODLING_REQUIRE_MAPS=1`. A folder without a
//! scenario's map fails the test.

use broodling_cli::scenario_digests::{MAPS_VAR, compare, listing, maps_folder};
use broodling_scenario::BuildError;
use std::io::Write as _;

const REQUIRE_VAR: &str = "BROODLING_REQUIRE_MAPS";

#[test]
fn scenarios_reach_the_checked_in_digests() {
    let scenarios = broodling_cli::repo().join("scenarios");
    let played = match listing(&scenarios, &maps_folder(), broodling_cli::workers()) {
        Ok(l) => l,
        Err(BuildError::Map(e)) => {
            assert!(
                !maps_folder().is_dir(),
                "a scenario's map cannot be read from the maps folder: {e}"
            );
            let notice = format!(
                "scenario digests not checked: no StarCraft maps ({e}); set {MAPS_VAR} to the \
                 install's Maps folder"
            );
            assert!(
                std::env::var_os(REQUIRE_VAR).is_none_or(|v| v != "1"),
                "{notice}"
            );
            // Straight to standard error: the test harness captures `println!` and `eprintln!`
            // of a passing test, and this notice must show in a plain `cargo test`.
            let _ = writeln!(std::io::stderr(), "{notice}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let checked_in = std::fs::read_to_string(scenarios.join("digests.tsv")).unwrap_or_default();
    let differences = compare(&checked_in, &played);
    assert!(
        differences.is_empty(),
        "{} scenarios part from scenarios/digests.tsv (the window is from the last equal entry \
         to the first differing one):\n{}",
        differences.len(),
        differences.join("\n")
    );
}
