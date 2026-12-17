#![no_main]
//! A command stream played on a started game: the first byte picks a base game (a replay played
//! to a point, `common`), the rest is a replay command section (frame, size, commands) whose
//! frames count from that point. Stock and ShieldBattery playback come from the bases'
//! own replays. Allowed: commands ignored, the run marked inexact. Not allowed: a panic, an
//! allocation inside a step that stays exact, or a step slower than `common::SLOW` (logged).

#[path = "common/mod.rs"]
mod common;

use broodling_cli::count_alloc::Counting;
use libfuzzer_sys::fuzz_target;

#[global_allocator]
static ALLOC: Counting = Counting;

// The bases are built before the first input, outside its time limit.
fuzz_target!(init: { common::bases(); }, |data: &[u8]| {
    let bases = common::bases();
    let Some((&pick, stream)) = data.split_first() else {
        return;
    };
    if bases.is_empty() {
        return;
    }
    let base = &bases[usize::from(pick) % bases.len()];
    let reader = broodling_load::Reader::of(base.setup.dispatch);
    let Ok(batches) = broodling_load::decode_commands_with(stream, &base.users, reader) else {
        return;
    };
    let what = format!("play_commands {}", base.name);
    let mut game = common::scratch(base);
    common::play(&mut game, &batches, &what, data);
    let before: Vec<_> = base.game.inexact_reasons().collect();
    common::note_marks(&before, &game, &what, data);
});
