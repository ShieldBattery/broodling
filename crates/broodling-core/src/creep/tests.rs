//! Synthetic-map tests of creep growth and placement. The real-game witness is in
//! `broodling-oracle`.

mod recession;

use super::*;
use crate::terrain::{MapTiles, Terrain};
use broodling_tiles::minitile::WALKABLE as W;

const HALF: [u8; 16] = [W, W, 0, 0, W, W, 0, 0, W, W, 0, 0, W, W, 0, 0];
static PATTERNS: [[u8; 16]; 3] = [[0; 16], [W; 16], HALF];
static MEGATILE_PATTERN: [u16; 3] = [0, 1, 2];
static GROUP_MEGATILES: [[u16; 16]; 6] = [[0; 16], [1; 16], [1; 16], [1; 16], [2; 16], [0; 16]];
/// Group 1 is creep (cv5 0x40), as in every real tileset that has creep; group 3 is unbuildable.
static GROUP_FLAGS: [u16; 6] = [0, 0x40, 0, 0x80, 0, 0];
static TEST: Tileset = Tileset {
    name: "test",
    group_flags: &GROUP_FLAGS,
    group_megatiles: &GROUP_MEGATILES,
    megatile_pattern: &MEGATILE_PATTERN,
    patterns: &PATTERNS,
};

/// Walkable, buildable ground; subtile 3 so a stored original is recognizably the map's.
const GROUND: u16 = 0x23;
const UNBUILDABLE: u16 = 0x30;
const PARTIAL: u16 = 0x40;
/// Unwalkable but buildable and not partial: eligible.
const CLIFF: u16 = 0x50;

const HATCHERY: UnitId = UnitId(0x83);
const HIVE: UnitId = UnitId(0x85);
const SPAWNING_POOL: UnitId = UnitId(0x8e);
const CREEP_COLONY: UnitId = UnitId(0x8f);
const EXTRACTOR: UnitId = UnitId(0x95);

/// A map's creep arrays, owned.
struct Map {
    w: u16,
    h: u16,
    flags: Vec<u32>,
    ids: Vec<u16>,
    originals: Vec<u16>,
    receding: RecedingCreep,
}

impl Map {
    /// A `w` by `h` map of `GROUND` with `tiles` set to the given ids, its flags derived by the
    /// terrain (bottom strip included).
    fn new(w: u16, h: u16, tiles: &[((i32, i32), u16)]) -> Self {
        let mut ids = vec![GROUND; usize::from(w) * usize::from(h)];
        for &((x, y), id) in tiles {
            ids[y as usize * usize::from(w) + x as usize] = id;
        }
        let map = MapTiles {
            width: w,
            height: h,
            tileset: 0,
            tiles: &ids,
        };
        let t = Terrain::build_with(&map, &TEST).expect("builds");
        Self {
            w,
            h,
            flags: t.tile_flags().to_vec(),
            ids: t.tile_ids().to_vec(),
            originals: vec![0; ids.len()],
            receding: RecedingCreep::default(),
        }
    }

    fn view(&mut self) -> CreepMap<'_> {
        CreepMap::new(
            &mut self.flags,
            &mut self.ids,
            &mut self.originals,
            self.w,
            self.h,
            &TEST,
            &mut self.receding,
        )
    }

    fn i(&self, x: i32, y: i32) -> usize {
        y as usize * usize::from(self.w) + x as usize
    }

    fn set_flag(&mut self, x: i32, y: i32, f: u32) {
        let i = self.i(x, y);
        self.flags[i] |= f;
    }

    fn creep(&self) -> Vec<(i32, i32)> {
        let w = i32::from(self.w);
        (0..self.ids.len() as i32)
            .filter(|&i| tile_has_creep(self.ids[i as usize]))
            .map(|i| (i % w, i / w))
            .collect()
    }
}

/// Pixel center of a tile.
const fn center(tx: i32, ty: i32) -> (i32, i32) {
    (tx * 32 + 16, ty * 32 + 16)
}

/// The pixel position of a 128 by 96 building whose footprint starts at tile `(tx, ty)`.
const fn hatchery_at(tx: i32, ty: i32) -> (i32, i32) {
    (tx * 32 + 64, ty * 32 + 48)
}

fn grow(m: &mut Map, rng: &mut Rng, t: UnitId, (x, y): (i32, i32)) -> SpreadResult {
    m.view().advance_unit_creep_spread(rng, t, x, y)
}

#[test]
fn creep_is_the_group_not_the_id() {
    for id in 0x10..=0x1f {
        assert!(tile_has_creep(id) && tile_has_creep(id | 0x8000));
    }
    for id in [0x00, 0x0f, 0x20, 0x110, 0x8000, 0x8020] {
        assert!(!tile_has_creep(id), "{id:#x}");
    }
}

#[test]
fn who_spreads_and_who_requires() {
    for (t, done, open) in [
        (0x83, true, false),
        (0x8f, true, false),
        (0x84, true, true),
        (0x85, true, true),
        (0x90, true, true),
        (0x92, true, true),
        (0x8e, false, false),
        (0x95, false, false),
        (0x6a, false, false),
    ] {
        assert_eq!(spreads_creep(UnitId(t), true), done, "{t:#x}");
        assert_eq!(spreads_creep(UnitId(t), false), open, "{t:#x}");
    }
    assert!(requires_creep(SPAWNING_POOL) && requires_creep(CREEP_COLONY));
    assert!(!requires_creep(HATCHERY) && !requires_creep(EXTRACTOR));
}

#[test]
fn ellipse_is_25dx2_plus_64dy2() {
    for ty in -20..20 {
        for tx in -20..20 {
            let (dx, dy) = (i64::from(tx) * 32 + 16 - 37, i64::from(ty) * 32 + 16 - 301);
            let want = 25 * dx * dx + 64 * dy * dy <= 25 * 320 * 320;
            assert_eq!(in_creep_ellipse(tx, ty, 37, 301), want, "({tx}, {ty})");
        }
    }
    // creep.md 3.3: around a Hatchery the ellipse holds 200 tiles.
    let (x, y) = hatchery_at(20, 20);
    let n = (0..40)
        .flat_map(|ty| (0..40).map(move |tx| (tx, ty)))
        .filter(|&(tx, ty)| in_creep_ellipse(tx, ty, x, y))
        .count();
    assert_eq!(n, 200);
}

#[test]
fn area_clamps_the_low_edge_first() {
    let rect = |t, x, y, w, h| creep_area(t, x, y, true, w, h).rect;
    let r = |left, top, right, bottom| TileRect {
        left,
        top,
        right,
        bottom,
    };
    // In the middle: 320 and 200 pixels each way, truncated.
    assert_eq!(rect(HIVE, 1000, 1000, 64, 64), r(21, 25, 41, 37));
    // Low edges negative: clamped to 0, high edges left alone even past the map.
    assert_eq!(rect(HIVE, 100, 100, 10, 8), r(0, 0, 13, 9));
    // High edges clamped when the low edge is not negative.
    assert_eq!(rect(HIVE, 500, 250, 20, 10), r(5, 1, 19, 9));
    // (300 - 320) / 32 truncates to 0, not -1, so the right edge is clamped; at 280 it is -1.
    assert_eq!(rect(HIVE, 300, 1000, 15, 64).right, 14);
    assert_eq!(rect(HIVE, 280, 1000, 15, 64).right, 18);
    // Not spreading: the placement footprint (Spawning Pool 96 by 64, centered on tile 11, 6 at
    // `x / 32 - (96 / 32) / 2`), no ellipse.
    let a = creep_area(SPAWNING_POOL, 11 * 32 + 16, 6 * 32, true, 64, 64);
    assert_eq!((a.rect, a.ellipse), (r(10, 5, 12, 6), false));
    // A Hatchery spreads only completed.
    assert!(creep_area(HATCHERY, 1000, 1000, true, 64, 64).ellipse);
    assert!(!creep_area(HATCHERY, 1000, 1000, false, 64, 64).ellipse);
}

#[test]
fn placing_creep_rewrites_id_original_and_walkability() {
    let mut m = Map::new(8, 8, &[((3, 3), CLIFF)]);
    let i = m.i(3, 3);
    m.flags[i] |= 0xffff | bit::OCCUPIED;
    let before = m.flags[i];
    assert_eq!(before & RETILED_BITS, bit::UNWALKABLE);
    m.view().place(i);
    assert_eq!((m.ids[i], m.originals[i]), (CREEP_TILE_ID, CLIFF));
    assert_eq!(m.flags[i] & RETILED_BITS, bit::WALKABLE | bit::CREEP);
    assert_eq!(m.flags[i] & !RETILED_BITS, before & !RETILED_BITS);
    // A second placement keeps the first original.
    m.view().place(i);
    assert_eq!(m.originals[i], CLIFF);
}

const RETILED_BITS: u32 = bit::WALKABLE | bit::UNWALKABLE | bit::CREEP;

/// creep.md 5: a tileset whose creep group is empty (Installation) loses the creep flag and
/// becomes unwalkable where creep is placed, while the creep module sees creep.
#[test]
fn empty_creep_group_clears_the_flag() {
    static EMPTY: [u16; 6] = [0; 6];
    static INSTALL_LIKE: Tileset = Tileset {
        name: "install-like",
        group_flags: &EMPTY,
        group_megatiles: &[[0; 16], [0; 16], [1; 16], [1; 16], [2; 16], [0; 16]],
        megatile_pattern: &MEGATILE_PATTERN,
        patterns: &PATTERNS,
    };
    let f = retile(bit::WALKABLE | bit::CREEP, &INSTALL_LIKE, CREEP_TILE_ID);
    assert_eq!(f, bit::UNWALKABLE);
}

#[test]
fn eligibility() {
    let mut m = Map::new(
        10,
        10,
        &[
            ((1, 1), PARTIAL),
            ((2, 1), UNBUILDABLE),
            ((3, 2), UNBUILDABLE),
            ((4, 1), CLIFF),
        ],
    );
    // The bottom strip: last row and its neighbors are unbuildable. Make one bottom-row tile
    // buildable to see that the tile below is not tested there.
    let i = m.i(7, 9);
    m.flags[i] &= !bit::UNBUILDABLE;
    let v = m.view();
    assert!(!v.is_eligible(1, 1), "partially walkable");
    assert!(!v.is_eligible(2, 1), "unbuildable");
    assert!(!v.is_eligible(3, 1), "unbuildable below");
    assert!(v.is_eligible(4, 1), "unwalkable but buildable");
    assert!(v.is_eligible(5, 1));
    assert!(!v.is_eligible(7, 8), "unbuildable itself (bottom strip)");
    assert!(v.is_eligible(7, 9), "bottom row: nothing below to test");
    assert!(!v.is_eligible(-1, 0) && !v.is_eligible(10, 0));
}

#[test]
fn candidate_conditions_in_their_order() {
    // Every tile tested touches the creep tile at (10, 10), so only its own condition can
    // reject it.
    let mut m = Map::new(
        32,
        24,
        &[
            ((10, 10), CREEP_TILE_ID),
            ((11, 10), CREEP_TILE_ID),
            ((9, 9), PARTIAL),
            ((10, 9), UNBUILDABLE),
            ((9, 12), UNBUILDABLE),
        ],
    );
    m.set_flag(11, 11, bit::OCCUPIED);
    // Occupied with no creep neighbor and outside the ellipse still counts as occupied.
    m.set_flag(1, 5, bit::OCCUPIED);
    let (x, y) = center(10, 10);
    let area = creep_area(HIVE, x, y, true, 32, 24);
    let c = |m: &mut Map, tx, ty, area: &CreepArea| match m.view().candidate(tx, ty, area, x, y) {
        Candidate::Skip => -1,
        Candidate::Occupied => -2,
        Candidate::Neighbors(n) => i32::from(n),
    };
    assert!(!in_creep_ellipse(1, 5, x, y));
    assert_eq!(c(&mut m, 11, 10, &area), -1, "has creep");
    assert_eq!(c(&mut m, 9, 9, &area), -1, "partially walkable");
    assert_eq!(c(&mut m, 10, 9, &area), -1, "unbuildable");
    assert_eq!(c(&mut m, 9, 11, &area), -1, "unbuildable below");
    assert_eq!(c(&mut m, 11, 11, &area), -2, "occupied");
    assert_eq!(
        c(&mut m, 1, 5, &area),
        -2,
        "occupied, no neighbors, outside the ellipse"
    );
    assert_eq!(c(&mut m, 9, 10, &area), 1);
    assert_eq!(c(&mut m, 11, 9, &area), 2);
    assert_eq!(c(&mut m, 13, 13, &area), -1, "no creep neighbor");
    // Outside the ellipse: a creep tile at its edge, a neighbor beyond.
    let i = m.i(20, 10);
    m.ids[i] = CREEP_TILE_ID;
    assert!(in_creep_ellipse(20, 10, x, y) && !in_creep_ellipse(21, 10, x, y));
    assert_eq!(c(&mut m, 21, 10, &area), -1, "outside the ellipse");
    // The same tile is a candidate of a footprint area, which has no ellipse test.
    let foot = CreepArea {
        ellipse: false,
        ..area
    };
    assert_eq!(c(&mut m, 21, 10, &foot), 1);
}

/// The 8 neighbors of a lone creep tile, in scan order, are the candidates; the pick is
/// `(r >> 4) % 8`.
#[test]
fn pick_is_r_shifted_mod_count_in_scan_order() {
    let order = [
        (9, 9),
        (10, 9),
        (11, 9),
        (9, 10),
        (11, 10),
        (9, 11),
        (10, 11),
        (11, 11),
    ];
    let mut seen = [false; 8];
    for seed in 0..64 {
        let mut m = Map::new(32, 24, &[((10, 10), CREEP_TILE_ID)]);
        let mut rng = Rng::new(seed);
        let r = u32::from(rng.clone().draw());
        assert_eq!(
            grow(&mut m, &mut rng, HIVE, center(10, 10)),
            SpreadResult::Placed
        );
        let k = ((r >> 4) % 8) as usize;
        seen[k] = true;
        assert_eq!(m.creep(), sorted(&[(10, 10), order[k]]), "seed {seed}");
        let mut after = Rng::new(seed);
        after.draw();
        assert_eq!(rng, after, "exactly one draw");
    }
    assert!(seen.iter().all(|&s| s), "every index reached");
}

fn sorted(tiles: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut v = tiles.to_vec();
    v.sort_by_key(|&(x, y)| (y, x));
    v
}

#[test]
fn most_creep_neighbors_wins() {
    // (11, 9), (11, 10) and (11, 11) each touch both creep tiles.
    let both = [(11, 9), (11, 10), (11, 11)];
    for seed in 0..32 {
        let mut m = Map::new(
            32,
            24,
            &[((10, 10), CREEP_TILE_ID), ((12, 10), CREEP_TILE_ID)],
        );
        let mut rng = Rng::new(seed);
        let r = u32::from(rng.clone().draw());
        grow(&mut m, &mut rng, HIVE, center(11, 10));
        let k = ((r >> 4) % 3) as usize;
        assert_eq!(
            m.creep(),
            sorted(&[(10, 10), (12, 10), both[k]]),
            "seed {seed}"
        );
    }
}

#[test]
fn results_and_no_draw_without_a_placement() {
    let pos = center(10, 10);
    // Nothing with creep at all: 0, no draw.
    let mut m = Map::new(32, 24, &[]);
    let mut rng = Rng::new(7);
    assert_eq!(grow(&mut m, &mut rng, HIVE, pos), SpreadResult::Exhausted);
    assert_eq!(rng, Rng::new(7));
    // An occupied eligible tile without creep anywhere in the rectangle: 2, no draw.
    m.set_flag(1, 5, bit::OCCUPIED);
    assert_eq!(grow(&mut m, &mut rng, HIVE, pos), SpreadResult::Occupied);
    assert_eq!(rng, Rng::new(7));
    // An occupied tile that already has creep, or is ineligible, does not count.
    let mut m = Map::new(32, 24, &[((1, 5), CREEP_TILE_ID), ((2, 5), PARTIAL)]);
    m.set_flag(1, 5, bit::OCCUPIED);
    m.set_flag(2, 5, bit::OCCUPIED);
    // (1, 5) has creep: its neighbors outside the ellipse are no candidates either.
    assert!(!in_creep_ellipse(0, 4, pos.0, pos.1));
    assert_eq!(grow(&mut m, &mut rng, HIVE, pos), SpreadResult::Exhausted);
    assert_eq!(rng, Rng::new(7));
    // A placement beats an occupied tile: 1.
    let mut m = Map::new(32, 24, &[((10, 10), CREEP_TILE_ID)]);
    m.set_flag(3, 5, bit::OCCUPIED);
    assert_eq!(grow(&mut m, &mut rng, HIVE, pos), SpreadResult::Placed);
}

#[test]
fn set_up_footprint_then_growth_to_exhaustion() {
    let foot = (12, 8);
    let pos = hatchery_at(foot.0, foot.1);
    let footprint: Vec<(i32, i32)> = (8..11)
        .flat_map(|y| (12..16).map(move |x| (x, y)))
        .collect();
    let mut finals = Vec::new();
    for seed in [0, 1, 0xdead_beef] {
        // The footprint is occupied (the building exists) and one tile already has creep.
        let mut m = Map::new(32, 24, &[((13, 9), CREEP_TILE_ID)]);
        for &(x, y) in &footprint {
            m.set_flag(x, y, bit::OCCUPIED);
        }
        let mut rng = Rng::new(seed);
        let s = m
            .view()
            .initialize_unit_creep_spread(&mut rng, HIVE, pos.0, pos.1);
        // Every footprint tile, occupied or already creep; then the rest of the open ellipse.
        assert_eq!(
            s,
            CreepSetup {
                footprint: 12,
                grown: 188
            }
        );
        let i = m.i(13, 9);
        assert_eq!(
            m.originals[i], CREEP_TILE_ID,
            "creep with no original stores itself"
        );
        let mut want = Rng::new(seed);
        for _ in 0..188 {
            want.draw();
        }
        assert_eq!(rng, want, "one draw per grown tile, none for the last step");
        let creep = m.creep();
        assert!(
            creep
                .iter()
                .all(|&(x, y)| in_creep_ellipse(x, y, pos.0, pos.1))
        );
        finals.push(creep);
    }
    assert!(
        finals.windows(2).all(|w| w[0] == w[1]),
        "final set independent of the draws"
    );
}

#[test]
fn growth_stops_at_ineligible_and_occupied_tiles() {
    // A wall of unbuildable tiles at x = 18 cuts the ellipse; an occupied block sits inside it.
    let wall: Vec<((i32, i32), u16)> = (0..22).map(|y| ((18, y), UNBUILDABLE)).collect();
    let mut m = Map::new(40, 24, &wall);
    for (x, y) in [(10, 5), (11, 5)] {
        m.set_flag(x, y, bit::OCCUPIED);
    }
    let pos = hatchery_at(12, 8);
    let mut rng = Rng::new(3);
    let s = m
        .view()
        .initialize_unit_creep_spread(&mut rng, HIVE, pos.0, pos.1);
    let creep = m.creep();
    assert_eq!(s.grown as usize + 12, creep.len());
    assert!(creep.iter().all(|&(x, _)| x < 18));
    assert!(!creep.contains(&(10, 5)) && !creep.contains(&(11, 5)));
    // The occupied tiles are left over: the next step reports 2 and draws nothing.
    let before = rng;
    assert_eq!(grow(&mut m, &mut rng, HIVE, pos), SpreadResult::Occupied);
    assert_eq!(rng, before);
}

#[test]
fn hatchery_completion_lays_36_tiles() {
    let (tx, ty) = (12, 8);
    let pos = hatchery_at(tx, ty);
    let mut m = Map::new(32, 24, &[]);
    let footprint: Vec<(i32, i32)> = (ty..ty + 3)
        .flat_map(|y| (tx..tx + 4).map(move |x| (x, y)))
        .collect();
    for &(x, y) in &footprint {
        m.set_flag(x, y, bit::OCCUPIED);
    }
    assert_eq!(
        m.view().place_creep_spreading_unit(HATCHERY, pos.0, pos.1),
        36
    );
    let creep = m.creep();
    let mut want = Vec::new();
    for y in ty - 1..=ty + 3 {
        for x in tx - 2..=tx + 5 {
            if !((x == tx - 2 || x == tx + 5) && (y == ty - 1 || y == ty + 3)) {
                want.push((x, y));
            }
        }
    }
    assert_eq!(creep, want);
    // The footprint is occupied again; nothing else is.
    for (i, f) in m.flags.iter().enumerate() {
        let at = (i as i32 % 32, i as i32 / 32);
        assert_eq!(f & bit::OCCUPIED != 0, footprint.contains(&at), "{at:?}");
    }
}

#[test]
fn completion_skips_occupied_and_ineligible_tiles_but_not_its_own() {
    let (tx, ty) = (12, 8);
    let pos = hatchery_at(tx, ty);
    let mut m = Map::new(32, 24, &[((tx - 1, ty), PARTIAL)]);
    // Another building's tile inside the rectangle; the Hatchery's own footprint is not marked
    // at all, yet ends up occupied.
    m.set_flag(tx + 5, ty + 1, bit::OCCUPIED);
    assert_eq!(
        m.view().place_creep_spreading_unit(HATCHERY, pos.0, pos.1),
        34
    );
    assert!(!m.creep().contains(&(tx + 5, ty + 1)));
    assert!(!m.creep().contains(&(tx - 1, ty)));
    let i = m.i(tx, ty);
    assert!(m.flags[i] & bit::OCCUPIED != 0);
}

#[test]
fn completion_footprints_of_other_types() {
    // Creep Colony (64 by 64, spreads completed): its footprint.
    let mut m = Map::new(32, 24, &[]);
    assert_eq!(
        m.view()
            .place_creep_spreading_unit(CREEP_COLONY, 10 * 32 + 32, 5 * 32 + 32),
        4
    );
    assert_eq!(m.creep(), vec![(10, 5), (11, 5), (10, 6), (11, 6)]);
    // Extractor (128 by 64, neither spreads nor requires creep): its footprint.
    let mut m = Map::new(32, 24, &[]);
    assert_eq!(
        m.view()
            .place_creep_spreading_unit(EXTRACTOR, 10 * 32 + 64, 5 * 32 + 32),
        8
    );
    // Spawning Pool requires creep and does not spread: nothing, occupied untouched.
    let mut m = Map::new(32, 24, &[]);
    m.set_flag(10, 5, bit::OCCUPIED);
    let flags = m.flags.clone();
    assert_eq!(
        m.view()
            .place_creep_spreading_unit(SPAWNING_POOL, 10 * 32 + 48, 5 * 32 + 32),
        0
    );
    assert_eq!(m.flags, flags);
}
