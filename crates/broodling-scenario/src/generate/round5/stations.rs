//! Round 5's kinds on round 3's terrain stations (`super::super::round3`), player 1 a computer
//! in give and pressure:
//!
//! - **Give** (seeds 3561 to 3680): the stations' units, idle, mid-order, loaded, burrowed and
//!   training as round 3 sets them going, then given at 6 to 30 game seconds by Give Units over
//!   a station: the human's to the computer three times in four, else the computer's to the
//!   human. Half the computers run their race's melee script from the start. Ends at 1500.
//! - **Pressure** (3681 to 3880): each station also holds two of the computer's units of each
//!   other race and one spellcaster of each race for the human, who casts every spell at the
//!   computer's units after frame 150. Ends at 1000.
//! - **Passive** (3881 to 3920): player 1 human or computer; a neutral or rescuable slot with one
//!   to three units at each station's middle, and a squad of the human's sent to them and ordered
//!   to attack them; half the neutral players make themselves player 0's enemy at the start, the
//!   only way a neutral unit's order acts. Ends at 1500.
//!
//! Dumps every 10 frames to 100, then every 100.

use super::super::round3::{Gen, Header, stations, terrain_station};
use super::super::sites::{MAPS, Point};
use super::{Round5, frames, melee_script};
use crate::generate::{Kind, RACES, Rng, TARGETED_ORDERS, UNITS};
use std::fmt::Write as _;

/// The spells among the targeted orders: every order of `TARGETED_ORDERS` past the common ones.
const SPELLS: &[u8] = TARGETED_ORDERS.split_at(7).1;

/// The scenario text for a give, pressure or passive seed.
pub(super) fn scenario(seed: u64, kind: Round5) -> String {
    let mut r = Rng::new(seed);
    let map = &MAPS[r.below(MAPS.len() as u32) as usize];
    let races = [r.below(3) as usize, r.below(3) as usize];
    let computer = kind != Round5::Passive || r.chance(50);
    let end = if kind == Round5::Pressure { 1000 } else { 1500 };
    let header = Header {
        source: "round5/stations.rs",
        kind: kind.name(),
        computer,
        force: 1,
    };
    let mut g = Gen::open(seed, &header, map, end, races);
    g.out.push_str(&frames(end, true, 100));
    g.upgrades(&mut r);
    let mut mids = Vec::new();
    for (s, (station, site)) in stations(&mut r, map).into_iter().enumerate() {
        let before = g.placed.len();
        terrain_station(&mut r, &mut g, s, station, site);
        mids.push(site.mid);
        match kind {
            Round5::Give => give(&mut r, &mut g, s, site.mid),
            Round5::Pressure => pressure(&mut r, &mut g, s, before),
            _ => {}
        }
    }
    if kind == Round5::Passive {
        passive(&mut r, &mut g, &mids);
    } else if kind == Round5::Give && r.chance(50) {
        let _ = writeln!(
            g.more_triggers,
            "trigger 1\nif 22\ndo 15 param={:#010x}\nend",
            melee_script(races[1])
        );
    }
    g.finish()
}

/// Seven stations in ten give their units, over a location on the station, at 6 to 30 game
/// seconds: any unit, men, buildings or a placed type, all of them or one to three.
fn give(r: &mut Rng, g: &mut Gen, s: usize, mid: Point) {
    if !r.chance(70) {
        return;
    }
    let (w, h) = (g.width, g.height);
    let (l, t) = ((mid.0 - 224).max(0), (mid.1 - 224).max(0));
    let (rt, b) = ((mid.0 + 224).min(w - 1), (mid.1 + 224).min(h - 1));
    let _ = writeln!(g.out, "location gz{s} {l} {t} {rt} {b}");
    let (from, to) = if r.chance(75) { (0, 1) } else { (1, 0) };
    let unit = match r.below(4) {
        0 => 229,
        1 => 230,
        2 => 231,
        _ => g.placed[r.below(g.placed.len() as u32) as usize].1,
    };
    let count = *r.pick(&[0u32, 0, 1, 3]);
    let _ = writeln!(
        g.more_triggers,
        "trigger {from}\nif 12 cmp=0 amount={}\ndo 48 location=gz{s} player={from} unit={unit:#04x} mod={count} param={to}\nend",
        6 + r.below(25)
    );
}

/// The station's extra units: two of the computer's of each race other than its own, by one of
/// its units, and a spellcaster of each race for the human by one of the human's, each caster
/// casting twice after frame 150 at the computer's extras.
fn pressure(r: &mut Rng, g: &mut Gen, s: usize, before: usize) {
    let station: Vec<(usize, u16, Point)> = g.placed[before..].to_vec();
    let near = |p: usize| station.iter().find(|u| u.0 == p).map(|u| u.2);
    let (Some(cpu), Some(human)) = (near(1), near(0)) else {
        return;
    };
    let mut targets = Vec::new();
    for race in (0..3).filter(|&race| race != g.races[1]) {
        for k in 0..2 {
            let &(id, _) = r.pick(UNITS[race]);
            let at = g.inside((
                cpu.0 - 48 + r.below(97) as i32,
                cpu.1 - 48 + r.below(97) as i32,
            ));
            let name = format!("q{s}c{race}{k}");
            let _ = writeln!(g.out, "unit {name} {id:#04x} 1 {} {}", at.0, at.1);
            g.placed.push((1, id, at));
            targets.push(name);
        }
    }
    for (race, units) in UNITS.iter().enumerate() {
        let casters: Vec<u16> = units
            .iter()
            .filter(|u| u.1 == Kind::Caster)
            .map(|u| u.0)
            .collect();
        let id = *r.pick(&casters);
        let at = g.inside((
            human.0 - 48 + r.below(97) as i32,
            human.1 - 48 + r.below(97) as i32,
        ));
        let name = format!("q{s}h{race}");
        let _ = writeln!(
            g.out,
            "unit {name} {id:#04x} 0 {} {} energy=100",
            at.0, at.1
        );
        g.placed.push((0, id, at));
        for _ in 0..2 {
            let f = g.late(r);
            let target = r.pick(&targets).clone();
            let spell = *r.pick(SPELLS);
            g.script.push((f, format!("at {f} 0 select {name}")));
            g.script
                .push((f + 1, format!("at {} 0 order {spell:#04x} {target}", f + 1)));
        }
    }
}

/// A neutral or rescuable slot (player 2) with one to three units at each station's middle, and
/// a squad of three of the human's by each, sent to them by right click and ordered to attack
/// them after frame 150.
fn passive(r: &mut Rng, g: &mut Gen, mids: &[Point]) {
    let kind = if r.chance(50) { "neutral" } else { "rescuable" };
    let _ = writeln!(g.out, "player 2 {} {kind}", RACES[r.below(3) as usize]);
    if kind == "neutral" && r.chance(50) {
        g.more_triggers
            .push_str("trigger 2\nif 22\ndo 57 player=0 unit=0\nend\n");
    }
    for (s, &mid) in mids.iter().enumerate() {
        let mut theirs = Vec::new();
        for k in 0..1 + r.below(3) {
            let race = r.below(3) as usize;
            let &(id, _) = r.pick(UNITS[race]);
            let at = g.inside((
                mid.0 - 32 + r.below(65) as i32,
                mid.1 - 32 + r.below(65) as i32,
            ));
            let name = format!("n{s}u{k}");
            let _ = writeln!(g.out, "unit {name} {id:#04x} 2 {} {}", at.0, at.1);
            g.placed.push((2, id, at));
            theirs.push(name);
        }
        let mut squad = Vec::new();
        for k in 0..3 {
            let &(id, _) = r.pick(UNITS[g.races[0]]);
            let at = g.inside((mid.0 + 160 + 32 * k, mid.1 + 96));
            let name = format!("n{s}h{k}");
            let _ = writeln!(g.out, "unit {name} {id:#04x} 0 {} {}", at.0, at.1);
            g.placed.push((0, id, at));
            squad.push(name);
        }
        let all = squad.join(" ");
        let f = 30 + r.below(100);
        g.script.push((f, format!("at {f} 0 select {all}")));
        let target = r.pick(&theirs).clone();
        g.script
            .push((f + 1, format!("at {} 0 rightclick {target}", f + 1)));
        let f = g.late(r);
        g.script.push((f, format!("at {f} 0 select {all}")));
        let target = r.pick(&theirs).clone();
        g.script
            .push((f + 1, format!("at {} 0 order 0x0a {target}", f + 1)));
    }
}
