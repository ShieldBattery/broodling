//! Round 4's triggers (seeds 1401 to 1880): round 3's terrain stations (`super::round3`), their
//! per-station scripts and upgrades, ending at 700, under a generated Use Map Settings trigger
//! set of 4 to 10 triggers over 4 to 8 locations.
//!
//! Locations sit on placed units, over stations and over each other's corners. Each trigger has
//! 1 to 3 conditions (Always, Bring, Command, Deaths, Kills, Accumulate, Elapsed Time, Switch,
//! Countdown Timer, Score, Opponents; at least, at most and exactly) and 1 to 5 actions: units
//! created (with properties too), killed, removed, moved, given and ordered; their hit points,
//! shields, energy, resources and hangars changed; deaths, resources, switches, the countdown,
//! scores and alliances set; doodad states and invincibility; waits and Preserve Trigger. The
//! players in fields are 0, 1, Current Player, All Players and the two forces; the owners 0, 1,
//! all, a force, and now and then Current Player, which runs for no one. Player 1 is in force 2
//! half the time.
//!
//! One seed in six makes player 1 a computer: only then may a trigger run an AI script, and its
//! first trigger, player 1's, does. Victory, Defeat and Draw end only a trigger that also tests
//! Elapsed Time for 23 game seconds or more (16 frames each, so frame 368 or later), so that no
//! game is decided before frame 350. Every field stays in the trigger tables' ranges (the
//! `trigger_tables` test).
//!
//! From seed 2201 (`super::round4`'s extension) player 1 is a computer one seed in two; any
//! trigger may run an AI script, a computer's any stock script and mostly at a location, anyone
//! else's mostly one a player of any type may run (`UNGATED`); each force has its flags half the
//! time; and one seed in ten adds a neutral or rescuable slot with a few units.

use super::round3::{Gen, Header, kind_of, stations, terrain_station};
use super::round4::EXTENSION;
use super::sites::{MAPS, Point};
use super::{Kind, RACES, Rng, UNITS, unit_words};
use broodling_rules::aiscript::UNGATED;
use broodling_rules::generated::aiscript::{AISCRIPT_DIRECTORY, BWSCRIPT_DIRECTORY};
use std::fmt::Write as _;

const END: u32 = 700;
/// The switches the set reads and writes: few, so that writes and tests meet.
const SWITCHES: u32 = 8;
/// The first game second a Victory, Defeat or Draw may be tested at.
const RESULT_SECONDS: u32 = 23;
/// The unit id groups: any unit, men, buildings, factories.
const GROUPS: [u16; 4] = [229, 230, 231, 232];
/// AI scripts run plain, and at a location: vision for players 0 and 1, a campaign town or
/// attack, and the area scripts (enter a Bunker or transport, unload).
const SCRIPTS: [[u8; 4]; 6] = [*b"+Vi0", *b"+Vi1", *b"-Vi0", *b"-Vi1", *b"Ter3", *b"Zer1"];
const AREA_SCRIPTS: [[u8; 4]; 6] = [*b"EnBk", *b"EnTr", *b"ExTr", *b"Te5H", *b"PARE", *b"Zer1"];

/// What the set refers to: its locations, the types the stations placed, whether player 1 is a
/// computer, and whether the seed is the extension's.
struct Stage {
    locations: Vec<String>,
    types: Vec<u16>,
    computer: bool,
    wide: bool,
}

/// The scenario text for a triggers seed.
pub(super) fn scenario(seed: u64) -> String {
    let mut r = Rng::new(seed);
    let map = &MAPS[r.below(MAPS.len() as u32) as usize];
    let races = [r.below(3) as usize, r.below(3) as usize];
    let wide = seed >= EXTENSION;
    let computer = r.below(if wide { 2 } else { 6 }) == 0;
    let force = if r.chance(50) { 2 } else { 1 };
    let header = Header {
        source: "trigger_set.rs",
        kind: "triggers",
        computer,
        force,
    };
    let mut g = Gen::open(seed, &header, map, END, races);
    g.upgrades(&mut r);
    let mut mids = Vec::new();
    for (s, (station, site)) in stations(&mut r, map).into_iter().enumerate() {
        terrain_station(&mut r, &mut g, s, station, site);
        mids.push(site.mid);
    }
    if wide {
        forces_and_passive(&mut r, &mut g, &mids);
    }
    let mut types: Vec<u16> = g.placed.iter().map(|u| u.1).collect();
    types.sort_unstable();
    types.dedup();
    let stage = Stage {
        locations: locations(&mut r, &mut g, &mids),
        types,
        computer,
        wide,
    };
    for t in 0..4 + r.below(7) {
        trigger(&mut r, &mut g, &stage, computer && t == 0);
    }
    g.finish()
}

/// Forces 1 and 2 take random flags half the time each (a random start rarely), and one seed
/// in ten has a neutral or rescuable slot of a random race in 2 to 7, its 1 to 4 units near a
/// station.
fn forces_and_passive(r: &mut Rng, g: &mut Gen, mids: &[Point]) {
    for force in 1..=2 {
        if r.chance(50) {
            let mut line = format!("force {force}");
            for (word, percent) in [
                ("random", 6),
                ("allied", 70),
                ("victory", 40),
                ("vision", 40),
            ] {
                if r.chance(percent) {
                    let _ = write!(line, " {word}");
                }
            }
            let _ = writeln!(g.out, "{line}");
        }
    }
    if !r.chance(10) {
        return;
    }
    let p = 2 + r.below(6) as usize;
    let race = r.below(3) as usize;
    let kind = if r.chance(65) { "neutral" } else { "rescuable" };
    let _ = writeln!(g.out, "player {p} {} {kind}", RACES[race]);
    let m = *r.pick(mids);
    for i in 0..1 + r.below(4) {
        let of = UNITS[r.below(3) as usize];
        let (id, _) = *r.pick(of);
        let at = g.inside((
            m.0 - 96 + r.below(193) as i32,
            m.1 - 96 + r.below(193) as i32,
        ));
        let _ = writeln!(g.out, "unit n{i} {id:#04x} {p} {} {}", at.0, at.1);
        g.placed.push((p, id, at));
    }
}

/// Every stock script id: each one `aiscript.bin` or `bwscript.bin` starts somewhere, campaign
/// towns included, in the files' order.
fn stock_scripts() -> Vec<u32> {
    let mut ids: Vec<u32> = Vec::new();
    for &(id, pos) in AISCRIPT_DIRECTORY.iter().chain(&BWSCRIPT_DIRECTORY) {
        if pos != 0 && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// Four to eight locations: on a placed unit, over a station, or over a corner of an earlier
/// one, each kept on the map.
fn locations(r: &mut Rng, g: &mut Gen, mids: &[Point]) -> Vec<String> {
    let mut rects: Vec<[i32; 4]> = Vec::new();
    let n = 4 + r.below(5);
    for i in 0..n {
        let span = |r: &mut Rng, min: u32, more: u32| {
            ((min + r.below(more)) as i32, (min + r.below(more)) as i32)
        };
        let (c, (hw, hh)) = match r.below(10) {
            0..=3 if !g.placed.is_empty() => {
                let at = g.placed[r.below(g.placed.len() as u32) as usize].2;
                (at, span(r, 16, 48))
            }
            7..=9 if !rects.is_empty() => {
                let o = rects[r.below(rects.len() as u32) as usize];
                let x = if r.chance(50) { o[0] } else { o[2] };
                let y = if r.chance(50) { o[1] } else { o[3] };
                ((x, y), span(r, 32, 128))
            }
            _ => {
                let m = *r.pick(mids);
                let at = (
                    m.0 - 64 + r.below(129) as i32,
                    m.1 - 64 + r.below(129) as i32,
                );
                (at, span(r, 64, 192))
            }
        };
        let rect = [
            (c.0 - hw).max(0),
            (c.1 - hh).max(0),
            (c.0 + hw).min(g.width - 1),
            (c.1 + hh).min(g.height - 1),
        ];
        let [left, top, right, bottom] = rect;
        let _ = writeln!(g.out, "location t{i} {left} {top} {right} {bottom}");
        rects.push(rect);
    }
    (0..n).map(|i| format!("t{i}")).collect()
}

impl Stage {
    fn loc(&self, r: &mut Rng) -> String {
        r.pick(&self.locations).clone()
    }

    /// A type to match: one the stations placed most of the time, else a group or any type.
    fn unit(&self, r: &mut Rng) -> u16 {
        match r.below(10) {
            0..=5 if !self.types.is_empty() => *r.pick(&self.types),
            6..=8 => *r.pick(&GROUPS),
            _ => self.made(r).0,
        }
    }

    /// A type to make, or to kill or remove over the whole map: a unit type, never a group.
    fn made(&self, r: &mut Rng) -> (u16, Kind) {
        if !self.types.is_empty() && r.chance(50) {
            let id = *r.pick(&self.types);
            return (id, kind_of(id));
        }
        let race = r.below(3) as usize;
        *r.pick(UNITS[race])
    }
}

/// A player field: 0 or 1 most of the time, else Current Player, All Players or a force.
fn player(r: &mut Rng) -> u32 {
    match r.below(10) {
        0..=2 => 0,
        3..=5 => 1,
        6 => 13,
        7 => 17,
        8 => 18,
        _ => 19,
    }
}

/// A trigger's owner.
fn owner(r: &mut Rng) -> &'static str {
    match r.below(20) {
        0..=5 => "0",
        6..=11 => "1",
        12..=14 => "all",
        15..=16 => "force1",
        17..=18 => "force2",
        _ => "current",
    }
}

/// One trigger: its conditions, then its actions. One in six or so is decided: Elapsed Time
/// first among its conditions and Victory, Defeat or Draw last among its actions.
fn trigger(r: &mut Rng, g: &mut Gen, st: &Stage, runs_script: bool) {
    let decided = r.chance(16);
    let owner = if runs_script { "1" } else { owner(r) };
    let mut lines = vec![format!("trigger {owner}")];
    if decided {
        let cmp = *r.pick(&[0u8, 10]);
        let amount = RESULT_SECONDS + r.below(20);
        lines.push(format!("if 12 cmp={cmp} amount={amount}"));
    }
    let conditions = 2 + r.below(3) as usize;
    while lines.len() < conditions {
        lines.push(condition(r, st));
    }
    // One to five actions, the result among them.
    let actions = lines.len() + 1 + r.below(5) as usize - usize::from(decided);
    if runs_script {
        lines.push(ai_script(r, st, owner));
    }
    while lines.len() < actions {
        lines.push(action(r, g, st, owner));
    }
    if decided {
        lines.push(format!("do {}", r.pick(&[1u8, 2, 56])));
    }
    for line in lines {
        let _ = writeln!(g.more_triggers, "{line}");
    }
    g.more_triggers.push_str("end\n");
}

/// One condition.
fn condition(r: &mut Rng, st: &Stage) -> String {
    let cmp = *r.pick(&[0u8, 1, 10]);
    let p = player(r);
    match r.below(11) {
        0 => "if 22".into(),
        1 => format!(
            "if 3 location={} player={p} unit={:#04x} cmp={cmp} amount={}",
            st.loc(r),
            st.unit(r),
            r.below(6)
        ),
        2 => format!(
            "if 2 player={p} unit={:#04x} cmp={cmp} amount={}",
            st.unit(r),
            r.below(12)
        ),
        3 => format!(
            "if 15 player={p} unit={:#04x} cmp={cmp} amount={}",
            st.unit(r),
            r.below(4)
        ),
        4 => format!(
            "if 5 player={p} unit={:#04x} cmp={cmp} amount={}",
            st.unit(r),
            r.below(4)
        ),
        5 => format!(
            "if 4 player={p} kind={} cmp={cmp} amount={}",
            r.below(3),
            500 * r.below(9)
        ),
        6 => format!("if 12 cmp={cmp} amount={}", r.below(44)),
        7 => format!("if 11 kind={} cmp={}", r.below(SWITCHES), 2 + r.below(2)),
        8 => format!("if 1 cmp={cmp} amount={}", r.below(60)),
        9 => format!(
            "if 21 player={p} kind={} cmp={cmp} amount={}",
            r.below(8),
            100 * r.below(30)
        ),
        _ => format!("if 14 player={p} cmp={cmp} amount={}", r.below(3)),
    }
}

/// An AI script, plain or at a location. From the extension on: for a computer's own trigger
/// any stock script, at a location seven times in ten; for any other owner one of `UNGATED`,
/// or now and then any stock script (which the game runs only for its computers), at a location
/// half the time.
fn ai_script(r: &mut Rng, st: &Stage, owner: &str) -> String {
    if st.wide {
        let computer = st.computer && owner == "1";
        let id = if computer || r.chance(12) {
            let ids = stock_scripts();
            ids[r.below(ids.len() as u32) as usize]
        } else {
            u32::from_le_bytes(*r.pick(&UNGATED))
        };
        return if r.chance(if computer { 70 } else { 50 }) {
            format!("do 16 location={} param={id:#010x}", st.loc(r))
        } else {
            format!("do 15 param={id:#010x}")
        };
    }
    if r.chance(40) {
        let id = u32::from_le_bytes(*r.pick(&SCRIPTS));
        format!("do 15 param={id:#010x}")
    } else {
        let id = u32::from_le_bytes(*r.pick(&AREA_SCRIPTS));
        format!("do 16 location={} param={id:#010x}", st.loc(r))
    }
}

/// One action, other than Victory, Defeat and Draw; from the extension on, an AI script one
/// time in sixteen whoever the owner.
fn action(r: &mut Rng, g: &mut Gen, st: &Stage, owner: &str) -> String {
    if st.wide && r.chance(6) {
        return ai_script(r, st, owner);
    }
    let p = player(r);
    let one = *r.pick(&[0u8, 1]);
    let (l, d) = (st.loc(r), st.loc(r));
    let u = st.unit(r);
    let count = r.below(4);
    let state = *r.pick(&[4u8, 5, 6]);
    let number = *r.pick(&[7u8, 8, 9]);
    let at = |id: u8| format!("do {id} location={l} player={p} unit={u:#04x}");
    match r.below(100) {
        0..=7 => {
            let (id, _) = st.made(r);
            format!(
                "do 44 location={l} player={p} unit={id:#04x} mod={}",
                1 + count.min(2)
            )
        }
        8..=12 => {
            let (id, kind) = st.made(r);
            let words = unit_words(r, id, kind);
            match g.props(&words) {
                Some(n) => format!("do 11 location={l} player={p} unit={id:#04x} param={n} mod=1"),
                None => format!("do 44 location={l} player={p} unit={id:#04x} mod=1"),
            }
        }
        // Over the whole map, so only one player's units of one type.
        13..=15 => format!("do 22 player={one} unit={:#04x}", st.made(r).0),
        16..=21 => format!("{} mod={count}", at(23)),
        22..=23 => format!("do 24 player={one} unit={:#04x}", st.made(r).0),
        24..=28 => format!("{} mod={count}", at(25)),
        29..=34 => format!("{} mod={count} param={d}", at(39)),
        35..=39 => format!("{} param={d}", at(38)),
        40..=44 => {
            let to = *r.pick(&[0u8, 1, 11, 13]);
            format!("{} mod={count} param={to}", at(48))
        }
        45..=52 => format!("{} mod={} param={d}", at(46), r.below(3)),
        53..=56 => format!("{} mod={count} param={}", at(49), r.below(101)),
        57..=59 => format!("{} mod={count} param={}", at(51), r.below(101)),
        60..=62 => format!("{} mod={count} param={}", at(50), r.below(101)),
        63..=64 => {
            let (p, u) = (*r.pick(&[11u8, 17]), *r.pick(&[0xb0u16, 0xb1, 0xb2, 229]));
            format!(
                "do 52 location={l} player={p} unit={u:#04x} mod={count} param={}",
                r.below(1501)
            )
        }
        65..=66 => {
            let u = *r.pick(&[0x48u16, 0x53, 229]);
            format!(
                "do 53 location={l} player={p} unit={u:#04x} mod={count} param={}",
                1 + r.below(8)
            )
        }
        67..=69 => format!(
            "do 45 player={p} unit={u:#04x} mod={number} param={}",
            r.below(6)
        ),
        70..=72 => format!(
            "do 26 player={p} unit={} mod={number} param={}",
            r.below(3),
            r.below(5001)
        ),
        73..=77 => format!(
            "do 13 param={} mod={}",
            r.below(SWITCHES),
            r.pick(&[4u8, 5, 6, 11])
        ),
        78..=80 => format!("{} mod={state}", at(42)),
        81..=84 => format!("{} mod={state}", at(43)),
        85..=88 => format!("do 4 time={}", r.pick(&[0u32, 20, 60, 150, 400, 1000])),
        89..=90 => "do 3".into(),
        91..=93 => format!("do 57 player={p} unit={}", r.below(3)),
        94..=95 => format!("do 14 time={} mod={number}", r.below(61)),
        96..=97 => format!(
            "do 27 player={p} unit={} mod={number} param={}",
            r.below(8),
            r.below(2001)
        ),
        _ if st.computer => ai_script(r, st, owner),
        _ => format!("do 13 param={} mod=11", r.below(SWITCHES)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::{Scenario, number};
    use broodling_rules::generated::units;

    /// A field's allowed values.
    #[derive(Clone, Copy)]
    enum V {
        Range(u32, u32),
        Of(&'static [u32]),
        /// One of the scenario's locations.
        Loc,
        /// A unit type or a group.
        Unit,
        /// A type a trigger may create: placeable.
        Made,
        /// One of the scenario's `props` records.
        Props,
        Script(&'static [[u8; 4]]),
        /// Any stock script.
        Stock,
    }

    /// The trigger seeds: round 4's and the extension's first 800.
    fn trigger_seeds() -> impl Iterator<Item = u64> {
        use super::super::{Round4, round4};
        (1401..=1880).chain((2201..=3000).filter(|&s| round4(s) == Some(Round4::Triggers)))
    }

    const PLAYER: V = V::Of(&[0, 1, 11, 13, 17, 18, 19]);
    const CMP: V = V::Of(&[0, 1, 10]);
    const NUMBER: V = V::Of(&[7, 8, 9]);
    const STATE: V = V::Of(&[4, 5, 6]);
    const COUNT: V = V::Range(0, 255);

    /// The fields each condition takes.
    fn condition_fields(id: u8) -> Option<Vec<(&'static str, V)>> {
        let (p, u, c) = (("player", PLAYER), ("unit", V::Unit), ("cmp", CMP));
        Some(match id {
            22 => vec![],
            1 => vec![c, ("amount", V::Range(0, 3600))],
            2 | 5 | 15 => vec![p, u, c, ("amount", V::Range(0, 100))],
            3 => vec![("location", V::Loc), p, u, c, ("amount", V::Range(0, 100))],
            4 => vec![
                p,
                ("kind", V::Range(0, 2)),
                c,
                ("amount", V::Range(0, 100_000)),
            ],
            11 => vec![("kind", V::Range(0, 255)), ("cmp", V::Of(&[2, 3]))],
            12 => vec![c, ("amount", V::Range(0, 3600))],
            14 => vec![p, c, ("amount", V::Range(0, 8))],
            21 => vec![
                p,
                ("kind", V::Range(0, 7)),
                c,
                ("amount", V::Range(0, 1_000_000)),
            ],
            _ => return None,
        })
    }

    /// The fields each action takes; Victory, Defeat and Draw take none.
    fn action_fields(id: u8, wide: bool) -> Option<Vec<(&'static str, V)>> {
        let (l, p, u) = (("location", V::Loc), ("player", PLAYER), ("unit", V::Unit));
        let count = ("mod", COUNT);
        Some(match id {
            1 | 2 | 3 | 56 => vec![],
            4 => vec![("time", V::Range(0, 60_000))],
            11 => vec![l, p, ("unit", V::Made), ("param", V::Props), count],
            44 => vec![l, p, ("unit", V::Made), count],
            13 => vec![("param", V::Range(0, 255)), ("mod", V::Of(&[4, 5, 6, 11]))],
            14 => vec![("time", V::Range(0, 359_999)), ("mod", NUMBER)],
            15 if wide => vec![("param", V::Stock)],
            16 if wide => vec![l, ("param", V::Stock)],
            15 => vec![("param", V::Script(&SCRIPTS))],
            16 => vec![l, ("param", V::Script(&AREA_SCRIPTS))],
            22 | 24 => vec![("player", V::Of(&[0, 1])), ("unit", V::Made)],
            23 | 25 => vec![l, p, u, count],
            26 => vec![
                p,
                ("unit", V::Range(0, 2)),
                ("mod", NUMBER),
                ("param", COUNT_BIG),
            ],
            27 => vec![
                p,
                ("unit", V::Range(0, 7)),
                ("mod", NUMBER),
                ("param", COUNT_BIG),
            ],
            38 => vec![l, p, u, ("param", V::Loc)],
            39 => vec![l, p, u, count, ("param", V::Loc)],
            42 | 43 => vec![l, p, u, ("mod", STATE)],
            45 => vec![p, u, ("mod", NUMBER), ("param", COUNT_BIG)],
            46 => vec![l, p, u, ("param", V::Loc), ("mod", V::Range(0, 2))],
            48 => vec![l, p, u, count, ("param", V::Of(&[0, 1, 11, 13]))],
            49..=51 => vec![l, p, u, count, ("param", V::Range(0, 100))],
            52 => vec![l, p, u, count, ("param", V::Range(0, 65_535))],
            53 => vec![l, p, u, count, ("param", V::Range(1, 8))],
            57 => vec![p, ("unit", V::Range(0, 2))],
            _ => return None,
        })
    }

    const COUNT_BIG: V = V::Range(0, 1_000_000);

    /// Whether `fields` are exactly those `want` lists, each in its range.
    fn check(s: &Scenario, want: &[(&str, V)], fields: &[(String, String)]) -> Result<(), String> {
        if fields.len() != want.len() {
            return Err(format!("{} fields for {}", fields.len(), want.len()));
        }
        for &(name, v) in want {
            let Some((_, value)) = fields.iter().find(|(k, _)| k == name) else {
                return Err(format!("no `{name}`"));
            };
            let n = || number::<u32>(value);
            let fine = match v {
                V::Range(a, b) => n().is_ok_and(|n| (a..=b).contains(&n)),
                V::Of(list) => n().is_ok_and(|n| list.contains(&n)),
                V::Loc => s.locations.iter().any(|l| &l.name == value),
                V::Unit => n().is_ok_and(|n| n <= 232),
                V::Made => n().is_ok_and(|n| {
                    n < 228 && units::STAR_EDIT_AVAILABILITY_FLAG[n as usize] & 2 != 0
                }),
                V::Props => n().is_ok_and(|n| s.props.iter().any(|p| u32::from(p.0) == n)),
                V::Script(list) => {
                    n().is_ok_and(|n| list.iter().any(|&b| u32::from_le_bytes(b) == n))
                }
                V::Stock => n().is_ok_and(|n| broodling_rules::aiscript::find(n).is_some()),
            };
            if !fine {
                return Err(format!("`{name}={value}` out of range"));
            }
        }
        Ok(())
    }

    /// Every trigger set's shape, and every field within the trigger tables' ranges: a
    /// scenario the real game might refuse is a generator bug.
    #[test]
    fn trigger_tables() {
        let mut conditions = std::collections::BTreeSet::new();
        let mut actions = std::collections::BTreeSet::new();
        let mut owners = std::collections::BTreeSet::new();
        for seed in trigger_seeds() {
            let wide = seed >= EXTENSION;
            let s = Scenario::parse(&super::super::scenario(seed)).expect("parses");
            let set = &s.triggers[1..];
            assert!((4..=10).contains(&set.len()), "seed {seed}");
            let named = s.locations.iter().filter(|l| l.name.starts_with('t'));
            assert!((4..=8).contains(&named.count()), "seed {seed}");
            let map = MAPS
                .iter()
                .find(|m| m.file == s.map)
                .expect("a round 3 map");
            for l in &s.locations {
                let [x0, y0, x1, y1] = l.rect.map(|v| v as i32);
                assert!(x0 <= x1 && y0 <= y1 && x1 < map.width && y1 < map.height);
            }
            for t in set {
                owners.insert(t.owner);
                assert!([0, 1, 13, 17, 18, 19].contains(&t.owner), "seed {seed}");
                assert!((1..=3).contains(&t.conditions.len()), "seed {seed}");
                assert!((1..=5).contains(&t.actions.len()), "seed {seed}");
                for (id, f) in &t.conditions {
                    conditions.insert(*id);
                    let want = condition_fields(*id).unwrap_or_else(|| panic!("condition {id}"));
                    if let Err(e) = check(&s, &want, f) {
                        panic!("seed {seed}: condition {id}: {e}");
                    }
                }
                for (i, (id, f)) in t.actions.iter().enumerate() {
                    actions.insert(*id);
                    let want = action_fields(*id, wide).unwrap_or_else(|| panic!("action {id}"));
                    if let Err(e) = check(&s, &want, f) {
                        panic!("seed {seed}: action {id}: {e}");
                    }
                    if matches!(id, 15 | 16) && !wide {
                        assert!(
                            !s.computers.is_empty(),
                            "seed {seed}: a script, no computer"
                        );
                    }
                    if matches!(id, 1 | 2 | 56) {
                        assert_eq!(i + 1, t.actions.len(), "seed {seed}: a result not last");
                        // Elapsed Time at least or exactly 22 seconds or more: frame 352 on.
                        let late = t.conditions.iter().any(|(c, f)| {
                            let get = |k: &str| {
                                f.iter()
                                    .find(|(n, _)| n == k)
                                    .map(|(_, v)| number::<u32>(v))
                            };
                            *c == 12
                                && matches!(get("cmp"), Some(Ok(0 | 10)))
                                && matches!(get("amount"), Some(Ok(22..)))
                        });
                        assert!(late, "seed {seed}: a result that may fire before 350");
                    }
                }
            }
        }
        let all_conditions = [1, 2, 3, 4, 5, 11, 12, 14, 15, 21, 22];
        assert!(all_conditions.iter().all(|c| conditions.contains(c)));
        let all_actions = [
            1, 2, 3, 4, 11, 13, 14, 15, 16, 22, 23, 24, 25, 26, 27, 38, 39, 42, 43, 44, 45, 46, 48,
            49, 50, 51, 52, 53, 56, 57,
        ];
        let missing: Vec<_> = all_actions
            .iter()
            .filter(|a| !actions.contains(a))
            .collect();
        assert!(missing.is_empty(), "actions never drawn: {missing:?}");
        assert_eq!(owners.len(), 6);
    }

    /// The extension's additions: computers in about half the seeds, scripts of other owners
    /// mostly ungated, a computer's drawn across the stock scripts, force flags and passive
    /// slots.
    #[test]
    fn the_extension_draws_its_additions() {
        let (mut seeds, mut computers, mut passive, mut flagged) = (0, 0, 0, 0);
        let (mut theirs, mut ungated, mut others) = (std::collections::BTreeSet::new(), 0, 0);
        for seed in trigger_seeds().filter(|&s| s >= EXTENSION) {
            let s = Scenario::parse(&super::super::scenario(seed)).expect("parses");
            seeds += 1;
            computers += usize::from(!s.computers.is_empty());
            passive += usize::from(!s.passive.is_empty());
            flagged += usize::from(s.force_flags != [0; 4]);
            for t in &s.triggers[1..] {
                for (_, f) in t.actions.iter().filter(|a| matches!(a.0, 15 | 16)) {
                    let id = f.iter().find(|(k, _)| k == "param").expect("a script");
                    let id: u32 = number(&id.1).expect("a number");
                    if !s.computers.is_empty() && t.owner == 1 {
                        theirs.insert(id);
                    } else {
                        others += 1;
                        ungated +=
                            usize::from(UNGATED.iter().any(|&u| u32::from_le_bytes(u) == id));
                    }
                }
            }
        }
        assert_eq!(seeds, 440);
        assert!((180..=260).contains(&computers), "{computers}");
        assert!((20..=75).contains(&passive), "{passive}");
        assert!(flagged > 250, "{flagged}");
        assert!(theirs.len() > 100, "{} stock scripts", theirs.len());
        assert!(
            others > 300 && ungated * 10 >= others * 8,
            "{ungated} of {others}"
        );
    }

    #[test]
    fn one_seed_in_six_has_a_computer_that_runs_a_script() {
        let mut computers = 0;
        for seed in 1401..=1880 {
            let s = Scenario::parse(&super::super::scenario(seed)).expect("parses");
            if s.computers.is_empty() {
                continue;
            }
            computers += 1;
            let first = &s.triggers[1];
            assert_eq!(first.owner, 1, "seed {seed}");
            assert!(first.actions.iter().any(|a| matches!(a.0, 15 | 16)));
        }
        assert!((60..=100).contains(&computers), "{computers} of 480");
    }
}
