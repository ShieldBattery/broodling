//! Round 5's Use Map Settings games with computer towns at a round 3 map's start locations
//! (`super::super::starts`), each start's minerals and geyser placed as the map places them.
//!
//! - **Relations** (seeds 3241 to 3400): two to four computers, each with a town at a start and
//!   its race's melee script (Expansion Custom Level) started by its own trigger, which also sets
//!   its alliance status toward the others half the time each: enemy, allied or allied victory,
//!   so a pair can be one-way. A third of the seeds change a pair mid-game, by a timed trigger or
//!   by the Enmy and Ally scripts at the other's town. The human slot holds one Overlord and
//!   gives no commands.
//! - **Towns** (3401 to 3560): a computer runs a campaign town script at a location on a start,
//!   with its race's town there half the time, its resources set, and units of its own and of the
//!   human's within 120 to 300 px; the human's are ordered about the town.
//!
//! Both end at 3000, dumped every 10 frames to 100 and then every 250.

use super::super::sites::{MAPS as SITES, Point};
use super::super::starts::{LARVA_OFFSET, MAPS, Start, WORKER_OFFSETS};
use super::{Round5, campaign_scripts, frames, header, melee_script, script_race};
use crate::generate::{Placed, RACES, Rng, UNITS, command, unit_words};
use std::fmt::Write as _;

const END: u32 = 3000;
/// By race: the worker and the main building.
const WORKER: [u16; 3] = [0x29, 0x07, 0x40];
const MAIN: [u16; 3] = [0x83, 0x6a, 0x9a];

/// The scenario being written: its text, triggers, script and map size.
struct Doc {
    out: String,
    triggers: String,
    script: Vec<(u32, String)>,
    width: i32,
    height: i32,
}

impl Doc {
    fn finish(mut self) -> String {
        self.out.push_str(&self.triggers);
        self.script.sort_by_key(|c| c.0);
        for (_, line) in self.script {
            self.out.push_str(&line);
            self.out.push('\n');
        }
        self.out
    }

    /// A point kept 64 px inside the map.
    fn inside(&self, (x, y): Point) -> Point {
        (x.clamp(64, self.width - 64), y.clamp(64, self.height - 64))
    }

    /// A location of half-size `h` around `c`, kept on the map.
    fn location(&mut self, name: &str, c: Point, h: i32) {
        let _ = writeln!(
            self.out,
            "location {name} {} {} {} {}",
            (c.0 - h).max(0),
            (c.1 - h).max(0),
            (c.0 + h).min(self.width - 1),
            (c.1 + h).min(self.height - 1)
        );
    }

    /// The start's minerals and geyser, for player 11.
    fn resources(&mut self, tag: &str, start: &Start) {
        for (i, &(id, (mx, my))) in start.minerals.iter().enumerate() {
            let _ = writeln!(
                self.out,
                "unit {tag}r{i} {id:#04x} 11 {mx} {my} resources=1500"
            );
        }
        let (gx, gy) = start.geyser;
        let _ = writeln!(self.out, "unit {tag}g 0xbc 11 {gx} {gy} resources=5000");
    }

    /// A race's town at the start for player `p`: the main building, four workers where a start
    /// puts them, and for Zerg an Overlord and a larva.
    fn town(&mut self, p: usize, race: usize, start: &Start) {
        let (x, y) = start.at;
        let _ = writeln!(self.out, "unit t{p}m {:#04x} {p} {x} {y}", MAIN[race]);
        for (k, (dx, dy)) in WORKER_OFFSETS[race].iter().enumerate() {
            let _ = writeln!(
                self.out,
                "unit t{p}w{k} {:#04x} {p} {} {}",
                WORKER[race],
                x + dx,
                y + dy
            );
        }
        if race == 0 {
            let _ = writeln!(self.out, "unit t{p}o 0x2a {p} {x} {y}");
            let (lx, ly) = (x + LARVA_OFFSET.0, y + LARVA_OFFSET.1);
            let _ = writeln!(self.out, "unit t{p}l 0x23 {p} {lx} {ly}");
        }
    }
}

/// The scenario text for a relations or towns seed.
pub(super) fn scenario(seed: u64, kind: Round5) -> String {
    let mut r = Rng::new(seed);
    let m = r.below(MAPS.len() as u32) as usize;
    let mut out = String::new();
    header(&mut out, seed, "bases.rs", kind, MAPS[m].file, END);
    out.push_str(&frames(END, true, 250));
    let mut d = Doc {
        out,
        triggers: String::new(),
        script: Vec::new(),
        width: SITES[m].width,
        height: SITES[m].height,
    };
    // The starts in a random order.
    let mut starts: Vec<&Start> = MAPS[m].starts.iter().collect();
    for i in (1..starts.len()).rev() {
        starts.swap(i, r.below(i as u32 + 1) as usize);
    }
    if kind == Round5::Relations {
        relations(&mut r, &mut d, &starts);
    } else {
        town_script(&mut r, &mut d, starts[0]);
    }
    d.finish()
}

/// Two to four computers at the starts, the human an Overlord in a corner.
fn relations(r: &mut Rng, d: &mut Doc, starts: &[&Start]) {
    let n = 2 + r.below(starts.len().min(4) as u32 - 1) as usize;
    let races: Vec<usize> = (0..n).map(|_| r.below(3) as usize).collect();
    let _ = writeln!(d.out, "player 0 {}", RACES[r.below(3) as usize]);
    for (i, &race) in races.iter().enumerate() {
        let _ = writeln!(d.out, "player {} {} computer", i + 1, RACES[race]);
    }
    let _ = writeln!(d.out, "unit h0 0x2a 0 96 96");
    for (i, &race) in races.iter().enumerate() {
        let p = i + 1;
        d.resources(&format!("s{p}"), starts[i]);
        d.town(p, race, starts[i]);
        d.location(&format!("b{p}"), starts[i].at, 160);
    }
    let _ = writeln!(
        d.triggers,
        "trigger all\nif 22\ndo 26 player=13 param={} unit=2 mod=7\nend",
        *r.pick(&[50u32, 400, 1000, 3000])
    );
    for (i, &race) in races.iter().enumerate() {
        let p = i + 1;
        let _ = writeln!(d.triggers, "trigger {p}\nif 22");
        let _ = writeln!(d.triggers, "do 15 param={:#010x}", melee_script(race));
        for q in (1..=n).filter(|&q| q != p) {
            if r.chance(50) {
                let _ = writeln!(d.triggers, "do 57 player={q} unit={}", r.below(3));
            }
        }
        d.triggers.push_str("end\n");
    }
    if r.chance(33) {
        let a = 1 + r.below(n as u32) as usize;
        let b = 1 + (a + r.below(n as u32 - 1) as usize) % n;
        let secs = 30 + r.below(121);
        let _ = writeln!(d.triggers, "trigger {a}\nif 12 cmp=0 amount={secs}");
        if r.chance(50) {
            let _ = writeln!(d.triggers, "do 57 player={b} unit={}", r.below(3));
        } else {
            let id = u32::from_le_bytes(*r.pick(&[*b"Enmy", *b"Ally"]));
            let _ = writeln!(d.triggers, "do 16 location=b{b} param={id:#010x}");
        }
        d.triggers.push_str("end\n");
    }
}

/// A computer's campaign town script at a location on `start`, its town there half the time, and
/// units of both sides around; the human's are ordered about.
fn town_script(r: &mut Rng, d: &mut Doc, start: &Start) {
    let ids = campaign_scripts();
    let id = ids[r.below(ids.len() as u32) as usize];
    let race = script_race(id);
    let human = r.below(3) as usize;
    let _ = writeln!(d.out, "player 0 {}", RACES[human]);
    let _ = writeln!(d.out, "player 1 {} computer", RACES[race]);
    d.resources("s1", start);
    if r.chance(50) {
        d.town(1, race, start);
    }
    d.location("town", start.at, 128 + 32 * r.below(5) as i32);
    let mut units: [Vec<Placed>; 2] = [Vec::new(), Vec::new()];
    for (p, unit_race) in [(0, human), (1, race)] {
        for k in 0..2 + r.below(5) {
            let &(id, kind) = r.pick(UNITS[unit_race]);
            // A point in the square ring 120 to 300 px out from the start.
            let (dx, dy) = loop {
                let (dx, dy) = (r.below(601) as i32 - 300, r.below(601) as i32 - 300);
                if dx.abs().max(dy.abs()) >= 120 {
                    break (dx, dy);
                }
            };
            let at = d.inside((start.at.0 + dx, start.at.1 + dy));
            let name = format!("a{p}u{k}");
            let words = unit_words(r, id, kind);
            let _ = writeln!(d.out, "unit {name} {id:#04x} {p} {} {}{words}", at.0, at.1);
            units[p].push(Placed {
                name,
                id,
                kind: Some(kind),
            });
        }
    }
    let _ = writeln!(
        d.triggers,
        "trigger 1\nif 22\ndo 26 player=1 param={} unit=2 mod=7\ndo 16 location=town param={id:#010x}\nend",
        r.below(5001)
    );
    for i in 0..4 + r.below(5) {
        let f = if i % 3 == 0 {
            151 + r.below(END - 171)
        } else {
            30 + r.below(END - 50)
        };
        if let Some(lines) = command(r, &units, 0, start.at, f) {
            d.script.extend(lines);
        }
    }
}
