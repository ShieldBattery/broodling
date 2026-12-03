//! Generated scenarios (`docs/scenarios.md` 4): from a seed, a scenario of three stations far
//! enough apart to play independently. Each is a random draw of both players' units (every race,
//! spellcasters with energy, buildings with their add-ons, burrowed, cloaked and hallucinated
//! units, carriers of a hangar, damaged units), placed by the map or, in a share of stations,
//! made by a Create Unit with Properties trigger at its first run; an opening of loads into
//! transports, morphs, worker builds and a building's training; and a script of well-formed
//! commands either player's client could send, onto units of either player and including what
//! its interface would not offer for that unit. The real game plays it, a sparse capture is
//! compared with the engine, and a station that differs while the engine believes itself exact is
//! a finding (`tools/scenario-pilot.ps1`).
//!
//! The command vocabulary (`TARGETED_ORDERS`, `SIMPLE_COMMANDS`, and the type lists) is shared
//! with the `play_orders` fuzz target, which builds the same commands straight from its bytes.
//!
//! Seeds 1 to 600 are this file's (their results are recorded, so their text never changes);
//! seeds 601 to 1400 are round 3's (`round3`): terrain, workers on resources, a computer owner;
//! seeds from 1401 are round 4's (`round4`): triggers, other game types and shared control, and
//! from 2201 every kind of rounds 3 and 4, weighted toward triggers and computer owners; seeds
//! 3001 to 3920 are round 5's (`round5`): the computer side.

mod games;
mod round3;
mod round4;
mod round5;
mod sites;
mod starts;
mod trigger_set;
mod workers;

pub use round3::{Round, round};
pub use round4::{Round4, round4};
pub use round5::{Round5, round5};

use std::fmt::Write as _;

/// The scenario's last frame.
pub const END: u32 = 400;

/// splitmix64: small, fast and the same everywhere.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A value in `0..n`.
    pub fn below(&mut self, n: u32) -> u32 {
        (self.next_u64() % u64::from(n.max(1))) as u32
    }

    /// True `percent` times in a hundred.
    pub fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u32) as usize]
    }
}

/// What a unit type is, for the generator's choices.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ground,
    Air,
    /// Burrows (Burrow researched).
    Burrower,
    /// Has energy and spells.
    Caster,
    /// Carries a hangar.
    Hangar,
    Transport,
}

/// Units the generator places, by race: id and kind.
pub const UNITS: [&[(u16, Kind)]; 3] = [
    // Zerg.
    &[
        (0x25, Kind::Burrower),
        (0x26, Kind::Burrower),
        (0x27, Kind::Ground),
        (0x29, Kind::Burrower),
        (0x2a, Kind::Transport),
        (0x2b, Kind::Air),
        (0x2c, Kind::Air),
        (0x2d, Kind::Caster),
        (0x2e, Kind::Caster),
        (0x2f, Kind::Air),
        (0x32, Kind::Burrower),
        (0x3e, Kind::Air),
        (0x67, Kind::Burrower),
    ],
    // Terran.
    &[
        (0x00, Kind::Ground),
        (0x01, Kind::Caster),
        (0x02, Kind::Ground),
        (0x03, Kind::Ground),
        (0x05, Kind::Ground),
        (0x07, Kind::Ground),
        (0x08, Kind::Air),
        (0x09, Kind::Caster),
        (0x0b, Kind::Transport),
        (0x0c, Kind::Caster),
        (0x20, Kind::Ground),
        (0x22, Kind::Caster),
        (0x3a, Kind::Air),
    ],
    // Protoss.
    &[
        (0x3c, Kind::Caster),
        (0x3d, Kind::Ground),
        (0x3f, Kind::Caster),
        (0x40, Kind::Ground),
        (0x41, Kind::Ground),
        (0x42, Kind::Ground),
        (0x43, Kind::Caster),
        (0x44, Kind::Ground),
        (0x45, Kind::Transport),
        (0x46, Kind::Air),
        (0x47, Kind::Caster),
        (0x48, Kind::Hangar),
        (0x53, Kind::Hangar),
        (0x54, Kind::Air),
    ],
];

/// Buildings a station may hold, by race, each with the add-on placed linked to it (0 for none)
/// and the unit it trains in the opening (0xe4 for none).
pub const BUILDINGS: [&[(u16, u16, u16)]; 3] = [
    &[(0x83, 0, 0xe4)],
    &[
        (0x6a, 0x6b, 0x07),
        (0x71, 0x78, 0x05),
        (0x6f, 0, 0x00),
        (0x7d, 0, 0xe4),
    ],
    &[(0x9a, 0, 0x40), (0xa0, 0, 0x41)],
];

/// Orders a targeted order carries: the common ones and every spell. Any other order id is
/// drawn now and then too.
pub const TARGETED_ORDERS: &[u8] = &[
    0x0a, 0x06, 0x98, 0x0e, 0x31, 0x1b, 0x22, 0x71, 0x73, 0x77, 0x78, 0x79, 0x7a, 0x89, 0x8d, 0x8e,
    0x8f, 0x90, 0x91, 0x92, 0x93, 0x94, 0xb4, 0xb5, 0xb6, 0xb8, 0xb9, 0xba,
];

/// Commands of one id and a queued byte, or of one byte: id, whether a queued byte follows.
pub const SIMPLE_COMMANDS: &[(u8, bool)] = &[
    (0x1a, true),  // Stop
    (0x2b, true),  // Hold Position
    (0x2c, true),  // Burrow
    (0x2d, true),  // Unburrow
    (0x26, true),  // Siege
    (0x25, true),  // Unsiege
    (0x21, true),  // Cloak
    (0x22, true),  // Decloak
    (0x28, true),  // Unload All
    (0x1e, true),  // Return Cargo
    (0x36, false), // Stim
    (0x2a, false), // Merge Archon
    (0x5a, false), // Merge Dark Archon
    (0x1b, false), // Carrier Stop
    (0x1c, false), // Reaver Stop
    (0x27, false), // Train Fighter
    (0x18, false), // Cancel Construction
    (0x19, false), // Cancel Morph
    (0x31, false), // Cancel Research
    (0x33, false), // Cancel Upgrade
    (0x34, false), // Cancel Add-on
];

/// Types a Train, Unit Morph or Building Morph names.
pub const PRODUCED: &[u16] = &[
    0x00, 0x01, 0x07, 0x20, 0x22, 0x02, 0x05, 0x03, 0x25, 0x26, 0x29, 0x2a, 0x2b, 0x2c, 0x3e, 0x67,
    0x40, 0x41, 0x42, 0x43, 0x3d, 0x84, 0x85, 0x6b, 0x6c, 0x78,
];

const RACES: [&str; 3] = ["zerg", "terran", "protoss"];
const STATIONS: [i32; 3] = [230, 630, 1030];
const Y: i32 = 200;

struct Placed {
    name: String,
    id: u16,
    kind: Option<Kind>,
}

/// The scenario text for `seed`.
pub fn scenario(seed: u64) -> String {
    if let Some(kind) = round5(seed) {
        return round5::scenario(seed, kind);
    }
    if let Some(kind) = round4(seed) {
        return round4::scenario(seed, kind);
    }
    if let Some(kind) = round(seed) {
        return round3::scenario(seed, kind);
    }
    let mut r = Rng::new(seed);
    let races = [r.below(3) as usize, r.below(3) as usize];
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# Generated: seed {seed} (crates/broodling-scenario/src/generate.rs)."
    );
    out.push_str("map (2)Space Madness.scm\n");
    let _ = writeln!(out, "seed {}", seed & 0xffff_ffff);
    let _ = writeln!(out, "end {END}");
    for (p, &race) in races.iter().enumerate() {
        let _ = writeln!(out, "player {p} {}", RACES[race]);
    }
    for p in 0..2 {
        for t in (0..=32).filter(|&t| t != 26) {
            let _ = writeln!(out, "tech {p} {t:#04x}");
        }
    }
    let mut triggers =
        String::from("trigger all\nif 22\ndo 26 player=13 param=2000 unit=2 mod=7\n");
    let mut script: Vec<(u32, String)> = Vec::new();
    let mut props = 0u8;
    for (s, &cx) in STATIONS.iter().enumerate() {
        // A station of its own made by triggers, after the frame loop has started.
        let by_trigger = r.chance(25);
        let mut units: [Vec<Placed>; 2] = [Vec::new(), Vec::new()];
        for p in 0..2 {
            let side = Side {
                s,
                p,
                cx,
                race: races[p],
                by_trigger,
            };
            place_station(
                &mut r,
                &mut out,
                &mut triggers,
                &mut props,
                &mut units[p],
                &side,
            );
        }
        if !by_trigger {
            opening(&mut r, &units, &mut script, &mut |r| {
                (r.below(36) + 2, 1 + r.below(3))
            });
        }
        for _ in 0..6 + r.below(9) {
            let p = r.below(2) as usize;
            let f = 30 + r.below(END - 80);
            if let Some(lines) = command(&mut r, &units, p, (cx, Y), f) {
                script.extend(lines);
            }
        }
    }
    triggers.push_str("end\n");
    out.push_str(&triggers);
    script.sort_by_key(|c| c.0);
    for (_, line) in script {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Where a station side is and how its units are made.
struct Side {
    s: usize,
    p: usize,
    cx: i32,
    race: usize,
    by_trigger: bool,
}

fn place_station(
    r: &mut Rng,
    out: &mut String,
    triggers: &mut String,
    props: &mut u8,
    units: &mut Vec<Placed>,
    side: &Side,
) {
    let dir = if side.p == 0 { -1 } else { 1 };
    // Six ground slots a side, three columns by two rows, far enough apart to fit.
    let slots = [
        (45, 140),
        (100, 140),
        (155, 140),
        (45, 240),
        (100, 240),
        (155, 240),
    ];
    let n = 2 + r.below(4) as usize;
    for (k, &(dx, y)) in slots.iter().take(n).enumerate() {
        // A unit of the player's own race most of the time, of any race now and then.
        let race = if r.chance(80) {
            side.race
        } else {
            r.below(3) as usize
        };
        let &(id, kind) = r.pick(UNITS[race]);
        let name = format!("s{}p{}u{k}", side.s, side.p);
        let words = unit_words(r, id, kind);
        let (x, y) = (side.cx + dir * dx, y);
        if side.by_trigger && *props < 64 {
            // Create Unit with Properties at a location on the slot, at the first trigger run.
            *props += 1;
            let _ = writeln!(out, "props {}{words}", props);
            let loc = format!("{name}l");
            let _ = writeln!(
                out,
                "location {loc} {} {} {} {}",
                x - 16,
                y - 16,
                x + 16,
                y + 16
            );
            let _ = writeln!(
                triggers,
                "do 11 location={loc} player={} unit={id:#04x} param={} mod=1",
                side.p, props
            );
        } else {
            let _ = writeln!(out, "unit {name} {id:#04x} {} {x} {y}{words}", side.p);
            // Only a placed unit has a name a command can use: the trigger's are made later.
            units.push(Placed {
                name,
                id,
                kind: Some(kind),
            });
        }
    }
    if side.by_trigger || !r.chance(50) {
        return;
    }
    let &(id, addon, _) = r.pick(BUILDINGS[side.race]);
    let name = format!("s{}p{}b", side.s, side.p);
    // The add-on sits to its building's right, so a pair stands further left on either side.
    let bx = match (side.p, addon != 0) {
        (0, true) => side.cx - 150,
        (_, true) => side.cx + 50,
        _ => side.cx + dir * 120,
    };
    if addon != 0 {
        let _ = writeln!(
            out,
            "unit {name} {id:#04x} {} {bx} 320 link={name}a",
            side.p
        );
        let _ = writeln!(out, "unit {name}a {addon:#04x} {} {} 336", side.p, bx + 96);
    } else {
        let _ = writeln!(out, "unit {name} {id:#04x} {} {bx} 320", side.p);
    }
    units.push(Placed {
        name,
        id,
        kind: None,
    });
}

/// A placed unit's property words: energy, damage, shields, a hangar, and burrowed, cloaked or
/// hallucinated now and then.
fn unit_words(r: &mut Rng, id: u16, kind: Kind) -> String {
    let mut words = String::new();
    if kind == Kind::Caster || r.chance(10) {
        let _ = write!(words, " energy={}", 50 + r.below(151));
    }
    if r.chance(25) {
        let _ = write!(words, " hp={}", 10 + r.below(90));
    }
    if r.chance(15) {
        let _ = write!(words, " shields={}", r.below(100));
    }
    if kind == Kind::Hangar {
        let _ = write!(words, " hangar={}", 1 + r.below(8));
    }
    if kind == Kind::Burrower && r.chance(25) {
        words.push_str(" burrowed");
    } else if matches!(id, 0x01 | 0x08) && r.chance(25) {
        words.push_str(" cloaked");
    } else if r.chance(12) {
        words.push_str(" hallucinated");
    }
    words
}

/// The tile a worker's build in the opening names.
type BuildTile<'a> = &'a mut dyn FnMut(&mut Rng) -> (u32, u32);

/// The opening: loads into a transport, morphs, a worker's build (at a tile from `build`) and a
/// building's training, early enough to be under way when the script starts.
fn opening(
    r: &mut Rng,
    units: &[Vec<Placed>; 2],
    script: &mut Vec<(u32, String)>,
    build: BuildTile<'_>,
) {
    for (p, own) in units.iter().enumerate() {
        let mut f = 8 + r.below(10);
        for u in own {
            let name = &u.name;
            let line = match (u.kind, u.id) {
                (Some(Kind::Transport), _) => {
                    let cargo: Vec<&str> = own
                        .iter()
                        .filter(|o| {
                            matches!(o.kind, Some(Kind::Ground | Kind::Burrower | Kind::Caster))
                        })
                        .map(|o| o.name.as_str())
                        .take(4)
                        .collect();
                    if cargo.is_empty() || !r.chance(70) {
                        continue;
                    }
                    script.push((f, format!("at {f} {p} select {}", cargo.join(" "))));
                    format!("at {} {p} rightclick {name}", f + 1)
                }
                (_, 0x26) if r.chance(50) => {
                    script.push((f, format!("at {f} {p} select {name}")));
                    format!("at {} {p} raw 23 67 00", f + 1)
                }
                (_, 0x2b) if r.chance(50) => {
                    script.push((f, format!("at {f} {p} select {name}")));
                    format!("at {} {p} raw 23 {:02x} 00", f + 1, r.pick(&[0x2cu8, 0x3e]))
                }
                (_, worker @ (0x07 | 0x40 | 0x29)) if r.chance(60) => {
                    let (order, ty) = match worker {
                        0x07 => (0x1e, 0x6du8),
                        0x40 => (0x1f, 0x9c),
                        _ => (0x19, 0x83),
                    };
                    script.push((f, format!("at {f} {p} select {name}")));
                    let (tx, ty_tile) = build(r);
                    format!(
                        "at {} {p} raw 0c {order:02x} {:02x} 00 {:02x} 00 {ty:02x} 00",
                        f + 1,
                        tx,
                        ty_tile
                    )
                }
                (None, id) => {
                    let Some(&(_, _, train)) =
                        BUILDINGS.iter().flat_map(|b| b.iter()).find(|b| b.0 == id)
                    else {
                        continue;
                    };
                    if train == 0xe4 || !r.chance(70) {
                        continue;
                    }
                    script.push((f, format!("at {f} {p} select {name}")));
                    format!("at {} {p} raw 1f {train:02x} 00", f + 1)
                }
                _ => continue,
            };
            script.push((f + 1, line));
            f += 3;
        }
    }
}

/// A point near the station's centre `c`.
fn point(r: &mut Rng, c: (i32, i32)) -> String {
    format!(
        "{} {}",
        (c.0 - 170 + r.below(340) as i32).max(0),
        (c.1 - 160 + r.below(320) as i32).max(0)
    )
}

/// A selection of the player's units at `f`, then one command at `f + 1`, around the station's
/// centre `c`.
fn command(
    r: &mut Rng,
    units: &[Vec<Placed>; 2],
    p: usize,
    c: (i32, i32),
    f: u32,
) -> Option<Vec<(u32, String)>> {
    let own = &units[p];
    if own.is_empty() {
        return None;
    }
    let first = r.below(own.len() as u32) as usize;
    let count = 1 + r.below((own.len() - first) as u32) as usize;
    let names: Vec<&str> = own[first..first + count]
        .iter()
        .map(|u| u.name.as_str())
        .collect();
    let select = (f, format!("at {f} {p} select {}", names.join(" ")));
    // Targets: the other player's units most of the time, one's own now and then, or a point.
    let any = |r: &mut Rng| -> String {
        let side = if r.chance(65) { 1 - p } else { p };
        let list = &units[side];
        if list.is_empty() || r.chance(20) {
            point(r, c)
        } else {
            list[r.below(list.len() as u32) as usize].name.clone()
        }
    };
    let queued = |r: &mut Rng| if r.chance(30) { " queued" } else { "" };
    let g = f + 1;
    let what = match r.below(100) {
        0..=19 => format!("at {g} {p} rightclick {}{}", any(r), queued(r)),
        20..=59 => {
            let order = if r.chance(8) {
                r.below(0xbd) as u8
            } else {
                *r.pick(TARGETED_ORDERS)
            };
            format!("at {g} {p} order {order:#04x} {}{}", any(r), queued(r))
        }
        60..=77 => {
            let &(id, q) = r.pick(SIMPLE_COMMANDS);
            if q {
                format!("at {g} {p} raw {id:02x} {:02x}", u8::from(r.chance(30)))
            } else {
                format!("at {g} {p} raw {id:02x}")
            }
        }
        78..=85 => {
            let &t = r.pick(PRODUCED);
            let id = *r.pick(&[0x1fu8, 0x23, 0x35]);
            format!("at {g} {p} raw {id:02x} {:02x} {:02x}", t & 0xff, t >> 8)
        }
        86..=89 => {
            let id = *r.pick(&[0x30u8, 0x32]);
            format!("at {g} {p} raw {id:02x} {:02x}", r.below(0x3d))
        }
        90..=93 => format!("at {g} {p} raw 20 {:02x} 00", r.below(5)),
        94..=96 => {
            let (x, y) = (
                c.0 - 150 + r.below(300) as i32,
                c.1 - 140 + r.below(260) as i32,
            );
            let [x0, x1] = (x as u16).to_le_bytes();
            let [y0, y1] = (y as u16).to_le_bytes();
            format!("at {g} {p} raw 2f {x0:02x} {x1:02x} {y0:02x} {y1:02x}")
        }
        _ => format!("at {g} {p} raw 13 {:02x} {:02x}", r.below(3), r.below(10)),
    };
    Some(vec![select, (g, what)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::Scenario;

    /// Seeds 1 to 600 have recorded results, so their text must never change: FNV-1a over
    /// every one, taken before round 3 was added.
    #[test]
    fn recorded_seeds_keep_their_text() {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for seed in 1..=600 {
            for b in scenario(seed).bytes().chain([0]) {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        assert_eq!(h, 0x8a5d_efa5_59b9_d1da, "{h:#018x}");
    }

    /// Seeds 1 to 1400, rounds 1 to 3, are recorded too: FNV-1a over every one, taken before
    /// round 4 was added.
    #[test]
    fn round_3_seeds_keep_their_text() {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for seed in 1..=1400 {
            for b in scenario(seed).bytes().chain([0]) {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        assert_eq!(h, 0x7faf_848d_4aa1_99cd, "{h:#018x}");
    }

    #[test]
    fn generated_scenarios_parse_and_repeat() {
        for seed in 0..200 {
            let text = scenario(seed);
            assert_eq!(text, scenario(seed), "seed {seed} repeats");
            if let Err(e) = Scenario::parse(&text) {
                panic!("seed {seed}: {e}\n{text}");
            }
        }
    }
}
