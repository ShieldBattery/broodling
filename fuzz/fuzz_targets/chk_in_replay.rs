#![no_main]
//! Arbitrary bytes as the map of a well-formed replay, so the fuzzer reaches the `CHK` sections
//! (`UNIS`/`UNIx`, `UPRP`, `MRGN`, `TRIG` and the rest) past the container. The first byte picks
//! the header: Use Map Settings with two humans, the same with a computer, or a melee game.
//! The replay is loaded, started and stepped a few frames, the trigger runs among them.
//! Allowed: an error at load or start. Not allowed: a panic, a hang or unbounded memory.

use broodling_core::Game;
use broodling_scenario::scenario::Scenario;
use libfuzzer_sys::fuzz_target;
use std::sync::OnceLock;

const HEADERS: [&str; 3] = [
    "map x\nseed 1\nend 40\nplayer 0 terran\nplayer 1 zerg\n",
    "map x\nseed 2\nend 40\nplayer 0 protoss\nplayer 1 terran computer\n",
    "map x\nseed 3\nend 40\ntemplate 2 subtype=1 victory=1 resources=1 units=2 minerals=50\nplayer 0 terran\nplayer 1 zerg\n",
];

fn scenarios() -> &'static [Scenario] {
    static S: OnceLock<Vec<Scenario>> = OnceLock::new();
    S.get_or_init(|| {
        HEADERS
            .iter()
            .map(|t| Scenario::parse(t).expect("a fixed header parses"))
            .collect()
    })
}

fuzz_target!(|data: &[u8]| {
    // A replay holds no empty block, so an empty map is not a replay's.
    let Some((&pick, chk @ [_, ..])) = data.split_first() else {
        return;
    };
    let s = &scenarios()[usize::from(pick) % HEADERS.len()];
    let replay = broodling_scenario::replay_around(s, chk, &[]);
    let Ok(loaded) = broodling_load::game_setup_from_replay(&replay) else {
        return;
    };
    let Ok(mut game) = Game::start(&loaded.setup) else {
        return;
    };
    game.run_early_steps();
    for _ in 0..36 {
        game.step_frame(&[]);
    }
});
