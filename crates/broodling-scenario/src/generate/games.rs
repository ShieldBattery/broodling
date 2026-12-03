//! Round 4's games that do not use the map's settings, on a round 3 map's start locations
//! (`super::starts`), the map's minerals and geyser at each player's start placed as the map
//! places them.
//!
//! - **Game types** (seeds 1881 to 2040): Greed, Slaughter, Sudden Death or Capture the Flag
//!   with 2 to 4 players, each starting with its own base and loading its baked trigger file. A
//!   short script: workers mining, a worker trained or a larva morphed, a building started, a few
//!   stops, holds and hotkeys, attacks across after frame 150, and now and then a player leaving.
//!   Ends at 700.
//! - **Shared control** (2041 to 2200): Team Melee, or Team Free For All one seed in four, under
//!   ShieldBattery playback (`shieldbattery`), the only playback with shared control; team 1 two
//!   humans, team 2 one or two. Each team starts with one base at its main player's (its first
//!   human's) start, owned by that player: its race's main building, an Overlord for Zerg, and
//!   four workers whose races cycle over the team's humans (`start/shared_control.rs`). Both
//!   humans command those units under their own storm ids, on the same frame and on alternate
//!   frames: Select Add and Remove across their selections, a hotkey group one assigns and both
//!   recall, both training from the same building, and each its own orders; half the time the
//!   teammates ally first. Ends at 400.

use super::round3::build_tile;
use super::round4::Round4;
use super::sites::{MAPS as SITES, Point};
use super::starts::{LARVA_OFFSET, MAPS, Start, WORKER_OFFSETS};
use super::{RACES, Rng};
use std::fmt::Write as _;

const GAME_END: u32 = 700;
const SHARED_END: u32 = 400;
/// By race: the worker and the main building.
const WORKER: [u16; 3] = [0x29, 0x07, 0x40];
const MAIN: [u16; 3] = [0x83, 0x6a, 0x9a];
/// A worker's build by race: its order and the building (Spawning Pool, Supply Depot, Pylon).
const BUILD: [(u8, u16); 3] = [(0x19, 0x8e), (0x1e, 0x6d), (0x1f, 0x9c)];
/// Starting minerals: the lobby's 50 most of the time, enough to build now and then, and past
/// Greed's lowest target once in a while.
const MINERALS: [u32; 6] = [50, 50, 200, 500, 1000, 3000];

/// One base and the names of its units: a player's own, or a shared control team's.
struct Side {
    /// The units' owner: the player, or the team's main player.
    p: usize,
    /// The players who command the units: `p` alone, or each human of a shared control team.
    humans: Vec<usize>,
    race: usize,
    start: &'static Start,
    main: String,
    workers: Vec<String>,
    /// Each worker's race, which under shared control cycles over the team's humans.
    worker_races: Vec<usize>,
    /// A Zerg side's Overlord and larva.
    zerg: Vec<String>,
    minerals: Vec<String>,
}

impl Side {
    fn units(&self) -> Vec<String> {
        let mut all = vec![self.main.clone()];
        all.extend(self.workers.iter().cloned());
        all.extend(self.zerg.iter().cloned());
        all
    }
}

/// The scenario being written.
struct Game {
    out: String,
    script: Vec<(u32, String)>,
    end: u32,
    width: i32,
    height: i32,
    sides: Vec<Side>,
}

impl Game {
    /// The header, the template and players `(race, start, force)`, and each player's start
    /// location, minerals and geyser. Each of `bases` (a player alone, or a shared control
    /// team's humans) gets the names of the units the start makes at its first player's start,
    /// owned by that player, its workers' races cycling over the base's players.
    fn open(
        seed: u64,
        kind: Round4,
        map: usize,
        template: &str,
        players: &[(usize, usize, u8)],
        bases: &[Vec<usize>],
    ) -> Self {
        let shared = kind == Round4::SharedControl;
        let end = if shared { SHARED_END } else { GAME_END };
        let mut out = String::new();
        let _ = writeln!(
            out,
            "# Generated: seed {seed} (crates/broodling-scenario/src/generate/games.rs)."
        );
        let _ = writeln!(out, "# Kind: {}", kind.name());
        let _ = writeln!(out, "map {}", MAPS[map].file);
        let _ = writeln!(out, "seed {}", seed & 0xffff_ffff);
        let _ = writeln!(out, "end {end}");
        let _ = writeln!(out, "{template}");
        if shared {
            let _ = writeln!(out, "shieldbattery");
        }
        for (p, &(race, _, force)) in players.iter().enumerate() {
            let force = if force == 1 {
                String::new()
            } else {
                format!(" force={force}")
            };
            let _ = writeln!(out, "player {p} {}{force}", RACES[race]);
        }
        let mut sides = Vec::new();
        for (p, &(race, start, _)) in players.iter().enumerate() {
            let start = &MAPS[map].starts[start];
            let (x, y) = start.at;
            let _ = writeln!(out, "unit p{p}s 0xd6 {p} {x} {y}");
            let mut minerals = Vec::new();
            for (i, &(id, (mx, my))) in start.minerals.iter().enumerate() {
                let name = format!("p{p}r{i}");
                let _ = writeln!(out, "unit {name} {id:#04x} 11 {mx} {my} resources=1500");
                minerals.push(name);
            }
            let (gx, gy) = start.geyser;
            let _ = writeln!(out, "unit p{p}g 0xbc 11 {gx} {gy} resources=5000");
            let Some(humans) = bases.iter().find(|b| b[0] == p) else {
                continue;
            };
            // The start's own units, each named where the start puts it: the workers stand as
            // the main building's race places them, whatever their own race. The offsets run
            // from the last worker created to the first, whose race is the first human's.
            let main = format!("p{p}m");
            let _ = writeln!(out, "unit {main} {:#04x} {p} {x} {y}", MAIN[race]);
            let mut workers = Vec::new();
            let mut worker_races = Vec::new();
            let offsets = &WORKER_OFFSETS[race];
            for (k, (dx, dy)) in offsets.iter().enumerate() {
                let name = format!("p{p}w{k}");
                let created = offsets.len() - 1 - k;
                let wr = players[humans[created % humans.len()]].0;
                let _ = writeln!(
                    out,
                    "unit {name} {:#04x} {p} {} {}",
                    WORKER[wr],
                    x + dx,
                    y + dy
                );
                workers.push(name);
                worker_races.push(wr);
            }
            let mut zerg = Vec::new();
            if race == 0 {
                let _ = writeln!(out, "unit p{p}o 0x2a {p} {x} {y}");
                let (lx, ly) = (x + LARVA_OFFSET.0, y + LARVA_OFFSET.1);
                let _ = writeln!(out, "unit p{p}l 0x23 {p} {lx} {ly}");
                zerg = vec![format!("p{p}o"), format!("p{p}l")];
            }
            sides.push(Side {
                p,
                humans: humans.clone(),
                race,
                start,
                main,
                workers,
                worker_races,
                zerg,
                minerals,
            });
        }
        Self {
            out,
            script: Vec::new(),
            end,
            width: SITES[map].width,
            height: SITES[map].height,
            sides,
        }
    }

    fn at(&mut self, f: u32, p: usize, what: &str) {
        self.script.push((f, format!("at {f} {p} {what}")));
    }

    /// A frame after 150, leaving four frames for what follows it before `end - 20`.
    fn late(&self, r: &mut Rng) -> u32 {
        151 + r.below(self.end - 175)
    }

    /// A frame from 30, with the same room.
    fn any(&self, r: &mut Rng) -> u32 {
        30 + r.below(self.end - 54)
    }

    /// A point within 96 px of `c`, on the map.
    fn near(&self, r: &mut Rng, c: Point) -> String {
        let x = (c.0 - 96 + r.below(193) as i32).clamp(32, self.width - 32);
        let y = (c.1 - 96 + r.below(193) as i32).clamp(32, self.height - 32);
        format!("{x} {y}")
    }

    fn finish(mut self) -> String {
        self.script.sort_by_key(|c| c.0);
        for (_, line) in self.script {
            self.out.push_str(&line);
            self.out.push('\n');
        }
        self.out
    }
}

/// `n` distinct start indexes of a map, shuffled.
fn starts(r: &mut Rng, map: usize, n: usize) -> Vec<usize> {
    let mut free: Vec<usize> = (0..MAPS[map].starts.len()).collect();
    (0..n)
        .map(|_| free.swap_remove(r.below(free.len() as u32) as usize))
        .collect()
}

/// A Greed, Slaughter, Sudden Death or Capture the Flag game.
pub(super) fn game_type(seed: u64, kind: Round4) -> String {
    let mut r = Rng::new(seed);
    let map = r.below(MAPS.len() as u32) as usize;
    let n = if MAPS[map].starts.len() > 2 {
        2 + r.below(3) as usize
    } else {
        2
    };
    let minerals = *r.pick(&MINERALS);
    let template = match kind {
        Round4::Greed => format!(
            "template 6 subtype=1 value={} victory=3 resources=1 units=2 minerals={minerals}",
            r.pick(&[2500, 5000, 7500, 10000])
        ),
        Round4::Slaughter => format!(
            "template 7 subtype=1 value={} victory=6 resources=1 units=2 minerals={minerals}",
            r.pick(&[15, 30, 45, 60])
        ),
        Round4::SuddenDeath => {
            format!("template 8 subtype=1 victory=5 resources=1 units=2 minerals={minerals}")
        }
        _ => format!("template 5 subtype=1 victory=4 resources=1 units=2 minerals={minerals}"),
    };
    let players: Vec<(usize, usize, u8)> = starts(&mut r, map, n)
        .into_iter()
        .map(|s| (r.below(3) as usize, s, 1))
        .collect();
    let alone: Vec<Vec<usize>> = (0..n).map(|p| vec![p]).collect();
    let mut g = Game::open(seed, kind, map, &template, &players, &alone);
    for i in 0..g.sides.len() {
        opening(&mut r, &mut g, i);
        if r.chance(60) {
            let f = 40 + r.below(200);
            build(&mut r, &mut g, i, i, f);
        }
        for _ in 0..1 + r.below(3) {
            let f = g.late(&mut r);
            let enemy = (i + 1 + r.below(n as u32 - 1) as usize) % n;
            attack(&mut r, &mut g, i, i, enemy, f);
        }
        for k in 0..2 + r.below(3) {
            let f = if k % 2 == 0 {
                g.late(&mut r)
            } else {
                g.any(&mut r)
            };
            let p = g.sides[i].p;
            let units = g.sides[i].units();
            let s = select(&mut r, &units);
            g.at(f, p, &format!("select {s}"));
            let what = chores(&mut r, &g, i);
            g.at(f + 1, p, &what);
        }
    }
    // A player other than the first leaves now and then.
    if r.chance(25) {
        let p = 1 + r.below(n as u32 - 1) as usize;
        let f = 100 + r.below(g.end - 120);
        g.at(f, p, "raw 57 01");
    }
    g.finish()
}

/// The opening: each worker sent to a mineral field, alone or with the next, by the side's
/// humans in turn, and the main building training a worker or, for Zerg, the larva morphing
/// into a Drone or an Overlord, by its last human.
fn opening(r: &mut Rng, g: &mut Game, i: usize) {
    let mut f = 8 + r.below(6);
    let side = &g.sides[i];
    let (humans, race) = (side.humans.clone(), side.race);
    let workers = side.workers.clone();
    let minerals = side.minerals.clone();
    let main = side.main.clone();
    let larva = side.zerg.get(1).cloned();
    let (mut k, mut turn) = (0, 0);
    while k < workers.len() {
        let p = humans[turn % humans.len()];
        let take = (if r.chance(30) { 2 } else { 1 }).min(workers.len() - k);
        g.at(f, p, &format!("select {}", workers[k..k + take].join(" ")));
        g.at(f + 1, p, &format!("rightclick {}", r.pick(&minerals)));
        k += take;
        turn += 1;
        f += 2;
    }
    let p = humans[humans.len() - 1];
    if r.chance(70) {
        let f = f + r.below(30);
        match larva {
            Some(larva) => {
                g.at(f, p, &format!("select {larva}"));
                let ty = *r.pick(&[0x29u8, 0x2a]);
                g.at(f + 1, p, &format!("raw 23 {ty:02x} 00"));
            }
            None => {
                g.at(f, p, &format!("select {main}"));
                g.at(f + 1, p, &format!("raw 1f {:02x} 00", WORKER[race]));
            }
        }
    }
}

/// A worker of side `i`'s build near its start, by player `p`.
fn build(r: &mut Rng, g: &mut Game, i: usize, p: usize, f: u32) {
    let side = &g.sides[i];
    let k = r.below(side.workers.len() as u32) as usize;
    let (worker, (order, ty)) = (side.workers[k].clone(), BUILD[side.worker_races[k]]);
    let (tx, ty_tile) = build_tile(r, side.start.at, g.width, g.height);
    g.at(f, p, &format!("select {worker}"));
    g.at(
        f + 1,
        p,
        &format!("raw 0c {order:02x} {tx:02x} 00 {ty_tile:02x} 00 {ty:02x} 00"),
    );
}

/// One to three workers, or a Zerg side's Overlord, sent by player `p` at side `enemy`'s base:
/// Attack on one of its units, a right click on its main building, or an Attack Move there.
fn attack(r: &mut Rng, g: &mut Game, i: usize, p: usize, enemy: usize, f: u32) {
    let side = &g.sides[i];
    let group = if !side.zerg.is_empty() && r.chance(20) {
        side.zerg[0].clone()
    } else {
        let first = r.below(side.workers.len() as u32) as usize;
        let n = (1 + r.below(3) as usize).min(side.workers.len() - first);
        side.workers[first..first + n].join(" ")
    };
    let e = &g.sides[enemy];
    let what = match r.below(3) {
        0 => format!("order 0x0a {}", r.pick(&e.units())),
        1 => format!("rightclick {}", e.main),
        _ => format!("order 0x0e {}", g.near(r, e.start.at)),
    };
    g.at(f, p, &format!("select {group}"));
    g.at(f + 1, p, &what);
}

/// One to all of `units` from a random first, at most 12, as a selection's names.
fn select(r: &mut Rng, units: &[String]) -> String {
    pick_units(r, units).join(" ")
}

/// One to all of `units` from a random first, at most 12.
fn pick_units<'a>(r: &mut Rng, units: &'a [String]) -> &'a [String] {
    let first = r.below(units.len() as u32) as usize;
    let n = (1 + r.below(units.len() as u32) as usize).min(units.len() - first);
    &units[first..first + n.min(12)]
}

/// A command for side `i`'s selection about its base: Stop, Hold Position, Return Cargo, a right
/// click on a mineral field or near the start, a Move, or a worker trained.
fn chores(r: &mut Rng, g: &Game, i: usize) -> String {
    let side = &g.sides[i];
    match r.below(7) {
        0 => "raw 1a 00".into(),
        1 => "raw 2b 00".into(),
        2 => format!("raw 1e {:02x}", u8::from(r.chance(30))),
        3 => format!("rightclick {}", r.pick(&side.minerals)),
        4 => format!("rightclick {}", g.near(r, side.start.at)),
        5 => format!("order 0x06 {}", g.near(r, side.start.at)),
        _ => format!("raw 1f {:02x} 00", WORKER[side.race]),
    }
}

/// The Alliance command's bytes for player `a` allying `b` (allied victory or not): two bits a
/// player, a player's own and player 11's 1, as the game's own command writes them.
fn alliance(a: usize, b: usize, victory: bool) -> String {
    let v = (1u32 << (2 * a)) | (u32::from(1 + u8::from(victory)) << (2 * b)) | (1 << 22);
    let [b0, b1, b2, b3] = v.to_le_bytes();
    format!("raw 0e {b0:02x} {b1:02x} {b2:02x} {b3:02x}")
}

/// A Team Melee or Team Free For All game.
pub(super) fn shared_control(seed: u64) -> String {
    let mut r = Rng::new(seed);
    // A map of four starts: Lost Temple or Proving Grounds.
    let map = r.below(2) as usize;
    let game_type = if r.below(4) == 0 { 12 } else { 11 };
    let minerals = *r.pick(&MINERALS);
    let template = format!(
        "template {game_type} subtype=1 value=2 victory=1 resources=1 units=2 minerals={minerals} \
         teams=2"
    );
    let n = 3 + r.below(2) as usize;
    let players: Vec<(usize, usize, u8)> = starts(&mut r, map, n)
        .into_iter()
        .enumerate()
        .map(|(p, s)| (r.below(3) as usize, s, if p < 2 { 1 } else { 2 }))
        .collect();
    // Each team's main player is its first human, and its base (side) is the team's.
    let teams: [Vec<usize>; 2] = [vec![0, 1], (2..n).collect()];
    let mut g = Game::open(
        seed,
        Round4::SharedControl,
        map,
        &template,
        &players,
        &teams,
    );
    for team in &teams {
        if team.len() == 2 && r.chance(50) {
            let victory = r.chance(50);
            let (a, b) = (team[0], team[1]);
            g.at(8, a, &alliance(a, b, victory));
            g.at(8, b, &alliance(b, a, victory));
        }
    }
    for t in 0..teams.len() {
        opening(&mut r, &mut g, t);
    }
    for (t, team) in teams.iter().enumerate() {
        let enemy = 1 - t;
        if team.len() == 2 {
            // Every way once, then any.
            for k in 0..6 + r.below(7) {
                let f = if k % 3 == 0 {
                    g.late(&mut r)
                } else {
                    g.any(&mut r)
                };
                let way = if k < WAYS { k } else { r.below(WAYS) };
                together(&mut r, &mut g, t, enemy, f, way);
            }
        }
        for &p in team {
            if r.chance(50) {
                let f = 40 + r.below(200);
                build(&mut r, &mut g, t, p, f);
            }
            let f = g.late(&mut r);
            attack(&mut r, &mut g, t, p, enemy, f);
        }
    }
    g.finish()
}

/// The ways of `together`.
const WAYS: u32 = 5;

/// Both humans of team `t` at the team's units, under their own storm ids, the way `way`: each
/// selecting and giving its own order on the same frame (0) or on alternate frames (1); each
/// shift selecting across the other's selection (2); a hotkey group one assigns and both recall
/// (3); or both training from the same building (4).
fn together(r: &mut Rng, g: &mut Game, t: usize, enemy: usize, f: u32, way: u32) {
    let units = g.sides[t].units();
    let humans = &g.sides[t].humans;
    let [a, b] = if r.chance(50) {
        [humans[0], humans[1]]
    } else {
        [humans[1], humans[0]]
    };
    let l1 = pick_units(r, &units);
    let s1 = l1.join(" ");
    let s2 = if r.chance(40) {
        s1.clone()
    } else {
        select(r, &units)
    };
    let order = |r: &mut Rng, g: &Game| shared_order(r, g, t, enemy);
    match way {
        0 => {
            g.at(f, a, &format!("select {s1}"));
            g.at(f, b, &format!("select {s2}"));
            let (oa, ob) = (order(r, g), order(r, g));
            g.at(f + 1, a, &oa);
            g.at(f + 1, b, &ob);
        }
        1 => {
            g.at(f, a, &format!("select {s1}"));
            g.at(f + 1, b, &format!("select {s2}"));
            let (oa, ob) = (order(r, g), order(r, g));
            g.at(f + 2, a, &oa);
            g.at(f + 3, b, &ob);
        }
        2 => {
            // The first adds the second's selection; the second takes away a unit of the first's.
            let gone = r.pick(l1).clone();
            g.at(f, a, &format!("select {s1}"));
            g.at(f, b, &format!("select {s2}"));
            g.at(f + 1, a, &format!("selectadd {s2}"));
            g.at(f + 1 + r.below(2), b, &format!("selectremove {gone}"));
            let (oa, ob) = (order(r, g), order(r, g));
            g.at(f + 2, a, &oa);
            g.at(f + 3, b, &ob);
        }
        3 => {
            // The first assigns the group and selects something else; each recalls it.
            let group = r.below(10);
            g.at(f, a, &format!("select {s1}"));
            g.at(f, b, &format!("select {s2}"));
            g.at(f + 1, a, &format!("raw 13 00 {group:02x}"));
            g.at(f + 2, b, &format!("raw 13 01 {group:02x}"));
            g.at(f + 2, a, &format!("select {}", select(r, &units)));
            g.at(f + 3, a, &format!("raw 13 01 {group:02x}"));
            let (oa, ob) = (order(r, g), order(r, g));
            g.at(f + 4, a, &oa);
            g.at(f + 4, b, &ob);
        }
        _ => {
            // The main building, or a Zerg base's larva, on the same frame or the next.
            let side = &g.sides[t];
            let (at, worker) = match side.zerg.get(1) {
                Some(larva) => (larva.clone(), None),
                None => (side.main.clone(), Some(WORKER[side.race])),
            };
            let train = |r: &mut Rng| match worker {
                Some(ty) => format!("raw 1f {ty:02x} 00"),
                None => format!("raw 23 {:02x} 00", r.pick(&[0x29u8, 0x2a])),
            };
            let later = r.below(2);
            g.at(f, a, &format!("select {at}"));
            g.at(f + later, b, &format!("select {at}"));
            let (ta, tb) = (train(r), train(r));
            g.at(f + 2, a, &ta);
            g.at(f + 2 + later, b, &tb);
        }
    }
}

/// An order for team `t`'s units: its minerals, near its base, at the enemy, or one of the
/// base's chores.
fn shared_order(r: &mut Rng, g: &Game, t: usize, enemy: usize) -> String {
    let e = &g.sides[enemy];
    match r.below(10) {
        0 | 1 => format!("order 0x0a {}", r.pick(&e.units())),
        2 => format!("order 0x0e {}", g.near(r, e.start.at)),
        _ => chores(r, g, t),
    }
}
