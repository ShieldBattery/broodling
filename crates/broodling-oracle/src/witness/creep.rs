//! The creep spec's growth and placement (`docs/spec/creep.md` 3.1 to 3.3) against the init
//! state dump of a game with a Zerg player: the starting Hatchery's creep, recomputed with
//! `broodling_core::creep` from the replay's map and the dump's units.
//!
//! `create_starting_main_building` creates the Hatchery, finishes it, then runs
//! `initialize_unit_creep_spread`; it never calls `place_creep_spreading_unit`, whose callers are
//! `order_zerg_build_self` and trigger paths. So the main claim runs the set-up alone, with the
//! tiles occupied as they are at that moment: every map building (mineral fields and geysers are
//! created before starting units) and the starting buildings of players 7 down to the Zerg
//! player, the Hatchery's own footprint included (placement.md 1.8, unit-creation.md 5.2).
//!
//! Compared on every map tile, all synced (creep.md 4.0): whether the tile id is a creep tile
//! (group 1, never the subtile), the id itself elsewhere, the creep original, and the high half
//! of the flag word except the display-only 0x40000000.

use super::{Claim, Outcome, listed};
use crate::Snapshot;
use crate::dump::Dump;
use crate::terrain::{MapInput, decode::u16s};
use broodling_core::creep::{
    CreepMap, CreepSetup, SpreadResult, creep_area, in_creep_ellipse, tile_has_creep,
};
use broodling_core::rng::Rng;
use broodling_core::terrain::Terrain;
use broodling_core::terrain::flags::bit;
use broodling_rules::UnitId;
use broodling_rules::generated::units::{PLACEBOX_SIZE, SPECIAL_ABILITY_FLAGS};
use broodling_tiles::{TILESETS, Tileset};
use std::path::Path;

const HATCHERY: UnitId = UnitId(0x83);
const NEUTRAL: u8 = 11;
/// units.dat flag: building.
const BUILDING: u32 = 0x1;
/// Displayed creep: follows the local client's vision, not synced (creep.md 2.5).
const DISPLAY_CREEP: u32 = 0x4000_0000;
/// The flag bits compared: the high half (the low half is vision) less displayed creep.
const COMPARED: u32 = 0xffff_0000 & !DISPLAY_CREEP;
/// Seeds the final tile set must not depend on. The game's seed at the set-up is not in the
/// dump (it is taken after game start), and should not matter.
const SEEDS: [u32; 4] = [0, 1, 0x9e37_79b9, 0xffff_ffff];

/// The creep-relevant tile arrays of a map, row-major.
#[derive(Clone, PartialEq, Eq)]
struct Tiles {
    flags: Vec<u32>,
    ids: Vec<u16>,
    originals: Vec<u16>,
    receding: broodling_core::creep::RecedingCreep,
}

/// The map the witness works on.
struct World {
    w: u16,
    h: u16,
    terrain: Terrain,
    tileset: &'static Tileset,
    game: Tiles,
    /// The Hatchery's position and owner.
    hatchery: (i32, i32, u8),
    /// Footprints of every building at init.
    occupied_now: Vec<bool>,
    /// Footprints of the buildings that existed at the Hatchery's creep set-up.
    occupied_at_setup: Vec<bool>,
    /// Starting buildings created after the Hatchery (lower player numbers).
    later_buildings: Vec<String>,
}

fn read_words<const N: usize>(dump: &Dump, name: &str, n: usize) -> Result<Vec<[u8; N]>, String> {
    let r = dump.only(name).map_err(|e| e.to_string())?;
    let bytes = dump.read(r, 0, (n * N) as u32).map_err(|e| e.to_string())?;
    Ok(bytes.as_chunks::<N>().0.to_vec())
}

impl World {
    fn load(dir: &Path, replay: &Path) -> Result<Self, String> {
        let map = MapInput::from_replay(replay)?;
        let terrain = Terrain::build(&map.tiles()).map_err(|e| e.to_string())?;
        let tileset = TILESETS[usize::from(map.tileset)];
        let dump =
            Dump::load(&dir.join("state-f000000-s000000-b0-init")).map_err(|e| e.to_string())?;
        let snap = Snapshot::read(&dump).map_err(|e| e.to_string())?;
        let (w, h) = (map.width, map.height);
        let n = usize::from(w) * usize::from(h);
        let game = Tiles {
            flags: read_words::<4>(&dump, "map_tile_flags", n)?
                .into_iter()
                .map(u32::from_le_bytes)
                .collect(),
            ids: u16s(&read_words::<2>(&dump, "tileset_indexed_map_tiles", n)?.concat()),
            originals: u16s(&read_words::<2>(&dump, "creep_original_tiles", n)?.concat()),
            receding: broodling_core::creep::RecedingCreep::default(),
        };
        let hatcheries: Vec<_> = snap
            .units
            .iter()
            .filter(|u| u.unit_id == HATCHERY.0)
            .collect();
        let [hatch] = hatcheries[..] else {
            return Err(format!(
                "{} Hatcheries in the init dump, expected 1",
                hatcheries.len()
            ));
        };
        let hatchery = (
            i32::from(hatch.flingy.position.x),
            i32::from(hatch.flingy.position.y),
            hatch.player,
        );
        let mut occupied_now = vec![false; n];
        let mut occupied_at_setup = vec![false; n];
        let mut later_buildings = Vec::new();
        for u in &snap.units {
            let t = usize::from(u.unit_id);
            if SPECIAL_ABILITY_FLAGS[t] & BUILDING == 0 {
                continue;
            }
            let (x, y) = (
                i32::from(u.flingy.position.x),
                i32::from(u.flingy.position.y),
            );
            let [pw, ph] = PLACEBOX_SIZE[t].map(i32::from);
            // placement.md 1.8.
            let (tx, ty) = (x / 32 - (pw / 32) / 2, y / 32 - (ph / 32) / 2);
            let before = u.player == NEUTRAL || u.player >= hatchery.2;
            if !before {
                later_buildings.push(format!("type {:#x} of player {}", u.unit_id, u.player));
            }
            for yy in ty..ty + ph / 32 {
                for xx in tx..tx + pw / 32 {
                    if (0..i32::from(w)).contains(&xx) && (0..i32::from(h)).contains(&yy) {
                        let i = yy as usize * usize::from(w) + xx as usize;
                        occupied_now[i] = true;
                        occupied_at_setup[i] |= before;
                    }
                }
            }
        }
        Ok(Self {
            w,
            h,
            terrain,
            tileset,
            game,
            hatchery,
            occupied_now,
            occupied_at_setup,
            later_buildings,
        })
    }

    fn at(&self, i: usize) -> String {
        format!("({}, {})", i % usize::from(self.w), i / usize::from(self.w))
    }

    /// The map as loaded, with the set-up's occupied tiles marked.
    fn start(&self) -> Tiles {
        let flags = self
            .terrain
            .tile_flags()
            .iter()
            .zip(&self.occupied_at_setup)
            .map(|(&f, &o)| if o { f | bit::OCCUPIED } else { f })
            .collect();
        Tiles {
            flags,
            ids: self.terrain.tile_ids().to_vec(),
            originals: vec![0; self.terrain.tile_ids().len()],
            receding: broodling_core::creep::RecedingCreep::default(),
        }
    }

    fn view<'a>(&self, t: &'a mut Tiles) -> CreepMap<'a> {
        CreepMap::new(
            &mut t.flags,
            &mut t.ids,
            &mut t.originals,
            self.w,
            self.h,
            self.tileset,
            &mut t.receding,
        )
    }

    /// Run the set-up (and optionally the completion creep before or after it) with `seed`, then
    /// mark the footprints of the starting buildings created afterwards, as the init dump has
    /// them.
    fn run(&self, seed: u32, completion: Completion) -> (Tiles, CreepSetup, u32) {
        let (mut t, setup, laid) = self.run_setup(seed, completion);
        for (f, &o) in t.flags.iter_mut().zip(&self.occupied_now) {
            if o {
                *f |= bit::OCCUPIED;
            }
        }
        (t, setup, laid)
    }

    fn run_setup(&self, seed: u32, completion: Completion) -> (Tiles, CreepSetup, u32) {
        let (x, y, _) = self.hatchery;
        let mut t = self.start();
        let mut rng = Rng::new(seed);
        let mut laid = 0;
        if completion == Completion::Before {
            laid = self.view(&mut t).place_creep_spreading_unit(HATCHERY, x, y);
        }
        let setup = self
            .view(&mut t)
            .initialize_unit_creep_spread(&mut rng, HATCHERY, x, y);
        if completion == Completion::After {
            laid = self.view(&mut t).place_creep_spreading_unit(HATCHERY, x, y);
        }
        (t, setup, laid)
    }

    /// Every synced difference between `ours` and the dump, one line per kind.
    fn compare(&self, ours: &Tiles) -> Vec<String> {
        let g = &self.game;
        let mut out = Vec::new();
        let mut check = |what: &str, bad: Vec<usize>, show: &dyn Fn(usize) -> String| {
            if !bad.is_empty() {
                let first: Vec<String> = bad.iter().take(4).map(|&i| show(i)).collect();
                out.push(format!("{what}: {} tiles, {}", bad.len(), first.join(", ")));
            }
        };
        let n = g.ids.len();
        let creep = |ids: &[u16], i: usize| tile_has_creep(ids[i]);
        check(
            "creep by tile id (group 1)",
            (0..n)
                .filter(|&i| creep(&ours.ids, i) != creep(&g.ids, i))
                .collect(),
            &|i| {
                format!(
                    "{} ours {}, game {}",
                    self.at(i),
                    creep(&ours.ids, i),
                    creep(&g.ids, i)
                )
            },
        );
        check(
            "tile id of a tile without creep",
            (0..n)
                .filter(|&i| !creep(&ours.ids, i) && !creep(&g.ids, i) && ours.ids[i] != g.ids[i])
                .collect(),
            &|i| {
                format!(
                    "{} ours {:#x}, game {:#x}",
                    self.at(i),
                    ours.ids[i],
                    g.ids[i]
                )
            },
        );
        check(
            "creep original",
            (0..n)
                .filter(|&i| ours.originals[i] != g.originals[i])
                .collect(),
            &|i| {
                format!(
                    "{} ours {:#x}, game {:#x}",
                    self.at(i),
                    ours.originals[i],
                    g.originals[i]
                )
            },
        );
        check(
            "flags & 0xbfff0000",
            (0..n)
                .filter(|&i| (ours.flags[i] ^ g.flags[i]) & COMPARED != 0)
                .collect(),
            &|i| {
                format!(
                    "{} ours {:#010x}, game {:#010x}",
                    self.at(i),
                    ours.flags[i] & COMPARED,
                    g.flags[i] & COMPARED
                )
            },
        );
        out
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Completion {
    None,
    Before,
    After,
}

/// Check the creep spec against the init dump in `dir` of a game on the map in `replay`.
pub fn witness_creep_dir(dir: &Path, replay: &Path) -> Result<Vec<Claim>, String> {
    let world = World::load(dir, replay)?;
    let mut claims = vec![occupied_claim(&world)];
    let (ours, setup, _) = world.run(0, Completion::None);
    claims.push(Claim::new(
        "creep 3.1, 3.3: starting Hatchery set-up (finish, then set-up; no completion creep)",
        setup_outcome(&world, &ours),
    ));
    claims.push(seeds_claim(&world, &ours, setup));
    claims.push(Claim::new(
        "creep 3.3, 3.6: set-up draws (source 0x1A)",
        Outcome::Pass(draws(&world, setup)),
    ));
    claims.push(completion_claim(&world, setup));
    Ok(claims)
}

fn occupied_claim(world: &World) -> Claim {
    let bad: Vec<String> = (0..world.game.flags.len())
        .filter(|&i| (world.game.flags[i] & bit::OCCUPIED != 0) != world.occupied_now[i])
        .map(|i| {
            format!(
                "{} footprint {}, game {}",
                world.at(i),
                world.occupied_now[i],
                world.game.flags[i] & bit::OCCUPIED != 0
            )
        })
        .collect();
    let count = world.occupied_now.iter().filter(|&&o| o).count();
    let at_setup = world.occupied_at_setup.iter().filter(|&&o| o).count();
    let outcome = super::verdict(
        &bad,
        format!(
            "{count} occupied tiles equal the footprints of every building in the dump; {at_setup} \
             of them were occupied at the Hatchery's set-up (later: {})",
            if world.later_buildings.is_empty() {
                "none".to_string()
            } else {
                listed(&world.later_buildings, 4)
            }
        ),
    );
    Claim::new(
        "placement 1.8: occupied tiles at init are building footprints",
        outcome,
    )
}

fn setup_outcome(world: &World, ours: &Tiles) -> Outcome {
    let diffs = world.compare(ours);
    if !diffs.is_empty() {
        return Outcome::Fail(diffs.join("; "));
    }
    let g = &world.game;
    let creep = g.ids.iter().filter(|&&id| tile_has_creep(id)).count();
    let originals = g.originals.iter().filter(|&&o| o != 0).count();
    let shown = g
        .flags
        .iter()
        .zip(&g.ids)
        .filter(|&(&f, &id)| f & DISPLAY_CREEP != 0 && tile_has_creep(id))
        .count();
    Outcome::Pass(format!(
        "all {} tiles equal: {creep} creep tiles by group, {originals} non-zero originals, flag \
         bits 0xbfff0000 (creep, walkable, unwalkable, occupied, ...) and every other tile id; \
         not compared: the creep subtile, flag 0x40000000 (set on {shown} of the creep tiles in \
         the dump), megatiles and borders",
        g.ids.len()
    ))
}

fn seeds_claim(world: &World, first: &Tiles, setup: CreepSetup) -> Claim {
    let mut bad = Vec::new();
    for seed in SEEDS.into_iter().skip(1) {
        let (t, s, _) = world.run(seed, Completion::None);
        if &t != first || s != setup {
            bad.push(format!(
                "seed {seed:#x}: {:?}, {} tiles differ",
                s,
                (0..t.ids.len())
                    .filter(|&i| t.ids[i] != first.ids[i] || t.flags[i] != first.flags[i])
                    .count()
            ));
        }
    }
    Claim::new(
        "creep 7: growth to exhaustion reaches the same tiles whatever the draws",
        super::verdict(
            &bad,
            format!(
                "seeds {:x?} give identical tile ids, flags and originals, and {} grown tiles",
                SEEDS, setup.grown
            ),
        ),
    )
}

/// The draw count and where the ellipse's other tiles went.
fn draws(world: &World, setup: CreepSetup) -> String {
    let (x, y, _) = world.hatchery;
    // The state right after the set-up: one more step tells how it ended.
    let (mut t, _, _) = world.run_setup(0, Completion::None);
    let mut view = world.view(&mut t);
    let last = view.advance_unit_creep_spread(&mut Rng::new(0), HATCHERY, x, y);
    // Where the ellipse's tiles went. Only tiles of the scan rectangle are tested, as the game
    // does: the ellipse arithmetic wraps far from the centre. Eligibility does not change with
    // creep, so the final map answers for the start.
    let r = creep_area(HATCHERY, x, y, true, world.w, world.h).rect;
    let (mut inside, mut creep, mut occupied, mut ineligible, mut cut_off) = (0, 0, 0, 0, 0);
    for ty in r.top..=r.bottom {
        for tx in r.left..=r.right {
            if !in_creep_ellipse(tx, ty, x, y) {
                continue;
            }
            inside += 1;
            if view.has_creep(tx, ty) {
                creep += 1;
            } else if !view.is_eligible(tx, ty) {
                ineligible += 1;
            } else if view.is_occupied(tx, ty) {
                occupied += 1;
            } else {
                cut_off += 1;
            }
        }
    }
    let v = format!(
        "scan rectangle {r:?}; its ellipse tiles on the map: {inside}, of which {creep} creep, \
         {ineligible} ineligible, {occupied} eligible but occupied, {cut_off} eligible but not \
         8-connected to the creep"
    );
    format!(
        "{} draws = {} grown tiles; the {} footprint tiles and the last step ({}) draw nothing; \
         Hatchery at {:?} (player {}); {v}",
        setup.grown,
        setup.grown,
        setup.footprint,
        match last {
            SpreadResult::Exhausted => "0, nothing left",
            SpreadResult::Occupied => "2, an occupied candidate in the rectangle",
            SpreadResult::Placed => "1?! not exhausted",
        },
        (x, y),
        world.hatchery.2,
    )
}

/// What the completion creep would change, for the record: the binary shows the starting
/// Hatchery never gets it, and the draw count is where that would show.
fn completion_claim(world: &World, setup: CreepSetup) -> Claim {
    let mut parts = Vec::new();
    for (name, c) in [("before", Completion::Before), ("after", Completion::After)] {
        let (t, s, laid) = world.run(0, c);
        let diffs = world.compare(&t);
        parts.push(format!(
            "completion creep {name} the set-up: {laid} tiles laid, {} draws, tiles {}",
            s.grown,
            if diffs.is_empty() {
                "equal to the dump".to_string()
            } else {
                diffs.join("; ")
            }
        ));
    }
    Claim::new(
        "creep 3.3 (informational): the completion creep the starting Hatchery does not get",
        Outcome::Pass(format!(
            "set-up alone: {} draws; {}",
            setup.grown,
            parts.join("; ")
        )),
    )
}
