#![no_main]
//! Network turns as a relay would feed `LiveGame::step_turn`: the first byte picks a base (a
//! ShieldBattery replay started live and stepped on its own turns to a point), then records:
//! `0 slot len bytes` adds a turn, `1 slot reason` a leave, `2 slot len bytes` injects commands,
//! `3 slot ...` adds a well-formed command to the slot's turn (`common::orders`, so it reaches
//! the simulation through ShieldBattery's filter), anything else ends the network step. At most
//! `MAX_STEPS` steps. Allowed: commands ignored, the run marked inexact. Not allowed: a panic, an
//! allocation in a step that stays exact, or a step slower than `common::SLOW` (logged).

#[path = "common/mod.rs"]
mod common;

use broodling_cli::count_alloc::{self, Counting};
use broodling_core::live::{Leave, LiveGame, LiveSnapshot, Netcode, Turn, TurnTiming};
use broodling_core::ruleset::GameSource;
use broodling_load::turns::{leave_reason, replay_turns};
use common::orders;
use libfuzzer_sys::fuzz_target;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[global_allocator]
static ALLOC: Counting = Counting;

const MAX_STEPS: usize = 240;
const POINTS: [u32; 3] = [0, 60, 1500];

struct LiveBase {
    name: String,
    game: LiveGame,
    snap: LiveSnapshot,
}

fn bases() -> &'static Mutex<Vec<LiveBase>> {
    static BASES: OnceLock<Mutex<Vec<LiveBase>>> = OnceLock::new();
    BASES.get_or_init(|| {
        let dir = std::env::var_os("BROODLING_FUZZ_BASES")
            .map_or_else(|| "assets/fuzz/bases".into(), std::path::PathBuf::from);
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .map(|d| d.filter_map(Result::ok).map(|e| e.path()).collect())
            .unwrap_or_default();
        files.sort();
        let mut out = Vec::new();
        for p in files {
            let Ok(bytes) = std::fs::read(&p) else {
                continue;
            };
            let Ok(mut loaded) = broodling_load::game_setup_from_replay(&bytes) else {
                continue;
            };
            if !loaded.setup.multiplayer {
                continue;
            }
            let Ok(raw) = loaded.raw_commands() else {
                continue;
            };
            let Ok((steps, _)) = replay_turns(&raw) else {
                continue;
            };
            let mut setup = loaded.setup;
            setup.source = GameSource::Live;
            let Ok(mut live) =
                LiveGame::start(&setup, TurnTiming::SHIELDBATTERY, Netcode::Rollback)
            else {
                continue;
            };
            let name = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            for point in POINTS {
                while live.game().frame < point && (live.game().frame as usize) < steps.len() {
                    let step = &steps[live.game().frame as usize];
                    let turns: Vec<Turn> = step
                        .turns
                        .iter()
                        .map(|(slot, c)| Turn {
                            slot: *slot,
                            commands: c,
                        })
                        .collect();
                    live.step_turn(&step.leaves, &turns);
                }
                if live.game().frame < point {
                    break;
                }
                let mut snap = live.snapshot_buffer();
                live.snapshot(&mut snap);
                let mut copy =
                    LiveGame::start(&setup, TurnTiming::SHIELDBATTERY, Netcode::Rollback)
                        .expect("started once already");
                copy.restore(&snap);
                out.push(LiveBase {
                    name: format!("{name}@{point}"),
                    game: copy,
                    snap,
                });
            }
        }
        eprintln!("live fuzz bases: {}", out.len());
        Mutex::new(out)
    })
}

// The bases are built before the first input, outside its time limit.
fuzz_target!(init: { bases(); }, |data: &[u8]| {
    let mut bases = bases().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((&pick, mut rest)) = data.split_first() else {
        return;
    };
    if bases.is_empty() {
        return;
    }
    let n = bases.len();
    let base = &mut bases[usize::from(pick) % n];
    let snap = &base.snap;
    base.game.restore(snap);
    let before: Vec<_> = base.game.game().inexact_reasons().collect();
    let what = format!("live_turns {}", base.name);
    let mut steps = 0;
    let mut built: [Vec<u8>; 8] = Default::default();
    while !rest.is_empty() && steps < MAX_STEPS {
        let mut leaves: Vec<Leave> = Vec::new();
        let mut turns: Vec<Turn> = Vec::new();
        for b in &mut built {
            b.clear();
        }
        while let Some((&kind, r)) = rest.split_first() {
            rest = r;
            match kind {
                3 => {
                    // A well-formed command for the slot's turn, built as `play_orders` builds
                    // it, as the slot's player.
                    let [slot, ref r @ ..] = *rest else {
                        rest = &[];
                        break;
                    };
                    let slot = slot % 8;
                    let game = base.game.game();
                    let player = game.net_game_player(slot).unwrap_or(slot);
                    let mut b = orders::Bytes(r);
                    orders::command(game, player, &mut b, &mut built[usize::from(slot)]);
                    rest = b.0;
                }
                0 | 2 => {
                    let [slot, len, ref r @ ..] = *rest else {
                        rest = &[];
                        break;
                    };
                    let len = usize::from(len).min(r.len());
                    let (bytes, r) = r.split_at(len);
                    rest = r;
                    if kind == 0 {
                        turns.push(Turn { slot, commands: bytes });
                    } else {
                        base.game.inject(slot, bytes);
                    }
                }
                1 => {
                    let [slot, reason, ref r @ ..] = *rest else {
                        rest = &[];
                        break;
                    };
                    rest = r;
                    leaves.push(Leave { slot, reason: leave_reason(reason) });
                }
                _ => break,
            }
        }
        for (slot, commands) in built.iter().enumerate() {
            // A raw turn for the same slot, given first, wins.
            if !commands.is_empty() {
                turns.push(Turn { slot: slot as u8, commands });
            }
        }
        let exact = base.game.game().inexact().is_none();
        let frame = base.game.game().frame;
        let t = Instant::now();
        count_alloc::arm();
        base.game.step_turn(&leaves, &turns);
        let calls = count_alloc::disarm();
        let took = t.elapsed();
        if exact && base.game.game().inexact().is_none() && calls > 0 {
            panic!("{what}: {calls} allocator calls in an exact turn at frame {frame}");
        }
        if took >= common::SLOW {
            common::log_slow(&what, frame, took, data);
        }
        steps += 1;
    }
    common::note_marks(&before, base.game.game(), &what, data);
});
