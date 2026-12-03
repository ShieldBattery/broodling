//! Round 3's workers on resources (seeds 1001 to 1200): three bases, each one player's main
//! building (`super::BUILDINGS`' first: Hatchery, Command Center, Nexus) with two to four
//! mineral fields of player 11 above it, its gas building to one side and four to eight
//! workers, sent onto the minerals and the gas in the opening. The other player's units wait
//! below most of the time. Then the script interrupts the work: workers attacked, Return Cargo,
//! Stop, a worker loaded into a transport while it may be carrying, the gas building or the
//! main building (placed damaged for it) killed mid-harvest, and the per-station script of
//! `super::command`. These scenarios end at frame 700.
//!
//! A gas building is placed as the map places one: alone, where its geyser would be, holding
//! the geyser's resources (`resources=`). It is created complete, and turns back into a Vespene
//! Geyser when it dies.

use super::round3::{Gen, Round, pick_unit, placed};
use super::sites::{MAPS, Point};
use super::{BUILDINGS, Kind, Placed, Rng, unit_words};
use std::fmt::Write as _;

/// The last frame of a workers scenario.
const END: u32 = 700;

/// By race: the worker, the gas building and the transport.
const WORKER: [u16; 3] = [0x29, 0x07, 0x40];
const GAS: [u16; 3] = [0x95, 0x6e, 0x9d];
const TRANSPORT: [u16; 3] = [0x2a, 0x0b, 0x45];

/// The scenario text for a workers seed.
pub(super) fn scenario(seed: u64) -> String {
    let mut r = Rng::new(seed);
    let map = &MAPS[r.below(MAPS.len() as u32) as usize];
    let races = [r.below(3) as usize, r.below(3) as usize];
    let mut g = Gen::new(seed, Round::Workers, map, END, races);
    // Ventral Sacs, so an Overlord carries.
    for (p, &race) in races.iter().enumerate() {
        if race == 0 {
            let _ = writeln!(g.out, "upgrade {p} 0x18 1");
        }
    }
    let mut bases: Vec<Point> = map.bases.to_vec();
    for s in 0..3 {
        let origin = bases.swap_remove(r.below(bases.len() as u32) as usize);
        base(&mut r, &mut g, s, origin);
    }
    g.finish()
}

/// A base at `origin`, the middle of its mineral line. Its footprint, from (x - 224, y - 16) to
/// (x + 224, y + 368), is walkable (`super::sites`): minerals in a row at y, workers 64 px
/// below, the main building's centre 160 px below and the gas building beside it, the other
/// player's units 352 px below.
fn base(r: &mut Rng, g: &mut Gen, s: usize, (bx, by): Point) {
    let p = r.below(2) as usize;
    let o = 1 - p;
    let race = g.races[p];
    let mut units: [Vec<Placed>; 2] = [Vec::new(), Vec::new()];
    let enemies = r.chance(80);
    let kill_gas = enemies && r.chance(35);
    let kill_main = enemies && r.chance(25);
    let damaged = |r: &mut Rng, kill: bool| {
        if kill {
            format!(" hp={}", 3 + r.below(8))
        } else {
            String::new()
        }
    };

    let workers: Vec<String> = (0..4 + r.below(5))
        .map(|k| format!("s{s}p{p}w{k}"))
        .collect();
    for (k, name) in workers.iter().enumerate() {
        let x = bx - 112 + 32 * k as i32;
        let _ = writeln!(
            g.out,
            "unit {name} {:#04x} {p} {x} {}",
            WORKER[race],
            by + 64
        );
        units[p].push(Placed {
            name: name.clone(),
            id: WORKER[race],
            kind: Some(Kind::Ground),
        });
    }
    let n = 2 + r.below(3);
    let first = r.below(5 - n) as i32;
    let minerals: Vec<String> = (0..n).map(|i| format!("s{s}r{i}")).collect();
    for (i, name) in minerals.iter().enumerate() {
        let id = 0xb0 + r.below(3);
        // A few trips' worth now and then, so a field runs out.
        let amount = if r.chance(20) {
            8 * (1 + r.below(6))
        } else {
            1500
        };
        let x = bx - 96 + 64 * (first + i as i32);
        let _ = writeln!(
            g.out,
            "unit {name} {id:#04x} 11 {x} {by} resources={amount}"
        );
    }
    let (main, _, train) = BUILDINGS[race][0];
    let main_name = format!("s{s}p{p}m");
    let hp = damaged(r, kill_main);
    let _ = writeln!(
        g.out,
        "unit {main_name} {main:#04x} {p} {bx} {}{hp}",
        by + 160
    );
    let side = if r.chance(50) { 1 } else { -1 };
    let gas_name = format!("s{s}p{p}g");
    let amount = if r.chance(20) {
        8 * (1 + r.below(6))
    } else {
        5000
    };
    let hp = damaged(r, kill_gas);
    let _ = writeln!(
        g.out,
        "unit {gas_name} {:#04x} {p} {} {} resources={amount}{hp}",
        GAS[race],
        bx + side * 160,
        by + 144
    );
    let transport = r.chance(50).then(|| {
        let name = format!("s{s}p{p}t");
        let (id, x) = (TRANSPORT[race], bx - side * 192);
        let _ = writeln!(g.out, "unit {name} {id:#04x} {p} {x} {}", by + 64);
        units[p].push(Placed {
            name: name.clone(),
            id,
            kind: Some(Kind::Transport),
        });
        name
    });
    for (name, id) in [(&main_name, main), (&gas_name, GAS[race])] {
        units[p].push(Placed {
            name: name.clone(),
            id,
            kind: None,
        });
    }
    if enemies {
        for k in 0..2 + r.below(3) {
            let (id, kind) = pick_unit(r, g.races[o], false);
            let words = unit_words(r, id, kind);
            let at = (bx - 96 + 64 * k as i32, by + 352);
            let unit = placed(format!("s{s}p{o}u{k}"), id);
            g.place(&mut units, o, unit, at, &words, false);
        }
    }

    // The opening: each worker sent to the gas (the first few) or a mineral field, alone or with
    // a neighbour or two; the main building trains a worker.
    let gas_n = (r.below(4) as usize).min(workers.len());
    let mut f = 8;
    let mut k = 0;
    while k < workers.len() {
        let (take, target) = if k >= gas_n && k + 1 < workers.len() && r.chance(25) {
            let m = (2 + r.below(2) as usize).min(workers.len() - k);
            (m, r.pick(&minerals).clone())
        } else if k < gas_n {
            (1, gas_name.clone())
        } else {
            (1, minerals[(k - gas_n) % minerals.len()].clone())
        };
        let group = workers[k..k + take].join(" ");
        g.script.push((f, format!("at {f} {p} select {group}")));
        g.script
            .push((f + 1, format!("at {} {p} rightclick {target}", f + 1)));
        k += take;
        f += 2;
    }
    if train != 0xe4 && r.chance(60) {
        g.script.push((f, format!("at {f} {p} select {main_name}")));
        g.script
            .push((f + 1, format!("at {} {p} raw 1f {train:02x} 00", f + 1)));
    }

    // The interruptions, most after frame 150.
    let attackers: Vec<String> = units[o].iter().map(|u| u.name.clone()).collect();
    let at = |g: &mut Gen, f: u32, player: usize, select: &str, what: String| {
        g.script
            .push((f, format!("at {f} {player} select {select}")));
        g.script
            .push((f + 1, format!("at {} {player} {what}", f + 1)));
    };
    for _ in 0..3 + r.below(4) {
        let f = if r.chance(75) {
            g.late(r)
        } else {
            60 + r.below(91)
        };
        let first = r.below(workers.len() as u32) as usize;
        let few = workers[first..(first + 1 + r.below(3) as usize).min(workers.len())].join(" ");
        let one = r.pick(&workers).clone();
        match r.below(8) {
            0 | 1 if !attackers.is_empty() => {
                let verb = if r.chance(60) {
                    "order 0x0a"
                } else {
                    "rightclick"
                };
                at(g, f, o, &attackers.join(" "), format!("{verb} {one}"));
            }
            2 => at(
                g,
                f,
                p,
                &few,
                format!("raw 1e {:02x}", u8::from(r.chance(30))),
            ),
            3 => at(g, f, p, &few, "raw 1a 00".into()),
            4 if transport.is_some() => {
                let t = transport.as_deref().unwrap_or_default();
                at(g, f, p, &one, format!("rightclick {t}"));
            }
            5 => {
                let target = if r.chance(30) {
                    gas_name.clone()
                } else {
                    r.pick(&minerals).clone()
                };
                at(g, f, p, &few, format!("rightclick {target}"));
            }
            6 => {
                let (x, y) = (
                    bx - 150 + r.below(300) as i32,
                    by + 200 + r.below(120) as i32,
                );
                at(g, f, p, &few, format!("rightclick {x} {y}"));
            }
            _ => at(g, f, p, &few, "raw 2b 00".into()),
        }
    }
    for (kill, target) in [(kill_gas, &gas_name), (kill_main, &main_name)] {
        if kill {
            let f = 100 + r.below(g.end - 400);
            at(
                g,
                f,
                o,
                &attackers.join(" "),
                format!("order 0x0a {target}"),
            );
        }
    }
    let n = 4 + r.below(6);
    g.script(r, &units, (bx, by + 160), n);
}
