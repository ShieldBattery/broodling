#![no_main]
//! Commands built from the fuzzer's bytes against the units a base game holds, so they name real
//! units, positions on the map and the players' own selections, which raw command bytes rarely
//! do (`common::orders`, the scenario generator's vocabulary): selections, targeted orders and
//! right clicks on units or points, builds, trains, morphs, research, upgrades, hotkeys and the
//! simple commands, each as one of the game's players, with steps between. The first byte picks
//! a base (`common`). Allowed: commands refused, the run marked inexact. Not allowed: a panic, an
//! allocation inside a step that stays exact, or a step slower than `common::SLOW` (logged).

#[path = "common/mod.rs"]
mod common;

use broodling_cli::count_alloc::Counting;
use broodling_core::command::{PlayerCommand, command_length, decode_command};
use common::orders::{self, Bytes};
use libfuzzer_sys::fuzz_target;

#[global_allocator]
static ALLOC: Counting = Counting;

// The bases are built before the first input, outside its time limit.
fuzz_target!(init: { common::bases(); }, |data: &[u8]| {
    let bases = common::bases();
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    if bases.is_empty() {
        return;
    }
    let base = &bases[usize::from(pick) % bases.len()];
    let what = format!("play_orders {}", base.name);
    let mut game = common::scratch(base);
    let mut b = Bytes(rest);
    let end = game.frame.saturating_add(common::MAX_FRAMES);
    let mut batch: Vec<PlayerCommand> = Vec::new();
    let mut wire = Vec::new();
    while !b.0.is_empty() && game.frame < end {
        let op = b.u8();
        if op < 0x40 {
            // Step: the batch so far on the first frame, then empty frames.
            for i in 0..=(op % 16) {
                let commands = if i == 0 { &batch[..] } else { &[] };
                common::checked_step(&mut game, commands, &what, data);
            }
            batch.clear();
        } else {
            let p = op % 8;
            wire.clear();
            orders::command(&game, p, &mut b, &mut wire);
            assert_eq!(
                command_length(wire[0], wire.get(1).copied()),
                Some(wire.len()),
                "the builder wrote a command of the wrong length: {wire:02x?}"
            );
            let c = decode_command(&wire);
            if std::env::var_os("FUZZ_SHOW").is_some() {
                eprintln!("frame {} player {p}: {c:?}", game.frame);
            }
            batch.push(PlayerCommand { player: p, command: c });
        }
    }
    let before: Vec<_> = base.game.inexact_reasons().collect();
    common::note_marks(&before, &game, &what, data);
});
