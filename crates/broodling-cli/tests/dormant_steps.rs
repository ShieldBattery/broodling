//! Debug builds: every scenario under `scenarios/` played with `Game::check_dormant_steps` on,
//! which checks a sample of the body-dormant units' short body steps against the full timer and
//! order steps run on a copy of the game, so a change to the timers or the gate that breaks
//! their equivalence fails here. Without the game's maps folder the test prints a notice and
//! passes; a folder without a scenario's map fails it.

#![cfg(debug_assertions)]

use broodling_cli::digests::parallel_map;
use broodling_cli::scenario_digests::maps_folder;
use broodling_cli::soak::open_bytes;
use broodling_scenario::BuildError;
use std::io::Write as _;

#[test]
fn short_body_steps_equal_full_ones_over_the_scenarios() {
    let dir = broodling_cli::repo().join("scenarios");
    let maps = maps_folder();
    let mut texts: Vec<_> = std::fs::read_dir(&dir)
        .expect("the scenarios folder")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    texts.sort();
    let played = parallel_map(&texts, broodling_cli::workers(), |path| {
        let text = std::fs::read_to_string(path).expect("a scenario's text");
        let replay = match broodling_scenario::build_from_text(&text, &maps) {
            Ok(r) => r,
            Err(BuildError::Map(e)) => {
                assert!(
                    !maps.is_dir(),
                    "a scenario's map cannot be read from the maps folder: {e}"
                );
                return false;
            }
            Err(BuildError::Scenario(_)) => return true,
        };
        let Ok(mut opened) = open_bytes(&replay, false) else {
            return true;
        };
        let s = &mut opened.session;
        s.game.check_dormant_steps();
        while !s.done() {
            s.step();
        }
        true
    });
    if played.iter().any(|p| !p) {
        let _ = writeln!(
            std::io::stderr(),
            "short body steps not checked: no StarCraft maps"
        );
    }
}
