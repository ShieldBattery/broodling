#![no_main]
//! Commands built from the fuzzer's bytes against the units a base game holds, so they name real
//! units, positions on the map and the players' own selections, which raw command bytes rarely
//! do: selections, targeted orders and right clicks on units or points, builds, trains, morphs,
//! research, upgrades and the simple commands, each as one of the game's players, with steps
//! between. The first byte picks a base (`common`). Allowed: commands refused, the run marked
//! inexact. Not allowed: a panic, an allocation inside a step that stays exact, or a step slower
//! than `common::SLOW` (logged).

#[path = "common/mod.rs"]
mod common;

use broodling_cli::count_alloc::Counting;
use broodling_core::Game;
use broodling_core::command::{Command, HotkeyAction, PlayerCommand, Point};
use broodling_core::list::Slot;
use broodling_core::unit_pool::UnitTag;
use broodling_rules::{OrderId, TechId, UnitId, UpgradeId};
use libfuzzer_sys::fuzz_target;

#[global_allocator]
static ALLOC: Counting = Counting;

/// The orders a build command carries.
const BUILD_ORDERS: [u8; 7] = [0x19, 0x1e, 0x1f, 0x24, 0x2e, 0x47, 0x9b];

/// Reads the input a byte at a time, zero once it runs out.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn u8(&mut self) -> u8 {
        let Some((&b, rest)) = self.0.split_first() else {
            return 0;
        };
        self.0 = rest;
        b
    }
    fn u16(&mut self) -> u16 {
        u16::from(self.u8()) | u16::from(self.u8()) << 8
    }
}

fn units_of(game: &Game, p: u8) -> Vec<Slot> {
    game.units.player_units(p).collect()
}

fn tag(game: &Game, s: Slot) -> UnitTag {
    game.units.pool.tag_of(s)
}

/// A unit of any player, or none.
fn any_unit(game: &Game, b: &mut Bytes) -> Option<Slot> {
    let all: Vec<Slot> = game.units.walk(game.units.active).collect();
    if all.is_empty() {
        return None;
    }
    Some(all[usize::from(b.u16()) % all.len()])
}

/// A point on the map, from two bytes scaled to its size.
fn point(game: &Game, b: &mut Bytes) -> Point {
    let (w, h) = game.map_size();
    let x = u32::from(b.u16()) * u32::from(w) / 65536;
    let y = u32::from(b.u16()) * u32::from(h) / 65536;
    Point {
        x: x as i16,
        y: y as i16,
    }
}

fn command(game: &Game, p: u8, b: &mut Bytes) -> Command {
    let queued = b.u8() & 1 != 0;
    match b.u8() % 16 {
        0 | 1 => {
            let own = units_of(game, p);
            let n = usize::from(b.u8() % 13);
            let tags = (0..n)
                .filter_map(|_| own.get(usize::from(b.u16()) % own.len().max(1)))
                .map(|&s| tag(game, s))
                .collect();
            Command::Select { tags }
        }
        2..=4 => {
            let order = OrderId(b.u8() % 0xbd);
            let (pos, target) = if b.u8() & 1 == 0 {
                let t = any_unit(game, b);
                let pos = t.map_or(Point { x: 0, y: 0 }, |s| {
                    let q = game.units[s].flingy.position;
                    Point { x: q.x, y: q.y }
                });
                (pos, t.map_or(UnitTag::from_raw(0), |s| tag(game, s)))
            } else {
                (point(game, b), UnitTag::from_raw(0))
            };
            Command::TargetedOrder {
                pos,
                target,
                fow_type: UnitId(0xe4),
                order,
                queued,
            }
        }
        5 | 6 => {
            let (pos, target) = if b.u8() & 1 == 0 {
                let t = any_unit(game, b);
                let pos = t.map_or(Point { x: 0, y: 0 }, |s| {
                    let q = game.units[s].flingy.position;
                    Point { x: q.x, y: q.y }
                });
                (pos, t.map_or(UnitTag::from_raw(0), |s| tag(game, s)))
            } else {
                (point(game, b), UnitTag::from_raw(0))
            };
            Command::RightClick {
                pos,
                target,
                fow_type: UnitId(0xe4),
                queued,
            }
        }
        7 => {
            let at = point(game, b);
            Command::Build {
                order: OrderId(BUILD_ORDERS[usize::from(b.u8()) % BUILD_ORDERS.len()]),
                tile: Point {
                    x: at.x / 32,
                    y: at.y / 32,
                },
                unit_type: UnitId(u16::from(b.u8())),
            }
        }
        8 => Command::Train {
            unit_type: UnitId(u16::from(b.u8())),
        },
        9 => match b.u8() % 3 {
            0 => Command::UnitMorph {
                unit_type: UnitId(u16::from(b.u8())),
            },
            1 => Command::BuildingMorph {
                unit_type: UnitId(u16::from(b.u8())),
            },
            _ => Command::CancelTrain {
                slot: u16::from(b.u8()),
            },
        },
        10 => match b.u8() % 2 {
            0 => Command::Research {
                tech: TechId(b.u8() % 48),
            },
            _ => Command::Upgrade {
                upgrade: UpgradeId(b.u8() % 64),
            },
        },
        11 => Command::Hotkey {
            action: match b.u8() % 3 {
                0 => HotkeyAction::Assign,
                1 => HotkeyAction::Recall,
                _ => HotkeyAction::Add,
            },
            group: b.u8() % 18,
        },
        12 => {
            let passenger = any_unit(game, b).map_or(UnitTag::from_raw(0), |s| tag(game, s));
            Command::Unload { passenger }
        }
        13 => Command::LiftOff {
            pos: point(game, b),
        },
        _ => match b.u8() % 20 {
            0 => Command::Stop { queued },
            1 => Command::CarrierStop,
            2 => Command::ReaverStop,
            3 => Command::ReturnCargo { queued },
            4 => Command::Cloak { queued },
            5 => Command::Decloak { queued },
            6 => Command::Unsiege { queued },
            7 => Command::Siege { queued },
            8 => Command::TrainFighter,
            9 => Command::UnloadAll { queued },
            10 => Command::MergeArchon,
            11 => Command::HoldPosition { queued },
            12 => Command::Burrow { queued },
            13 => Command::Unburrow { queued },
            14 => Command::CancelNuke,
            15 => Command::CancelResearch,
            16 => Command::CancelUpgrade,
            17 => Command::CancelAddon,
            18 => Command::Stim,
            _ => Command::MergeDarkArchon,
        },
    }
}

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
            let c = command(&game, p, &mut b);
            if std::env::var_os("FUZZ_SHOW").is_some() {
                eprintln!("frame {} player {p}: {c:?}", game.frame);
            }
            batch.push(PlayerCommand { player: p, command: c });
        }
    }
    let before: Vec<_> = base.game.inexact_reasons().collect();
    common::note_marks(&before, &game, &what, data);
});
