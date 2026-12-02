//! Generated scenarios (`docs/scenarios.md` 4): from a seed, a scenario of three stations far
//! enough apart to play independently, each a random draw of both players' units (every race,
//! spellcasters with energy, buildings, burrowed, cloaked and hallucinated units, carriers of
//! a hangar, damaged units) and a short script of well-formed commands either player's client
//! could send, including ones its interface would not offer for that unit. The real game plays
//! it, a sparse capture is compared with the engine, and a station that differs while the engine
//! believes itself exact is a finding (`tools/scenario-pilot.ps1`).
//!
//! The command vocabulary (`TARGETED_ORDERS`, `SIMPLE_COMMANDS`, and the type lists) is shared
//! with the `play_orders` fuzz target, which builds the same commands straight from its bytes.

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

/// Buildings a station may hold, by race: one that trains, one that fights or holds units.
pub const BUILDINGS: [&[u16]; 3] = [&[0x83, 0x83], &[0x6a, 0x6f, 0x71, 0x7d], &[0x9a, 0xa0]];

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
const STATIONS: [i32; 3] = [180, 600, 1020];
const Y: i32 = 200;

struct Placed {
    name: String,
}

/// The scenario text for `seed`.
pub fn scenario(seed: u64) -> String {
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
    out.push_str("trigger all\nif 22\ndo 26 player=13 param=2000 unit=2 mod=7\nend\n");
    let mut script: Vec<(u32, String)> = Vec::new();
    for (s, &cx) in STATIONS.iter().enumerate() {
        let mut units: [Vec<Placed>; 2] = [Vec::new(), Vec::new()];
        for p in 0..2 {
            place_station(&mut r, &mut out, &mut units[p], s, p, cx, races[p]);
        }
        for _ in 0..4 + r.below(5) {
            let p = r.below(2) as usize;
            let f = 8 + r.below(END - 60);
            if let Some(lines) = command(&mut r, &units, p, cx, f) {
                script.extend(lines);
            }
        }
    }
    script.sort_by_key(|c| c.0);
    for (_, line) in script {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn place_station(
    r: &mut Rng,
    out: &mut String,
    units: &mut Vec<Placed>,
    s: usize,
    p: usize,
    cx: i32,
    race: usize,
) {
    let side = if p == 0 { -1 } else { 1 };
    // Four ground slots a side, two columns by two rows, far enough apart to fit.
    let slots = [(50, 150), (110, 150), (50, 250), (110, 250)];
    let n = 1 + r.below(3) as usize;
    for (k, &(dx, y)) in slots.iter().take(n).enumerate() {
        // A unit of the player's own race most of the time, of any race now and then.
        let race = if r.chance(80) {
            race
        } else {
            r.below(3) as usize
        };
        let &(id, kind) = r.pick(UNITS[race]);
        let name = format!("s{s}p{p}u{k}");
        let mut line = format!("unit {name} {id:#04x} {p} {} {y}", cx + side * dx);
        if kind == Kind::Caster || r.chance(10) {
            let _ = write!(line, " energy={}", 50 + r.below(151));
        }
        if r.chance(20) {
            let _ = write!(line, " hp={}", 20 + r.below(80));
        }
        if kind == Kind::Hangar {
            let _ = write!(line, " hangar={}", 1 + r.below(8));
        }
        if kind == Kind::Burrower && r.chance(20) {
            line.push_str(" burrowed");
        } else if matches!(id, 0x01 | 0x08) && r.chance(20) {
            line.push_str(" cloaked");
        } else if r.chance(8) {
            line.push_str(" hallucinated");
        }
        out.push_str(&line);
        out.push('\n');
        units.push(Placed { name });
    }
    if r.chance(35) {
        let &id = r.pick(BUILDINGS[race]);
        let name = format!("s{s}p{p}b");
        let _ = writeln!(out, "unit {name} {id:#04x} {p} {} 330", cx + side * 100);
        units.push(Placed { name });
    }
}

/// A point near the station.
fn point(r: &mut Rng, cx: i32) -> String {
    format!(
        "{} {}",
        (cx - 170 + r.below(340) as i32).max(0),
        (Y - 160 + r.below(320) as i32).max(0)
    )
}

/// A selection of the player's units at `f`, then one command at `f + 1`.
fn command(
    r: &mut Rng,
    units: &[Vec<Placed>; 2],
    p: usize,
    cx: i32,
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
    let any = |r: &mut Rng| -> String {
        let side = r.below(2) as usize;
        let list = &units[side];
        if list.is_empty() || r.chance(30) {
            point(r, cx)
        } else {
            list[r.below(list.len() as u32) as usize].name.clone()
        }
    };
    let queued = |r: &mut Rng| if r.chance(15) { " queued" } else { "" };
    let g = f + 1;
    let what = match r.below(100) {
        0..=24 => format!("at {g} {p} rightclick {}{}", any(r), queued(r)),
        25..=54 => {
            let order = if r.chance(8) {
                r.below(0xbd) as u8
            } else {
                *r.pick(TARGETED_ORDERS)
            };
            format!("at {g} {p} order {order:#04x} {}{}", any(r), queued(r))
        }
        55..=74 => {
            let &(id, q) = r.pick(SIMPLE_COMMANDS);
            if q {
                format!("at {g} {p} raw {id:02x} {:02x}", u8::from(r.chance(15)))
            } else {
                format!("at {g} {p} raw {id:02x}")
            }
        }
        75..=84 => {
            let &t = r.pick(PRODUCED);
            let id = *r.pick(&[0x1fu8, 0x23, 0x35]);
            format!("at {g} {p} raw {id:02x} {:02x} {:02x}", t & 0xff, t >> 8)
        }
        85..=89 => {
            let id = *r.pick(&[0x30u8, 0x32]);
            format!("at {g} {p} raw {id:02x} {:02x}", r.below(0x3d))
        }
        90..=93 => format!("at {g} {p} raw 20 {:02x} 00", r.below(5)),
        94..=96 => {
            let (x, y) = (cx - 150 + r.below(300) as i32, 60 + r.below(260) as i32);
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
