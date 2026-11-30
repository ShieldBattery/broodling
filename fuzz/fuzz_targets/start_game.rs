#![no_main]

use broodling_core::Game;
use broodling_load::game_setup_from_replay;
use libfuzzer_sys::fuzz_target;

// The loader bounds the pool limits and the map size, so starting a game from any replay it
// accepts must neither panic nor allocate more than a real game does.
fuzz_target!(|data: &[u8]| {
    let Ok(loaded) = game_setup_from_replay(data) else {
        return;
    };
    let _ = Game::start(&loaded.setup);
});
