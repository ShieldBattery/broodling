//! Round 3 of the generated scenarios (`docs/scenarios.md` 4.1), seeds from 601, on Blizzard
//! melee maps with terrain (`super::sites`):
//!
//! - **Terrain** (601 to 1000): three stations at a cliff (one player high, one low), a ramp (one
//!   side each), a choke, or a group move of 6 to 12 units across a ramp or choke, now and then
//!   past an enemy or a building in its middle. Zerg sides often stand on the creep of a
//!   Hatchery, Creep Colony or Sunken Colony, with Drones ordered to build on it. Both players
//!   have random weapon, armor and shield levels and speed and range upgrades.
//! - **Workers** (1001 to 1200, `super::workers`): bases with workers mining and taking gas,
//!   interrupted.
//! - **Computer** (1201 to 1400): terrain stations with player 1 a computer, whose units take
//!   their guard AI; only player 0 gives commands.
//!
//! Every kind keeps the per-station script of `super::command`, with at least a third of each
//! station's commands after frame 150, so they land on units mid-order, mid-attack and dying.

use super::sites::{MAPS, MapSites, Point, Site, SiteKind};
use super::{Kind, Placed, RACES, Rng, UNITS, command, opening, unit_words, workers};
use std::fmt::Write as _;

/// A round 3 seed's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    Terrain,
    Workers,
    Computer,
}

impl Round {
    /// The kind's name, as the scenario's `# Kind:` line and the pilot's results give it.
    pub fn name(self) -> &'static str {
        match self {
            Round::Terrain => "terrain",
            Round::Workers => "workers",
            Round::Computer => "computer",
        }
    }
}

/// A seed's round 3 kind, seeds 601 to 1400: 400 terrain, 200 workers, 200 computer. None for
/// the first rounds' seeds and round 4's (`super::round4`).
pub fn round(seed: u64) -> Option<Round> {
    if seed > 1400 {
        return None;
    }
    Some(match seed.checked_sub(601)? {
        0..400 => Round::Terrain,
        400..600 => Round::Workers,
        _ => Round::Computer,
    })
}

/// The last frame of a terrain or computer scenario.
const END: u32 = 400;

/// Weapons, armor and shields of every race (upgrades 0 to 15) take a level of 0 to 3; these
/// take theirs half the time: U-238 Shells, Ion Thrusters, Ventral Sacs, Pneumatized Carapace,
/// Metabolic Boost, Adrenal Glands, Muscular Augments, Grooved Spines, Singularity Charge, Leg
/// Enhancements, Gravitic Drive, Gravitic Boosters, Gravitic Thrusters, Anabolic Synthesis and
/// Charon Boosters.
const SPEED_AND_RANGE: [u8; 15] = [16, 17, 24, 26, 27, 28, 29, 30, 33, 34, 37, 39, 42, 53, 54];

/// Ground units with a ranged attack, by race, for a cliff's sides.
const RANGED: [&[u16]; 3] = [&[0x26, 0x67], &[0x00, 0x01, 0x03, 0x05], &[0x42, 0x53]];

/// Ground units a group move takes across, by race.
const MOVERS: [&[u16]; 3] = [
    &[0x25, 0x26, 0x27, 0x29, 0x2e, 0x32, 0x67],
    &[0x00, 0x01, 0x02, 0x03, 0x05, 0x07, 0x20, 0x22],
    &[0x3d, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x53],
];

/// Buildings a group move's middle may hold, by race: a Creep Colony; a Missile Turret or
/// Supply Depot; a Pylon.
const NARROWING: [&[u16]; 3] = [&[0x8f], &[0x7c, 0x6d], &[0x9c]];

/// Stations' sites are this far apart, center to center, to play independently.
const APART: i64 = 704;

/// The scenario text for a seed of a round 3 kind: a round 3 seed's own, or one the round 4
/// extension draws (`super::round4`).
pub(super) fn scenario(seed: u64, round: Round) -> String {
    if round == Round::Workers {
        return workers::scenario(seed);
    }
    let mut r = Rng::new(seed);
    let map = &MAPS[r.below(MAPS.len() as u32) as usize];
    let races = [r.below(3) as usize, r.below(3) as usize];
    let mut g = Gen::new(seed, round, map, END, races);
    g.upgrades(&mut r);
    for (s, (station, site)) in stations(&mut r, map).into_iter().enumerate() {
        terrain_station(&mut r, &mut g, s, station, site);
    }
    g.finish()
}

/// What a terrain station stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Station {
    /// A cliff: one player high, one low.
    HighLow,
    /// A ramp: one player at the top, one at the bottom.
    RampSides,
    /// A choke: one player each side.
    ChokeFight,
    /// One player's units across a ramp or choke.
    GroupMove,
}

impl Station {
    fn fits(self, kind: SiteKind) -> bool {
        matches!(
            (self, kind),
            (Station::HighLow, SiteKind::Cliff)
                | (Station::RampSides | Station::GroupMove, SiteKind::Ramp)
                | (Station::ChokeFight | Station::GroupMove, SiteKind::Choke)
        )
    }

    fn of(kind: SiteKind) -> Self {
        match kind {
            SiteKind::Cliff => Station::HighLow,
            SiteKind::Ramp => Station::RampSides,
            SiteKind::Choke => Station::ChokeFight,
        }
    }
}

fn apart(a: Point, b: Point) -> bool {
    let (dx, dy) = (i64::from(a.0 - b.0), i64::from(a.1 - b.1));
    dx * dx + dy * dy >= APART * APART
}

/// Up to three stations: each a kind drawn evenly, on a site of that kind apart from those
/// already taken, or of any kind when none is left.
pub(super) fn stations(r: &mut Rng, map: &'static MapSites) -> Vec<(Station, &'static Site)> {
    let mut chosen: Vec<(Station, &'static Site)> = Vec::new();
    for _ in 0..3 {
        let want = *r.pick(&[
            Station::HighLow,
            Station::RampSides,
            Station::ChokeFight,
            Station::GroupMove,
        ]);
        let free = |s: &&Site| chosen.iter().all(|(_, c)| apart(c.mid, s.mid));
        let mut pool: Vec<&'static Site> = map
            .sites
            .iter()
            .filter(free)
            .filter(|s| want.fits(s.kind))
            .collect();
        if pool.is_empty() {
            pool = map.sites.iter().filter(free).collect();
        }
        if pool.is_empty() {
            break;
        }
        let site = pool[r.below(pool.len() as u32) as usize];
        let station = if want.fits(site.kind) {
            want
        } else {
            Station::of(site.kind)
        };
        chosen.push((station, site));
    }
    chosen
}

/// The scenario being written.
pub(super) struct Gen {
    pub out: String,
    triggers: String,
    /// Triggers after the first, written whole (`super::trigger_set`).
    pub more_triggers: String,
    props: u8,
    pub script: Vec<(u32, String)>,
    pub end: u32,
    pub races: [usize; 2],
    /// Player 1 is a computer: only player 0's commands are written.
    pub computer: bool,
    pub width: i32,
    pub height: i32,
    /// Each unit `place` wrote, by map or trigger: owner, type and position.
    pub placed: Vec<(usize, u16, Point)>,
}

/// What a scenario's first lines say: the file that wrote it, its kind, whether player 1 is a
/// computer and player 1's force.
pub(super) struct Header<'a> {
    pub source: &'a str,
    pub kind: &'a str,
    pub computer: bool,
    pub force: u8,
}

impl Gen {
    /// The header: map, seed, end, players and every tech; and the trigger giving both players
    /// 2000 of each resource.
    pub fn new(seed: u64, round: Round, map: &MapSites, end: u32, races: [usize; 2]) -> Self {
        let header = Header {
            source: "round3.rs",
            kind: round.name(),
            computer: round == Round::Computer,
            force: 1,
        };
        Self::open(seed, &header, map, end, races)
    }

    /// [`Gen::new`] for any round.
    pub fn open(seed: u64, h: &Header, map: &MapSites, end: u32, races: [usize; 2]) -> Self {
        let computer = h.computer;
        let mut out = String::new();
        let _ = writeln!(
            out,
            "# Generated: seed {seed} (crates/broodling-scenario/src/generate/{}).",
            h.source
        );
        let _ = writeln!(out, "# Kind: {}", h.kind);
        let _ = writeln!(out, "map {}", map.file);
        let _ = writeln!(out, "seed {}", seed & 0xffff_ffff);
        let _ = writeln!(out, "end {end}");
        for (p, &race) in races.iter().enumerate() {
            let owner = if computer && p == 1 { " computer" } else { "" };
            let force = if p == 1 && h.force != 1 {
                format!(" force={}", h.force)
            } else {
                String::new()
            };
            let _ = writeln!(out, "player {p} {}{owner}{force}", RACES[race]);
        }
        for p in 0..2 {
            for t in (0..=32).filter(|&t| t != 26) {
                let _ = writeln!(out, "tech {p} {t:#04x}");
            }
        }
        Self {
            out,
            triggers: String::from("trigger all\nif 22\ndo 26 player=13 param=2000 unit=2 mod=7\n"),
            more_triggers: String::new(),
            props: 0,
            script: Vec::new(),
            end,
            races,
            computer,
            width: map.width,
            height: map.height,
            placed: Vec::new(),
        }
    }

    /// The next `UPRP` record, written with `words`; none once all 64 are taken.
    pub fn props(&mut self, words: &str) -> Option<u8> {
        if self.props >= 64 {
            return None;
        }
        self.props += 1;
        let _ = writeln!(self.out, "props {}{words}", self.props);
        Some(self.props)
    }

    /// Random upgrade levels for both players.
    pub fn upgrades(&mut self, r: &mut Rng) {
        for p in 0..2 {
            for u in 0..16u8 {
                let level = r.below(4);
                if level > 0 {
                    let _ = writeln!(self.out, "upgrade {p} {u:#04x} {level}");
                }
            }
            for u in SPEED_AND_RANGE {
                if r.chance(50) {
                    let _ = writeln!(self.out, "upgrade {p} {u:#04x} 1");
                }
            }
        }
    }

    /// A unit placed by the map, or made by a Create Unit with Properties trigger at its first
    /// run. Only a placed unit has a name a command can use, so only it joins `units`.
    pub fn place(
        &mut self,
        units: &mut [Vec<Placed>; 2],
        p: usize,
        unit: Placed,
        at: Point,
        words: &str,
        by_trigger: bool,
    ) {
        let Placed { ref name, id, .. } = unit;
        let (x, y) = self.inside(at);
        self.placed.push((p, id, (x, y)));
        if by_trigger && let Some(n) = self.props(words) {
            let loc = format!("{name}l");
            let _ = writeln!(
                self.out,
                "location {loc} {} {} {} {}",
                x - 16,
                y - 16,
                x + 16,
                y + 16
            );
            let _ = writeln!(
                self.triggers,
                "do 11 location={loc} player={p} unit={id:#04x} param={n} mod=1"
            );
        } else {
            let _ = writeln!(self.out, "unit {name} {id:#04x} {p} {x} {y}{words}");
            units[p].push(unit);
        }
    }

    /// A point kept 64 px inside the map.
    pub fn inside(&self, (x, y): Point) -> Point {
        (x.clamp(64, self.width - 64), y.clamp(64, self.height - 64))
    }

    /// A station's center for its script, kept far enough inside the map that every point and
    /// position `super::command` draws around it is on the map.
    pub fn center(&self, (x, y): Point) -> Point {
        (
            x.clamp(170, self.width - 171),
            y.clamp(160, self.height - 161),
        )
    }

    /// The station's script: `n` commands from `super::command` around `c`, every third one
    /// after frame 150, the rest from frame 30, all ending by `end - 20`.
    pub fn script(&mut self, r: &mut Rng, units: &[Vec<Placed>; 2], c: Point, n: u32) {
        let c = self.center(c);
        for i in 0..n {
            let p = if self.computer {
                0
            } else {
                r.below(2) as usize
            };
            let f = if i % 3 == 0 {
                151 + r.below(self.end - 171)
            } else {
                30 + r.below(self.end - 50)
            };
            if let Some(lines) = command(r, units, p, c, f) {
                self.script.extend(lines);
            }
        }
    }

    /// A frame after 150 for a command and the selection before it, ending by `end - 20`.
    pub fn late(&self, r: &mut Rng) -> u32 {
        151 + r.below(self.end - 171)
    }

    pub fn finish(mut self) -> String {
        self.triggers.push_str("end\n");
        self.out.push_str(&self.triggers);
        self.out.push_str(&self.more_triggers);
        self.script.sort_by_key(|c| c.0);
        for (_, line) in self.script {
            // A computer's slot has no storm id, so the game would skip its commands.
            if self.computer && line.split_whitespace().nth(2) != Some("0") {
                continue;
            }
            self.out.push_str(&line);
            self.out.push('\n');
        }
        self.out
    }
}

/// A unit type for a side of `race`: of the side's race most of the time, of any race now and
/// then; at a cliff, ranged most of the time.
pub(super) fn pick_unit(r: &mut Rng, race: usize, ranged: bool) -> (u16, Kind) {
    let race = if r.chance(80) {
        race
    } else {
        r.below(3) as usize
    };
    if ranged && r.chance(70) {
        let id = *r.pick(RANGED[race]);
        return (id, kind_of(id));
    }
    *r.pick(UNITS[race])
}

/// A unit of one of `super::UNITS`' types, by name.
pub(super) fn placed(name: String, id: u16) -> Placed {
    Placed {
        name,
        id,
        kind: Some(kind_of(id)),
    }
}

pub(super) fn kind_of(id: u16) -> Kind {
    UNITS
        .iter()
        .flat_map(|u| u.iter())
        .find(|u| u.0 == id)
        .map_or(Kind::Ground, |u| u.1)
}

/// The cardinal direction from `mid` towards `end`: a side's units stand in rows behind its end.
fn away(mid: Point, end: Point) -> Point {
    let (dx, dy) = (end.0 - mid.0, end.1 - mid.1);
    if dx == 0 && dy == 0 {
        (0, 1)
    } else if dx.abs() >= dy.abs() {
        (dx.signum(), 0)
    } else {
        (0, dy.signum())
    }
}

/// The `k`th position of a side's grid: rows of three 32 px apart, from `end` away from `mid`.
fn slot(end: Point, dir: Point, k: u32) -> Point {
    let row = (k / 3) as i32 * 32;
    let col = [0, -1, 1][(k % 3) as usize] * 32;
    (
        end.0 + dir.0 * row - dir.1 * col,
        end.1 + dir.1 * row + dir.0 * col,
    )
}

/// The center of a building `w` by `h` tiles whose footprint starts at tile `(tx, ty)`.
fn footprint(spot: Point, w: i32, h: i32) -> Point {
    (spot.0 * 32 + w * 16, spot.1 * 32 + h * 16)
}

pub(super) fn terrain_station(r: &mut Rng, g: &mut Gen, s: usize, station: Station, site: &Site) {
    let mut units: [Vec<Placed>; 2] = [Vec::new(), Vec::new()];
    if station == Station::GroupMove {
        group_move(r, g, s, site, &mut units);
    } else {
        fight(r, g, s, station, site, &mut units);
    }
    let n = 6 + r.below(9);
    g.script(r, &units, site.mid, n);
}

/// One player at each end, two to five units a side, made by triggers in a share of stations.
/// Without triggers, a building by either end now and then (creep under a Zerg side's), and the
/// opening of `super::opening`.
fn fight(
    r: &mut Rng,
    g: &mut Gen,
    s: usize,
    station: Station,
    site: &Site,
    units: &mut [Vec<Placed>; 2],
) {
    let pa = r.below(2) as usize;
    let by_trigger = r.chance(15);
    let mut drones = Vec::new();
    for (p, end, spot) in [(pa, site.a, site.spots[0]), (1 - pa, site.b, site.spots[1])] {
        let dir = away(site.mid, end);
        let n = 2 + r.below(4);
        for k in 0..n {
            let (id, kind) = pick_unit(r, g.races[p], station == Station::HighLow);
            let words = unit_words(r, id, kind);
            let unit = placed(format!("s{s}p{p}u{k}"), id);
            g.place(units, p, unit, slot(end, dir, k), &words, by_trigger);
        }
        if !by_trigger
            && spot != (0, 0)
            && let Some(creep) = side_building(r, g, s, p, spot, &mut units[p])
        {
            // Drones on the side's grid, ordered to build on the creep after the opening.
            for d in 0..1 + r.below(2) {
                let name = format!("s{s}p{p}d{d}");
                let at = g.inside(slot(end, dir, n + d));
                let _ = writeln!(g.out, "unit {name} 0x29 {p} {} {}", at.0, at.1);
                drones.push((p, name, creep));
            }
        }
    }
    if by_trigger {
        return;
    }
    opening(r, units, &mut g.script, &mut |r| {
        build_tile(r, site.mid, g.width, g.height)
    });
    for (p, name, (tx, ty)) in drones {
        let f = 10 + r.below(20);
        // Beside the creep source's footprint: left, right, above or below.
        let (bx, by) = match r.below(4) {
            0 => (tx - 3 - r.below(2) as i32, ty),
            1 => (tx + 4 + r.below(2) as i32, ty),
            2 => (tx, ty - 2 - r.below(2) as i32),
            _ => (tx, ty + 3 + r.below(2) as i32),
        };
        let building = *r.pick(&[0x8fu8, 0x8e, 0x8b]);
        g.script.push((f, format!("at {f} {p} select {name}")));
        g.script.push((
            f + 1,
            format!(
                "at {} {p} raw 0c 19 {:02x} 00 {:02x} 00 {building:02x} 00",
                f + 1,
                bx.clamp(0, 255),
                by.clamp(0, 255)
            ),
        ));
        units[p].push(Placed {
            name,
            id: 0x29,
            kind: Some(Kind::Burrower),
        });
    }
}

/// A tile within 5 of a point and on the map, for a worker's build in the opening.
pub(super) fn build_tile(r: &mut Rng, (x, y): Point, width: i32, height: i32) -> (u32, u32) {
    let tx = (x / 32 - 5 + r.below(11) as i32).clamp(0, width / 32 - 4);
    let ty = (y / 32 - 5 + r.below(11) as i32).clamp(0, height / 32 - 3);
    (tx as u32, ty as u32)
}

/// A building on the side's 4 by 3 tile spot now and then: for a Zerg side a Hatchery, Creep
/// Colony or Sunken Colony, whose creep the side's units stand on (its footprint's top-left
/// tile is returned, for Drones to build beside); for a Terran side a Barracks, Bunker or
/// Missile Turret; for a Protoss side a Nexus, or a Pylon powering a Photon Cannon.
fn side_building(
    r: &mut Rng,
    g: &mut Gen,
    s: usize,
    p: usize,
    spot: Point,
    units: &mut Vec<Placed>,
) -> Option<(i32, i32)> {
    let name = format!("s{s}p{p}b");
    let mut put = |g: &mut Gen, name: String, id: u16, at: Point| {
        let _ = writeln!(g.out, "unit {name} {id:#04x} {p} {} {}", at.0, at.1);
        units.push(Placed {
            name,
            id,
            kind: None,
        });
    };
    match g.races[p] {
        0 if r.chance(45) => {
            let id = *r.pick(&[0x83u16, 0x8f, 0x92]);
            let at = if id == 0x83 {
                footprint(spot, 4, 3)
            } else {
                footprint((spot.0 + 1, spot.1), 2, 2)
            };
            put(g, name, id, at);
            return Some(spot);
        }
        1 if r.chance(25) => match r.below(3) {
            0 => put(g, name, 0x6f, footprint(spot, 4, 3)),
            1 => put(g, name, 0x7d, footprint(spot, 3, 2)),
            _ => put(g, name, 0x7c, footprint(spot, 2, 2)),
        },
        2 if r.chance(25) => {
            if r.chance(50) {
                put(g, name, 0x9a, footprint(spot, 4, 3));
            } else {
                put(g, name, 0x9c, footprint(spot, 2, 2));
                let cannon = format!("s{s}p{p}c");
                put(g, cannon, 0xa2, footprint((spot.0 + 2, spot.1), 2, 2));
            }
        }
        _ => {}
    }
    None
}

/// Six to twelve of one player's ground units at one end, sent across to the other in one to
/// three groups by right click, Move or Attack Move, some with a queued Move back; the other
/// player now and then holds the middle with a unit or narrows it with a building, and waits
/// at the far end. A later wave crosses again after frame 150.
fn group_move(r: &mut Rng, g: &mut Gen, s: usize, site: &Site, units: &mut [Vec<Placed>; 2]) {
    let m = if g.computer { 0 } else { r.below(2) as usize };
    let o = 1 - m;
    let (from, to) = if r.chance(50) {
        (site.a, site.b)
    } else {
        (site.b, site.a)
    };
    let dir = away(site.mid, from);
    let n = 6 + r.below(7);
    for k in 0..n {
        let race = if r.chance(80) {
            g.races[m]
        } else {
            r.below(3) as usize
        };
        let id = *r.pick(MOVERS[race]);
        let kind = kind_of(id);
        let words = unit_words(r, id, kind);
        let at = slot(from, dir, k);
        g.place(
            units,
            m,
            placed(format!("s{s}p{m}u{k}"), id),
            at,
            &words,
            false,
        );
    }
    match r.below(10) {
        0..5 => {
            let id = *r.pick(MOVERS[g.races[o]]);
            let words = unit_words(r, id, kind_of(id));
            let name = format!("s{s}p{o}u0");
            g.place(units, o, placed(name.clone(), id), site.mid, &words, false);
            if r.chance(50) {
                // Hold Position, so it stays in the way.
                g.script.push((4, format!("at 4 {o} select {name}")));
                g.script.push((5, format!("at 5 {o} raw 2b 00")));
            }
        }
        5..7 => {
            // On the middle's 2 by 2 tile grid. It may not fit there, and then it has no name a
            // command could use.
            let id = *r.pick(NARROWING[g.races[o]]);
            let at = ((site.mid.0 + 16) / 32 * 32, (site.mid.1 + 16) / 32 * 32);
            let _ = writeln!(g.out, "unit s{s}p{o}x {id:#04x} {o} {} {}", at.0, at.1);
        }
        _ => {}
    }
    if r.chance(30) {
        let back = away(site.mid, to);
        for k in 1..2 + r.below(3) {
            let (id, kind) = pick_unit(r, g.races[o], false);
            let words = unit_words(r, id, kind);
            let at = slot(to, back, k + 2);
            g.place(
                units,
                o,
                placed(format!("s{s}p{o}u{k}"), id),
                at,
                &words,
                false,
            );
        }
    }
    let movers: Vec<String> = units[m].iter().map(|u| u.name.clone()).collect();
    let groups = 1 + r.below(3) as usize;
    let size = movers.len().div_ceil(groups);
    let mut f = 8 + r.below(30);
    for group in movers.chunks(size) {
        g.script
            .push((f, format!("at {f} {m} select {}", group.join(" "))));
        let dest = jitter(r, g, to);
        let order = match r.below(3) {
            0 => format!("at {} {m} rightclick {dest}", f + 1),
            1 => format!("at {} {m} order 0x06 {dest}", f + 1),
            _ => format!("at {} {m} order 0x0e {dest}", f + 1),
        };
        g.script.push((f + 1, order));
        if r.chance(30) {
            let back = jitter(r, g, from);
            g.script
                .push((f + 1, format!("at {} {m} order 0x06 {back} queued", f + 1)));
        }
        f += 2 + r.below(5);
    }
    if r.chance(60) {
        let f = g.late(r);
        let group = &movers[..size.min(movers.len())];
        g.script
            .push((f, format!("at {f} {m} select {}", group.join(" "))));
        let back = if r.chance(50) { from } else { to };
        let dest = jitter(r, g, back);
        g.script
            .push((f + 1, format!("at {} {m} rightclick {dest}", f + 1)));
    }
}

/// A point within 24 px of `p`, as a command's "x y".
fn jitter(r: &mut Rng, g: &Gen, p: Point) -> String {
    let (x, y) = g.inside((p.0 - 24 + r.below(49) as i32, p.1 - 24 + r.below(49) as i32));
    format!("{x} {y}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::Scenario;

    #[test]
    fn round_3_seeds_parse_and_repeat() {
        for seed in 601..=1400 {
            let text = super::super::scenario(seed);
            assert_eq!(text, super::super::scenario(seed), "seed {seed} repeats");
            let s = match Scenario::parse(&text) {
                Ok(s) => s,
                Err(e) => panic!("seed {seed}: {e}\n{text}"),
            };
            let round = round(seed).expect("a round 3 seed");
            assert!(text.contains(&format!("# Kind: {}\n", round.name())));
            assert_eq!(
                s.computers.is_empty(),
                round != Round::Computer,
                "seed {seed}"
            );
            for c in &s.commands {
                assert!(
                    c.frame + 20 <= s.end,
                    "seed {seed}: a command at {}",
                    c.frame
                );
                if round == Round::Computer {
                    assert_eq!(c.player, 0, "seed {seed}: a computer's command");
                }
            }
            // Selections hold at most 12 units.
            for c in &s.commands {
                if let crate::scenario::Command::Select(names) = &c.what {
                    assert!(names.len() <= 12, "seed {seed}");
                }
            }
        }
    }

    #[test]
    fn a_third_of_the_script_is_late() {
        let mut late = 0;
        let mut all = 0;
        for seed in 601..=1400 {
            let s = Scenario::parse(&super::super::scenario(seed)).expect("parses");
            for c in &s.commands {
                if !matches!(c.what, crate::scenario::Command::Select(_)) {
                    all += 1;
                    late += u32::from(c.frame > 150);
                }
            }
        }
        assert!(late * 3 >= all, "{late} of {all} after frame 150");
    }

    #[test]
    fn seeds_are_assigned_their_kinds() {
        assert_eq!(round(600), None);
        assert_eq!(round(601), Some(Round::Terrain));
        assert_eq!(round(1000), Some(Round::Terrain));
        assert_eq!(round(1001), Some(Round::Workers));
        assert_eq!(round(1200), Some(Round::Workers));
        assert_eq!(round(1201), Some(Round::Computer));
        assert_eq!(round(1400), Some(Round::Computer));
        assert_eq!(round(1401), None);
    }
}
