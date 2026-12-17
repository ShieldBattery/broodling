#![no_main]

use broodling_load::game_setup_from_replay;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(mut loaded) = game_setup_from_replay(data) {
        let _ = loaded.commands(loaded.setup.dispatch);
    }
});
