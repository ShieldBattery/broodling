//! Synthetic-map tests of the pure pieces. The real-map comparisons against the game's dumps
//! live in `broodling-oracle`.

use super::flags::{CREEP_ID_BIT, bit, megatile_flags};
use super::regions::{BOTTOM_GROUP, SPLIT_BASE, class};
use super::*;
use broodling_tiles::Tileset;

const W: u8 = 0x01;
const MID: u8 = 0x02;
const HIGH: u8 = 0x04;
const VIEW: u8 = 0x08;

/// Left two columns walkable, right two not.
const HALF: [u8; 16] = [W, W, 0, 0, W, W, 0, 0, W, W, 0, 0, W, W, 0, 0];
/// Walkable but for the top-left minitile... and two more: 13 walkable.
const MOSTLY: [u8; 16] = [0, 0, 0, W, W, W, W, W, W, W, W, W, W, W, W, W];

/// Megatile `i` uses pattern `i`; group `g` is megatile `g` in every subtile, so tile id
/// `g << 4` is megatile `g`.
static PATTERNS: [[u8; 16]; 7] = [
    [0; 16],
    [W; 16],
    [W | HIGH; 16],
    [W | MID; 16],
    HALF,
    MOSTLY,
    [W | VIEW; 16],
];
static MEGATILE_PATTERN: [u16; 7] = [0, 1, 2, 3, 4, 5, 6];
static GROUP_MEGATILES: [[u16; 16]; 8] = [
    [0; 16], [1; 16], [2; 16], [3; 16], [4; 16], [5; 16], [6; 16], [1; 16],
];
/// Group 7 carries every cv5 bit, to check which reach the tile flags.
static GROUP_FLAGS: [u16; 8] = [0, 0, 0, 0, 0, 0, 0, 0xffff];
static TEST: Tileset = Tileset {
    name: "test",
    group_flags: &GROUP_FLAGS,
    group_megatiles: &GROUP_MEGATILES,
    megatile_pattern: &MEGATILE_PATTERN,
    patterns: &PATTERNS,
};

const UNWALKABLE: u16 = 0x00;
const LOW: u16 = 0x10;
const HIGH_GROUND: u16 = 0x20;
const HALF_TILE: u16 = 0x40;

/// Build a map from rows of tile ids.
fn build(rows: &[&[u16]]) -> Terrain {
    let tiles: Vec<u16> = rows.iter().flat_map(|r| r.iter().copied()).collect();
    let map = MapTiles {
        width: rows[0].len() as u16,
        height: rows.len() as u16,
        tileset: 0,
        tiles: &tiles,
    };
    Terrain::build_with(&map, &TEST).expect("builds")
}

fn filled(width: usize, height: usize, id: u16) -> Vec<Vec<u16>> {
    vec![vec![id; width]; height]
}

fn build_vec(rows: &[Vec<u16>]) -> Terrain {
    build(&rows.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

#[test]
fn megatile_flags_follow_minitile_counts() {
    assert_eq!(megatile_flags(&[0; 16]), bit::UNWALKABLE);
    assert_eq!(megatile_flags(&[W; 16]), bit::WALKABLE);
    // 13 walkable is walkable and partial; 8 is unwalkable and partial.
    assert_eq!(
        megatile_flags(&MOSTLY),
        bit::WALKABLE | bit::PARTIALLY_WALKABLE
    );
    assert_eq!(
        megatile_flags(&HALF),
        bit::UNWALKABLE | bit::PARTIALLY_WALKABLE
    );
    let mut twelve = [W; 16];
    twelve[..4].fill(0);
    assert_eq!(
        megatile_flags(&twelve),
        bit::UNWALKABLE | bit::PARTIALLY_WALKABLE
    );
    // Height: 12 high is high; 11 high plus 1 mid is middle; 11 mid is neither.
    let mut h = [W | HIGH; 16];
    assert_eq!(megatile_flags(&h), bit::WALKABLE | bit::HIGH);
    h[..5].fill(W | MID);
    assert_eq!(megatile_flags(&h), bit::WALKABLE | bit::MIDDLE);
    let mut m = [W; 16];
    m[..11].fill(W | MID);
    assert_eq!(megatile_flags(&m), bit::WALKABLE);
    let mut v = [W; 16];
    v[7] |= VIEW;
    assert_eq!(megatile_flags(&v), bit::WALKABLE | bit::BLOCKS_VIEW);
}

#[test]
fn tile_takes_cv5_bits_except_the_derived_ones() {
    let (id, megatile, f) = flags::tile(&TEST, 0x70);
    assert_eq!((id, megatile), (0x70, 1));
    // cv5 0xffff & 0xd8fa, shifted up, over the megatile's own flags.
    assert_eq!(f, 0xd8fa_0000 | bit::WALKABLE);
}

#[test]
fn creep_bit_and_bad_group() {
    let (id, megatile, f) = flags::tile(&TEST, LOW | CREEP_ID_BIT);
    assert_eq!((id, megatile), (LOW | CREEP_ID_BIT, 1 | CREEP_ID_BIT));
    assert_eq!(f, bit::WALKABLE | bit::CREEP);
    // Group 8 does not exist: the id becomes 0x20 (group 2), creep bit and all.
    let (id, megatile, f) = flags::tile(&TEST, 0x80 | CREEP_ID_BIT);
    assert_eq!((id, megatile), (0x20, 2));
    assert_eq!(f, bit::WALKABLE | bit::HIGH);
}

#[test]
fn bottom_strip_is_blanked() {
    let t = build_vec(&filled(12, 4, LOW));
    let f = |x: usize, y: usize| t.tile_flags()[y * 12 + x];
    for x in 0..12 {
        assert_eq!(f(x, 3), bit::UNBUILDABLE, "last row, x {x}");
        let corner = !(5..7).contains(&x);
        let expect = if corner {
            bit::UNBUILDABLE
        } else {
            bit::WALKABLE
        };
        assert_eq!(f(x, 2), expect, "second-to-last row, x {x}");
    }
    assert_eq!(f(0, 1), bit::WALKABLE);
}

#[test]
fn errors() {
    let tiles = [LOW; 4];
    let map = |w, h, tileset| MapTiles {
        width: w,
        height: h,
        tileset,
        tiles: &tiles,
    };
    assert_eq!(
        Terrain::build(&map(2, 2, 8)).unwrap_err(),
        TerrainError::BadTileset
    );
    assert_eq!(
        Terrain::build(&map(0, 2, 0)).unwrap_err(),
        TerrainError::BadDimensions
    );
    assert_eq!(
        Terrain::build(&map(4, 2, 0)).unwrap_err(),
        TerrainError::TileCount
    );
}

/// Every tile belongs to exactly one live region, counts and bounds agree with the tile map,
/// and neighbour lists are symmetric, walkable first, without duplicates.
fn check_invariants(t: &Terrain) {
    let r = t.regions();
    let (w, h) = (usize::from(t.width()), usize::from(t.height()));
    let mut counts = vec![0u16; r.regions().len()];
    for y in 0..h {
        for x in 0..w {
            let e = r.tile_entry(x, y);
            let ids = match e.checked_sub(SPLIT_BASE) {
                None => vec![e],
                Some(s) => {
                    let s = r.splits()[usize::from(s)];
                    vec![s.walkable, s.unwalkable]
                }
            };
            if e < SPLIT_BASE {
                counts[usize::from(e)] += 1;
            }
            for id in ids {
                let reg = &r.regions()[usize::from(id)];
                let (px, py) = (x as i16 * 32, y as i16 * 32);
                if e < SPLIT_BASE {
                    assert!(
                        reg.area.left <= px && px + 32 <= reg.area.right,
                        "region {id} x"
                    );
                    assert!(
                        reg.area.top <= py && py + 32 <= reg.area.bottom,
                        "region {id} y"
                    );
                }
            }
        }
    }
    for (id, reg) in r.regions().iter().enumerate() {
        let id = id as u16;
        assert!(reg.tile_count > 0, "region {id} is empty");
        let n = r.neighbours(id);
        let ground = r.ground_neighbours(id).len();
        for (i, &nb) in n.iter().enumerate() {
            assert_ne!(nb, id);
            assert_eq!(n.iter().filter(|&&x| x == nb).count(), 1, "duplicate {nb}");
            let walkable = r.regions()[usize::from(nb)].is_walkable();
            assert_eq!(
                walkable,
                i < ground,
                "region {id} neighbour {nb} out of place"
            );
        }
        if r.ignored_neighbours(id) == 1 {
            assert_eq!(n.last(), Some(&0));
        }
    }
    // Tile counts were taken before the split pass, so a split tile still counts for the region
    // its tile was in; together they cover the map once.
    let total: usize = r.regions().iter().map(|g| usize::from(g.tile_count)).sum();
    assert_eq!(total, w * h);
    for (id, &c) in counts.iter().enumerate() {
        assert!(c <= r.regions()[id].tile_count, "region {id}");
    }
}

#[test]
fn open_ground_is_one_group_above_the_bottom_region() {
    let t = build_vec(&filled(20, 12, LOW));
    check_invariants(&t);
    let r = t.regions();
    let bottom = &r.regions()[0];
    assert_eq!(
        (bottom.class, bottom.group, bottom.tile_count),
        (class::UNWALKABLE, BOTTOM_GROUP, 20)
    );
    assert_eq!(
        bottom.area,
        Rect {
            left: 0,
            top: 11 * 32,
            right: 20 * 32,
            bottom: 12 * 32
        }
    );
    let walkable: Vec<_> = r.regions().iter().filter(|g| g.is_walkable()).collect();
    assert!(walkable.len() > 1);
    assert!(
        walkable
            .iter()
            .all(|g| g.class == class::LOW && g.group == walkable[0].group)
    );
    assert_eq!(r.group_at(10, 10), r.group_at(600, 300));
}

#[test]
fn a_wall_separates_groups() {
    let mut rows = filled(20, 12, LOW);
    for row in &mut rows {
        row[10] = UNWALKABLE;
    }
    let t = build_vec(&rows);
    check_invariants(&t);
    let r = t.regions();
    assert_ne!(r.group_at(16, 16), r.group_at(20 * 32 - 16, 16));
    let wall = r.region_at(10 * 32 + 16, 16);
    assert_eq!(r.regions()[usize::from(wall)].class, class::UNWALKABLE);
    // The wall's group is its own, not region 0's, though its foot borders region 0, which is
    // listed last and ignored.
    assert_ne!(r.regions()[usize::from(wall)].group, BOTTOM_GROUP);
    let foot = r.region_at(10 * 32 + 16, 10 * 32 + 16);
    assert_eq!(r.neighbours(foot).last(), Some(&0));
    assert_eq!(r.ignored_neighbours(foot), 1);
}

#[test]
fn heights_are_separate_classes() {
    let mut rows = filled(16, 12, LOW);
    for row in &mut rows[..5] {
        row.fill(HIGH_GROUND);
    }
    let t = build_vec(&rows);
    check_invariants(&t);
    let r = t.regions();
    let high = r.region_at(16, 16);
    let low = r.region_at(16, 8 * 32);
    assert_eq!(r.regions()[usize::from(high)].class, class::HIGH);
    assert_eq!(r.regions()[usize::from(low)].class, class::LOW);
    // Different classes, but touching walkable regions are still one group.
    assert_eq!(r.group_at(16, 16), r.group_at(16, 8 * 32));
}

#[test]
fn partial_tiles_split_by_minitile() {
    let mut rows = filled(16, 12, LOW);
    for row in &mut rows {
        row[8] = HALF_TILE;
        row[9] = UNWALKABLE;
    }
    let t = build_vec(&rows);
    check_invariants(&t);
    let r = t.regions();
    let entry = r.tile_entry(8, 2);
    assert!(entry >= SPLIT_BASE);
    let s = r.splits()[usize::from(entry - SPLIT_BASE)];
    // HALF: columns 2 and 3 unwalkable.
    assert_eq!(s.mask, 0xcccc);
    let (x, y) = (8 * 32, 2 * 32);
    assert_eq!(r.region_at(x + 4, y + 4), s.walkable);
    assert_eq!(r.region_at(x + 20, y + 4), s.unwalkable);
    assert!(r.regions()[usize::from(s.walkable)].is_walkable());
    assert!(!r.regions()[usize::from(s.unwalkable)].is_walkable());
    assert_eq!(s.unwalkable, r.region_at(9 * 32, y));
    // Point walkability follows the minitiles too.
    assert!(t.is_walkable(x + 15, y));
    assert!(!t.is_walkable(x + 16, y));
}

#[test]
fn walkability_prefers_creep_then_partial_then_flag() {
    let mut rows = filled(8, 6, LOW);
    rows[1][1] = UNWALKABLE | CREEP_ID_BIT;
    rows[1][2] = HALF_TILE;
    rows[1][3] = UNWALKABLE;
    let t = build_vec(&rows);
    assert!(t.is_walkable(32 + 31, 32));
    assert!(t.is_walkable(64, 32));
    assert!(!t.is_walkable(64 + 16, 32));
    assert!(!t.is_walkable(96, 32));
    assert!(t.is_walkable(0, 0));
}

#[test]
fn contours_ring_a_hole() {
    let mut rows = filled(16, 12, LOW);
    rows[3][5] = UNWALKABLE;
    let t = build_vec(&rows);
    let c = t.contours();
    for side in 0..4 {
        let s = c.side(side);
        assert!(
            s.windows(2)
                .all(|p| (p[0].pos, p[0].from) < (p[1].pos, p[1].from))
        );
        assert!(
            s.iter()
                .all(|e| usize::from(e.side) == side && e.from <= e.to)
        );
    }
    // The hole is pixels x 160..=191, y 96..=127. An 8-pixel box around x = 176 clears it from
    // below at y = 136 but not at 135, and from above at y = 87 but not at 88.
    let b = [8, 8, 8, 8];
    assert!(c.box_is_clear(176, 136, b));
    assert!(!c.box_is_clear(176, 135, b));
    assert!(c.box_is_clear(176, 87, b));
    assert!(!c.box_is_clear(176, 88, b));
    // And from the sides.
    assert!(c.box_is_clear(151, 112, b));
    assert!(!c.box_is_clear(152, 112, b));
    assert!(c.box_is_clear(200, 112, b));
    assert!(!c.box_is_clear(199, 112, b));
    // Open ground and the map edge.
    assert!(c.box_is_clear(300, 200, b));
    assert!(!c.box_is_clear(7, 200, b));
    assert!(c.box_is_clear(8, 200, b));
}

#[test]
fn queries_on_a_real_tileset() {
    // Badlands group 2 subtile 0 is megatile 1, fully walkable.
    let tiles = vec![0x20u16; 64 * 64];
    let map = MapTiles {
        width: 64,
        height: 64,
        tileset: 0,
        tiles: &tiles,
    };
    let t = Terrain::build(&map).expect("builds");
    check_invariants(&t);
    assert!(t.is_walkable(1000, 1000));
    assert!(t.regions().regions().len() < 5000);
}
