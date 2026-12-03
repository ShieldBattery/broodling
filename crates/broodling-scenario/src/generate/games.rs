//! Round 4's games that do not use the map's settings, on a round 3 map's start locations
//! (`super::starts`): each player starts with its own base (under stock playback a shared
//! control game too, `game-start.md` 3.1 step 5), the map's minerals and geyser at each start
//! placed as the map places them.
//!
//! - **Game types** (seeds 1881 to 2040): Greed, Slaughter, Sudden Death or Capture the Flag
//!   with 2 to 4 players, each game loading its baked trigger file. A short script: workers
//!   mining, a worker trained or a larva morphed, a building started, a few stops, holds and
//!   hotkeys, attacks across after frame 150, and now and then a player leaving. Ends at 700.
//! - **Shared control** (2041 to 2200): Team Melee, or Team Free For All one seed in four; team 1
//!   two humans, team 2 one or two. The humans of a team command the same units, either's or
//!   both's, on the same frame and on alternate frames: Select, Select Add and Remove, a hotkey
//!   group assigned and recalled by both, then each its own order; half the time the teammates
//!   ally first. Ends at 400.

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

/// One player's base and the names of its units.
struct Side {
    p: usize,
    race: usize,
    start: &'static Start,
    main: String,
    workers: Vec<String>,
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
    /// The header, the template and players `(race, start, force)`, and each base: its start
    /// location, minerals and geyser, and the names of the units the start makes there.
    fn open(
        seed: u64,
        kind: Round4,
        map: usize,
        template: &str,
        players: &[(usize, usize, u8)],
    ) -> Self {
        let end = if kind == Round4::SharedControl {
            SHARED_END
        } else {
            GAME_END
        };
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
            // The start's own units, each named where the start puts it.
            let main = format!("p{p}m");
            let _ = writeln!(out, "unit {main} {:#04x} {p} {x} {y}", MAIN[race]);
            let mut workers = Vec::new();
            for (k, (dx, dy)) in WORKER_OFFSETS[race].iter().enumerate() {
                let name = format!("p{p}w{k}");
                let _ = writeln!(
                    out,
                    "unit {name} {:#04x} {p} {} {}",
                    WORKER[race],
                    x + dx,
                    y + dy
                );
                workers.push(name);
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
                race,
                start,
                main,
                workers,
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
    let mut g = Game::open(seed, kind, map, &template, &players);
    for i in 0..g.sides.len() {
        opening(&mut r, &mut g, i);
        if r.chance(60) {
            let f = 40 + r.below(200);
            build(&mut r, &mut g, i, f);
        }
        for _ in 0..1 + r.below(3) {
            let f = g.late(&mut r);
            let enemy = (i + 1 + r.below(n as u32 - 1) as usize) % n;
            attack(&mut r, &mut g, i, enemy, f);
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

/// The opening: each worker sent to a mineral field, alone or with the next, and the main
/// building training a worker or, for Zerg, the larva morphing into a Drone or an Overlord.
fn opening(r: &mut Rng, g: &mut Game, i: usize) {
    let mut f = 8 + r.below(6);
    let side = &g.sides[i];
    let (p, race) = (side.p, side.race);
    let workers = side.workers.clone();
    let minerals = side.minerals.clone();
    let main = side.main.clone();
    let larva = side.zerg.get(1).cloned();
    let mut k = 0;
    while k < workers.len() {
        let take = (if r.chance(30) { 2 } else { 1 }).min(workers.len() - k);
        g.at(f, p, &format!("select {}", workers[k..k + take].join(" ")));
        g.at(f + 1, p, &format!("rightclick {}", r.pick(&minerals)));
        k += take;
        f += 2;
    }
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

/// A worker's build near its start.
fn build(r: &mut Rng, g: &mut Game, i: usize, f: u32) {
    let side = &g.sides[i];
    let (p, (order, ty)) = (side.p, BUILD[side.race]);
    let worker = r.pick(&side.workers).clone();
    let (tx, ty_tile) = build_tile(r, side.start.at, g.width, g.height);
    g.at(f, p, &format!("select {worker}"));
    g.at(
        f + 1,
        p,
        &format!("raw 0c {order:02x} {tx:02x} 00 {ty_tile:02x} 00 {ty:02x} 00"),
    );
}

/// One to three workers, or a Zerg side's Overlord, sent at the enemy's base: Attack on one of
/// its units, a right click on its main building, or an Attack Move there.
fn attack(r: &mut Rng, g: &mut Game, i: usize, enemy: usize, f: u32) {
    let side = &g.sides[i];
    let p = side.p;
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

/// One to all of `units` from a random first, at most 12.
fn select(r: &mut Rng, units: &[String]) -> String {
    let first = r.below(units.len() as u32) as usize;
    let n = (1 + r.below(units.len() as u32) as usize).min(units.len() - first);
    units[first..first + n.min(12)].join(" ")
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
    let mut g = Game::open(seed, Round4::SharedControl, map, &template, &players);
    let teams: [Vec<usize>; 2] = [vec![0, 1], (2..n).collect()];
    for team in &teams {
        if team.len() == 2 && r.chance(50) {
            let victory = r.chance(50);
            let (a, b) = (team[0], team[1]);
            g.at(8, a, &alliance(a, b, victory));
            g.at(8, b, &alliance(b, a, victory));
        }
    }
    for i in 0..n {
        opening(&mut r, &mut g, i);
    }
    for (t, team) in teams.iter().enumerate() {
        let enemy = &teams[1 - t];
        if team.len() == 2 {
            for k in 0..6 + r.below(7) {
                let f = if k % 3 == 0 {
                    g.late(&mut r)
                } else {
                    g.any(&mut r)
                };
                together(&mut r, &mut g, [team[0], team[1]], enemy, f);
            }
        }
        for &i in team {
            if r.chance(50) {
                let f = 40 + r.below(200);
                build(&mut r, &mut g, i, f);
            }
            let (f, target) = (g.late(&mut r), *r.pick(enemy));
            attack(&mut r, &mut g, i, target, f);
        }
    }
    g.finish()
}

/// Both humans of a team at the same units, taken from either's base or both: each selects and
/// gives its own order, on the same frame, on alternate frames, through a shift select, or
/// through a hotkey group each assigns and recalls.
fn together(r: &mut Rng, g: &mut Game, team: [usize; 2], enemy: &[usize], f: u32) {
    let owner = *r.pick(&team);
    let mut pool = g.sides[owner].units();
    if r.chance(30) {
        pool.extend(g.sides[team[0] + team[1] - owner].units());
    }
    let s1 = select(r, &pool);
    let s2 = if r.chance(60) {
        s1.clone()
    } else {
        select(r, &pool)
    };
    let [a, b] = if r.chance(50) {
        team
    } else {
        [team[1], team[0]]
    };
    let order = |r: &mut Rng, g: &Game| shared_order(r, g, owner, enemy);
    match r.below(4) {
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
            let s3 = select(r, &pool);
            g.at(f, a, &format!("select {s1}"));
            g.at(f + 1, a, &format!("selectadd {s2}"));
            g.at(f + 1, b, &format!("select {s2}"));
            g.at(f + 2, b, &format!("selectremove {s3}"));
            let (oa, ob) = (order(r, g), order(r, g));
            g.at(f + 2, a, &oa);
            g.at(f + 3, b, &ob);
        }
        _ => {
            let group = r.below(10);
            // Assign (0) or add to (2) the group, then recall it (1).
            let mode = *r.pick(&[0u32, 0, 2]);
            g.at(f, a, &format!("select {s1}"));
            g.at(f + 1, a, &format!("raw 13 00 {group:02x}"));
            g.at(f + 1, b, &format!("select {s2}"));
            g.at(f + 2, b, &format!("raw 13 {mode:02x} {group:02x}"));
            g.at(f + 3, a, &format!("raw 13 01 {group:02x}"));
            g.at(f + 3, b, &format!("raw 13 01 {group:02x}"));
            let (oa, ob) = (order(r, g), order(r, g));
            g.at(f + 4, a, &oa);
            g.at(f + 4, b, &ob);
        }
    }
}

/// An order for units of side `owner`: its minerals, near its base, at the enemy, or one of the
/// base's chores.
fn shared_order(r: &mut Rng, g: &Game, owner: usize, enemy: &[usize]) -> String {
    let e = &g.sides[*r.pick(enemy)];
    match r.below(10) {
        0 | 1 => format!("order 0x0a {}", r.pick(&e.units())),
        2 => format!("order 0x0e {}", g.near(r, e.start.at)),
        _ => chores(r, g, owner),
    }
}
