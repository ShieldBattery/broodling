mod cache;

use super::*;
use broodling_rules::{OrderId, UnitId};
use std::collections::BTreeSet;

/// vision.md 1.6: `half[|dy|]` per range.
const HALF: [&[i32]; RANGES] = [
    &[1, 1],
    &[2, 2, 1],
    &[3, 3, 2, 1],
    &[4, 4, 3, 3, 1],
    &[5, 5, 5, 4, 3, 2],
    &[6, 6, 6, 5, 4, 3, 2],
    &[7, 7, 7, 6, 6, 5, 4, 2],
    &[8, 8, 8, 7, 7, 6, 5, 4, 2],
    &[9, 9, 9, 8, 8, 7, 7, 6, 4, 2],
    &[10, 10, 10, 10, 9, 9, 8, 7, 6, 5, 3],
    &[11, 11, 11, 11, 10, 10, 9, 8, 8, 6, 5, 3],
    &[12, 12, 12, 12, 11, 11, 10, 10, 9, 8, 7, 5, 3],
];

const COUNTS: [usize; RANGES] = [9, 21, 37, 61, 97, 129, 177, 221, 277, 349, 413, 489];

type Set = BTreeSet<(i32, i32)>;

fn shape_from_half(r: usize) -> Set {
    let mut s = Set::new();
    for (dy, &half) in HALF[r].iter().enumerate() {
        let dy = dy as i32;
        for dx in -half..=half {
            s.insert((dx, dy));
            s.insert((dx, -dy));
        }
    }
    s
}

fn entry_set(r: usize) -> Set {
    SIGHT_TABLES[r]
        .entries()
        .iter()
        .map(|e| (i32::from(e.dx), i32::from(e.dy)))
        .collect()
}

#[test]
fn shapes_match_the_spec_table() {
    for r in 0..RANGES {
        assert_eq!(SIGHT_TABLES[r].entries().len(), COUNTS[r], "range {r}");
        assert_eq!(entry_set(r), shape_from_half(r), "range {r}");
        // A range r mask reaches r + 1 tiles from the origin.
        assert_eq!(HALF[r].len(), r + 2);
    }
}

/// The reveal walk's links treat a missing first predecessor as "always reached", which is
/// right only for the core: every later entry must name one.
#[test]
fn only_core_entries_lack_a_predecessor() {
    for table in &SIGHT_TABLES {
        for (k, (e, l)) in table.entries().iter().zip(table.links()).enumerate() {
            assert_eq!((e.dx, e.dy), (l.dx, l.dy));
            if k < CORE {
                assert_eq!(e.pred, [NO_PREDECESSOR; 2], "entry {k}");
                assert_eq!(l.via, [0, 0], "entry {k}");
            } else {
                assert_ne!(e.pred[0], NO_PREDECESSOR, "entry {k}");
                assert!(l.via.iter().all(|&v| v != 0), "entry {k}");
            }
        }
    }
}

#[test]
fn entries_follow_the_rings() {
    for table in &SIGHT_TABLES {
        let e = table.entries();
        assert_eq!((e[0].dx, e[0].dy), (0, 0));
        let core: Set = e[..CORE]
            .iter()
            .map(|e| (i32::from(e.dx), i32::from(e.dy)))
            .collect();
        assert_eq!(core.len(), 9);
        assert!(core.iter().all(|&(x, y)| x.abs() <= 1 && y.abs() <= 1));
        // Ring 1 starts at (0, -1) and goes clockwise.
        let ring1: Vec<_> = e[1..CORE].iter().map(|e| (e.dx, e.dy)).collect();
        assert_eq!(
            ring1,
            [
                (0, -1),
                (1, -1),
                (1, 0),
                (1, 1),
                (0, 1),
                (-1, 1),
                (-1, 0),
                (-1, -1)
            ]
        );
        // Rings never go back inwards.
        let ring = |e: &Entry| i32::from(e.dx.abs().max(e.dy.abs()));
        assert!(e.windows(2).all(|w| ring(&w[0]) <= ring(&w[1])));
    }
    // Ring 2 of range 1 starts at (-1, -2): (-2+1, -2), then right along the top.
    let e = SIGHT_TABLES[1].entries();
    assert_eq!((e[9].dx, e[9].dy), (-1, -2));
    assert_eq!((e[10].dx, e[10].dy), (0, -2));
    assert_eq!((e[11].dx, e[11].dy), (1, -2));
    assert_eq!((e[12].dx, e[12].dy), (2, -1));
}

#[test]
fn predecessors_follow_the_rule() {
    for (r, table) in SIGHT_TABLES.iter().enumerate() {
        let e = table.entries();
        for (k, en) in e.iter().enumerate() {
            if k < CORE {
                assert_eq!(en.pred, [NO_PREDECESSOR; 2]);
                continue;
            }
            let (x, y) = (i32::from(en.dx), i32::from(en.dy));
            let p = (x - x.signum(), y - y.signum());
            let at = |i: u16| {
                assert!(usize::from(i) < k, "range {r}: predecessor after entry {k}");
                (
                    i32::from(e[usize::from(i)].dx),
                    i32::from(e[usize::from(i)].dy),
                )
            };
            assert_eq!(at(en.pred[0]), p);
            let out = |v: i32| if v >= 0 { 1 } else { -1 };
            if p.0.abs() == p.1.abs() || x == 0 || y == 0 {
                assert_eq!(en.pred[1], NO_PREDECESSOR);
            } else if p.0.abs() <= p.1.abs() {
                assert_eq!(at(en.pred[1]), (p.0 + out(x), p.1));
            } else {
                assert_eq!(at(en.pred[1]), (p.0, p.1 + out(y)));
            }
        }
    }
    // Spot checks: (3, 1) comes through (2, 0) and (2, 1); (-1, -3) through (0, -2) and (-1, -2).
    let e = SIGHT_TABLES[5].entries();
    let find = |x, y| e.iter().position(|e| (e.dx, e.dy) == (x, y)).unwrap() as u16;
    let en = e[usize::from(find(3, 1))];
    assert_eq!(en.pred, [find(2, 0), find(2, 1)]);
    let en = e[usize::from(find(-1, -3))];
    assert_eq!(en.pred, [find(0, -2), find(-1, -2)]);
    let en = e[usize::from(find(2, 2))];
    assert_eq!(en.pred, [find(1, 1), NO_PREDECESSOR]);
}

const W: u16 = 40;

fn blank() -> Vec<u32> {
    vec![VISION_BITS; usize::from(W) * usize::from(W)]
}

/// Tiles (relative to `origin`) whose player 0 visible bit the reveal cleared.
fn revealed(flags: &mut [u32], origin: (i32, i32), range: u32, viewer: Viewer) -> Set {
    let mut v = TileVision::new(flags, W, W);
    v.reveal(origin.0 * 32 + 16, origin.1 * 32 + 16, range, viewer, 1);
    let mut s = Set::new();
    for (i, f) in flags.iter().enumerate() {
        if f & 1 == 0 {
            let (x, y) = ((i % usize::from(W)) as i32, (i / usize::from(W)) as i32);
            s.insert((x - origin.0, y - origin.1));
        }
    }
    s
}

const MID: (i32, i32) = (20, 20);
const LOW: Viewer = Viewer::Ground(Elevation::Low);

#[test]
fn open_ground_reveals_the_whole_shape() {
    for r in 0..RANGES {
        for viewer in [
            LOW,
            Viewer::Ground(Elevation::Middle),
            Viewer::Ground(Elevation::High),
        ] {
            assert_eq!(
                revealed(&mut blank(), MID, r as u32, viewer),
                shape_from_half(r)
            );
        }
    }
}

#[test]
fn reveal_clears_visible_and_explored_for_the_mask_only() {
    let mut f = blank();
    TileVision::new(&mut f, W, W).reveal(20 * 32, 20 * 32, 3, LOW, 0b1010_0001);
    let i = 20 * usize::from(W) + 20;
    assert_eq!(f[i], 0xffff & !0xa1a1);
    assert_eq!(f[0], 0xffff);
}

#[test]
fn early_returns() {
    for (range, mask) in [(12, 1), (255, 1), (5, 0x100), (5, 0x1ff), (5, 0x8000_0001)] {
        let mut f = blank();
        TileVision::new(&mut f, W, W).reveal(640, 640, range, LOW, mask);
        assert!(f.iter().all(|&v| v == VISION_BITS), "{range} {mask:x}");
    }
}

/// A wall of tiles with `bits` along the column dx = 2 (every dy), viewer at `MID`.
fn behind_wall(bits: u32, viewer: Viewer) -> Set {
    let mut f = blank();
    for y in 0..i32::from(W) {
        f[(y as usize) * usize::from(W) + (MID.0 + 2) as usize] |= bits;
    }
    revealed(&mut f, MID, 6, viewer)
}

#[test]
fn each_elevation_class_has_its_blocking_bits() {
    use crate::terrain::flags::bit;
    let cases = [
        (bit::BLOCKS_VIEW, [true, true, true]),
        (bit::HIGH, [true, true, false]),
        (bit::MIDDLE, [true, false, false]),
        (
            bit::WALKABLE | bit::CREEP | bit::OCCUPIED,
            [false, false, false],
        ),
    ];
    for (bits, blocked) in cases {
        for (e, blocks) in [Elevation::Low, Elevation::Middle, Elevation::High]
            .into_iter()
            .zip(blocked)
        {
            let s = behind_wall(bits, Viewer::Ground(e));
            // The wall tile itself is revealed either way.
            assert!(s.contains(&(2, 0)), "{bits:x} {e:?}");
            assert_eq!(!s.contains(&(3, 0)), blocks, "{bits:x} {e:?}");
            assert_eq!(!s.contains(&(7, 0)), blocks, "{bits:x} {e:?}");
            // Nothing behind the wall at all when it blocks.
            assert_eq!(s.iter().all(|&(x, _)| x <= 2), blocks, "{bits:x} {e:?}");
        }
    }
}

#[test]
fn one_open_predecessor_is_enough() {
    use crate::terrain::flags::bit;
    // Block (2, 0) only: (3, 1) still comes through (2, 1); (3, 0) has only (2, 0).
    let mut f = blank();
    f[(MID.1 as usize) * usize::from(W) + (MID.0 + 2) as usize] |= bit::BLOCKS_VIEW;
    let s = revealed(&mut f, MID, 6, LOW);
    assert!(s.contains(&(2, 0)));
    assert!(!s.contains(&(3, 0)));
    assert!(s.contains(&(3, 1)));
    // Block (2, 1) too: (3, 1) has both predecessors blocked.
    f.iter_mut().for_each(|v| *v |= VISION_BITS);
    f[(MID.1 as usize + 1) * usize::from(W) + (MID.0 + 2) as usize] |= bit::BLOCKS_VIEW;
    let s = revealed(&mut f, MID, 6, LOW);
    assert!(!s.contains(&(3, 1)));
}

#[test]
fn the_core_ignores_blocking() {
    use crate::terrain::flags::bit;
    let mut f = vec![VISION_BITS | bit::BLOCKS_VIEW; usize::from(W) * usize::from(W)];
    let s = revealed(&mut f, MID, 8, LOW);
    let core: Set = (-1..=1)
        .flat_map(|x| (-1..=1).map(move |y| (x, y)))
        .collect();
    assert_eq!(s, core);
}

#[test]
fn previous_vision_state_does_not_matter() {
    let mut a = blank();
    let mut b = vec![0; usize::from(W) * usize::from(W)];
    b.iter_mut().step_by(3).for_each(|v| *v = VISION_BITS);
    let mut ta = TileVision::new(&mut a, W, W);
    ta.reveal(650, 610, 7, LOW, 1);
    let mut tb = TileVision::new(&mut b, W, W);
    tb.reveal(650, 610, 7, LOW, 1);
    // Every tile `a` revealed is clear in `b`, and every tile `b` had set and `a` kept is kept.
    for (x, y) in a.iter().zip(&b) {
        if x & 1 == 0 {
            assert_eq!(y & 0x101, 0);
        }
    }
}

#[test]
fn off_map_tiles_are_skipped() {
    for (corner, origin) in [((0, 0), (0, 0)), ((1, 1), (39, 39)), ((0, 1), (0, 39))] {
        for viewer in [LOW, Viewer::Air] {
            let s = revealed(&mut blank(), origin, 11, viewer);
            let full = revealed(&mut blank(), MID, 11, viewer);
            let inside: Set = full
                .into_iter()
                .filter(|&(x, y)| {
                    (0..40).contains(&(x + origin.0)) && (0..40).contains(&(y + origin.1))
                })
                .collect();
            assert_eq!(s, inside, "{corner:?} {viewer:?}");
        }
    }
}

#[test]
fn pixel_origin_truncates_to_its_tile() {
    let mut a = blank();
    TileVision::new(&mut a, W, W).reveal(20 * 32 + 31, 20 * 32, 4, LOW, 1);
    let mut b = blank();
    TileVision::new(&mut b, W, W).reveal(20 * 32, 20 * 32 + 31, 4, LOW, 1);
    assert_eq!(a, b);
    // -1 truncates toward zero: tile 0.
    let mut c = blank();
    TileVision::new(&mut c, W, W).reveal(-1, -31, 4, LOW, 1);
    let mut d = blank();
    TileVision::new(&mut d, W, W).reveal(0, 0, 4, LOW, 1);
    assert_eq!(c, d);
}

#[test]
fn air_skips_the_last_nine_entries() {
    for (r, table) in SIGHT_TABLES.iter().enumerate() {
        let s = revealed(&mut blank(), MID, r as u32, Viewer::Air);
        let e = table.entries();
        let first: Set = e[..e.len() - CORE]
            .iter()
            .map(|e| (i32::from(e.dx), i32::from(e.dy)))
            .collect();
        assert_eq!(s, first, "range {r}");
        // The spec's table of tiles an air reveal never covers.
        let n = r as i32 + 1;
        let row = |xs: std::ops::RangeInclusive<i32>, y| xs.map(move |x| (x, y));
        let col = |x, ys: std::ops::RangeInclusive<i32>| ys.map(move |y| (x, y));
        let missing: Set = match r {
            0 => shape_from_half(0),
            1..=3 => col(n, -1..=1)
                .chain(row(-1..=1, n))
                .chain(col(-n, -1..=1))
                .collect(),
            4..=8 => row(-2..=1, n).chain(col(-n, -2..=2)).collect(),
            _ => row(-3..=-2, n).chain(col(-n, -3..=3)).collect(),
        };
        let rest: Set = shape_from_half(r).difference(&s).copied().collect();
        assert_eq!(rest, missing, "range {r}");
    }
    // Range 0 reveals nothing in the air.
    assert!(revealed(&mut blank(), MID, 0, Viewer::Air).is_empty());
}

#[test]
fn air_ignores_blocking() {
    use crate::terrain::flags::bit;
    let mut f = vec![VISION_BITS | bit::BLOCKS_VIEW | bit::HIGH; usize::from(W) * usize::from(W)];
    let blocked = revealed(&mut f, MID, 9, Viewer::Air);
    assert_eq!(blocked, revealed(&mut blank(), MID, 9, Viewer::Air));
}

#[test]
fn reset_sets_only_visible_bits_of_map_tiles() {
    let mut f = vec![0x0700_0000u32; 12];
    f[11] = 0x1234;
    TileVision::new(&mut f, 3, 3).reset_visibility();
    assert!(f[..9].iter().all(|&v| v == 0x0700_00ff));
    assert_eq!(f[9..], [0x0700_0000, 0x0700_0000, 0x1234]);
}

#[test]
fn elevation_reads_the_minitile_under_the_pixel() {
    let mut m = [0u8; 16];
    m[4 + 2] = 0x02 | 0x01; // row 1, column 2
    m[3 * 4 + 3] = 0x04 | 0x02;
    assert_eq!(Elevation::of_minitile(&m, 16, 8), Elevation::Middle);
    assert_eq!(
        Elevation::of_minitile(&m, 16 + 32 * 5, 15 + 32),
        Elevation::Middle
    );
    assert_eq!(Elevation::of_minitile(&m, 31, 24), Elevation::High);
    assert_eq!(Elevation::of_minitile(&m, 15, 8), Elevation::Low);
    let t = broodling_tiles::TILESETS[0];
    // Badlands megatile 1 is plain walkable low ground; the creep bit is ignored.
    assert_eq!(Elevation::at(t, 1 | 0x8000, 5, 5), Elevation::Low);
}

#[test]
fn sight_range_rules_in_order() {
    let scv = UnitId(0x07);
    let ghost = UnitId(0x01);
    let base = SightState::default();
    assert_eq!(sight_range(scv, base), 7);
    let unfinished = SightState {
        unfinished_building: true,
        blind: true,
        sight_upgraded: true,
    };
    assert_eq!(sight_range(ghost, unfinished), 4);
    let blind = SightState {
        blind: true,
        sight_upgraded: true,
        ..base
    };
    assert_eq!(sight_range(ghost, blind), 2);
    let upgraded = SightState {
        sight_upgraded: true,
        ..base
    };
    assert_eq!(sight_range(ghost, upgraded), 11);
    // Upgrades only for the four types.
    assert_eq!(sight_range(scv, upgraded), 7);
    for (unit, upgrade) in [(0x01, 0x14), (0x2a, 0x19), (0x46, 0x29), (0x54, 0x26)] {
        assert_eq!(sight_upgrade(UnitId(unit)).map(|u| u.0), Some(upgrade));
    }
    // Stock data: no sight range of 0 or above 11.
    for (i, &r) in broodling_rules::generated::units::SIGHT_RANGE
        .iter()
        .enumerate()
    {
        assert!(r <= 11, "unit {i}: {r}");
    }
}

#[test]
fn reveal_mask_rules() {
    let mut shared = [0u32; 12];
    for (p, w) in shared.iter_mut().enumerate() {
        *w = 1 << p;
    }
    shared[2] |= 1 << 5;
    let (scv, idle) = (UnitId(0x07), OrderId(0x03));
    assert_eq!(
        reveal_mask(scv, idle, 2, 0, &shared, false),
        Some(0b10_0100)
    );
    // Neutral and players 8+ reveal only for parasites, and then for their shared vision too.
    assert_eq!(reveal_mask(scv, idle, 11, 0, &shared, false), None);
    assert_eq!(
        reveal_mask(scv, idle, 11, 0b100, &shared, false),
        Some(0b10_0100)
    );
    // Owner below 8 adds its own word; parasites add theirs.
    assert_eq!(
        reveal_mask(scv, idle, 0, 0b1000_0000, &shared, false),
        Some(0b1000_0001)
    );
    // Nuclear missile: never.
    assert_eq!(
        reveal_mask(UnitId(0x0e), idle, 0, 0xff, &shared, true),
        None
    );
    // Flag carriers and unit 0xd7 with order 0x11: everyone.
    assert_eq!(reveal_mask(scv, idle, 0, 0, &shared, true), Some(0xff));
    assert_eq!(
        reveal_mask(UnitId(0xd7), OrderId(0x11), 0, 0, &shared, false),
        Some(0xff)
    );
    // A shared word with high bits makes a mask the reveal ignores.
    shared[1] |= 0x100;
    assert_eq!(reveal_mask(scv, idle, 1, 0, &shared, false), Some(0x102));
}

/// `reveal_fog_area` read straight off the spec (1.6): every entry in walk order, each bounds
/// tested, reached through the predecessor indices. The model the fast walk is checked against.
fn reference_reveal(
    flags: &mut [u32],
    (w, h): (i32, i32),
    (x, y): (i32, i32),
    range: u32,
    viewer: Viewer,
    mask: u32,
) {
    if mask > 0xff || range as usize >= RANGES {
        return;
    }
    let entries = SIGHT_TABLES[range as usize].entries();
    let clear = !(mask | mask << 8);
    let (tx, ty) = (x / 32, y / 32);
    let index = |dx: i8, dy: i8| {
        let (x, y) = (tx + i32::from(dx), ty + i32::from(dy));
        ((0..w).contains(&x) && (0..h).contains(&y)).then(|| (y * w + x) as usize)
    };
    let (count, blocking) = match viewer {
        Viewer::Air => (entries.len() - CORE, None),
        Viewer::Ground(e) => (entries.len(), Some(e.blocking())),
    };
    let mut open = [false; tables::MAX_ENTRIES];
    for (k, e) in entries[..count].iter().enumerate() {
        let reached = blocking.is_none()
            || k < CORE
            || e.pred
                .iter()
                .any(|&p| p != NO_PREDECESSOR && open[usize::from(p)]);
        if !reached {
            continue;
        }
        if let Some(i) = index(e.dx, e.dy) {
            flags[i] &= clear;
            open[k] = blocking.is_some_and(|b| flags[i] & b == 0);
        }
    }
}

/// Terrain for a `w` by `h` map from `seed`: each of the view-blocking, high and middle bits
/// set with odds `density` in 8, and the vision bits `vision` makes of the tile's random word.
fn random_flags(seed: u64, density: u32, (w, h): (u16, u16), vision: fn(u64) -> u32) -> Vec<u32> {
    use crate::terrain::flags::bit;
    let mut rng = seed | 1;
    (0..usize::from(w) * usize::from(h))
        .map(|_| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let mut f = vision(rng) & VISION_BITS;
            for (i, b) in [bit::BLOCKS_VIEW, bit::HIGH, bit::MIDDLE]
                .into_iter()
                .enumerate()
            {
                if (rng >> (32 + 8 * i)) as u32 % 8 < density {
                    f |= b;
                }
            }
            f
        })
        .collect()
}

const VIEWERS: [Viewer; 4] = [
    Viewer::Air,
    Viewer::Ground(Elevation::Low),
    Viewer::Ground(Elevation::Middle),
    Viewer::Ground(Elevation::High),
];

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(3000))]

    /// The fast walk matches the model anywhere on a map of random terrain, edges and word
    /// boundaries included.
    #[test]
    fn reveal_matches_the_reference(
        seed in proptest::prelude::any::<u64>(),
        density in 0u32..4,
        x in -80i32..75 * 32 + 80,
        y in -80i32..23 * 32 + 80,
        range in 0u32..13,
        viewer in 0usize..4,
        mask in proptest::prelude::prop_oneof![0u32..0x100, 0u32..0x400],
        other in (0i32..75 * 32, 0i32..23 * 32),
    ) {
        let (w, h) = (75u16, 23u16);
        let flags = random_flags(seed, density, (w, h), |r| r as u32);
        let viewer = VIEWERS[viewer];
        let mut model = flags.clone();
        reference_reveal(&mut model, (i32::from(w), i32::from(h)), (x, y), range, viewer, mask);
        let changed = model != flags;
        let mut fast = flags.clone();
        proptest::prop_assert_eq!(TileVision::new(&mut fast, w, h).reveal(x, y, range, viewer, mask), changed);
        proptest::prop_assert_eq!(&fast, &model);
        // Through the memo on bitplanes: once to fill it, after a reveal elsewhere on the map
        // that may share a slot, and again from the filled slot.
        let mut bp_memo = SightMemo::for_tiles(usize::from(w) * usize::from(h));
        let mut bp_stamps = VisionStamps::new();
        for (ox, oy) in [(x, y), other, (x, y)] {
            // Fresh tiles: a write that may set vision bits anywhere.
            bp_stamps.touch_all();
            let mut bp = TileBitplanes::new(w, h);
            bp.load_from_flags(&flags);
            let bp_c = bp.reveal_with(&flags, &mut bp_memo, &mut bp_stamps, (ox, oy), range, viewer, mask);
            if (ox, oy) == (x, y) {
                proptest::prop_assert_eq!(bp_c, changed);
                proptest::prop_assert_eq!(bp.combine_flags(&flags), model.clone());
                // Again on the revealed tiles: nothing changes, then a wider mask is applied.
                proptest::prop_assert!(!bp.reveal_with(&flags, &mut bp_memo, &mut bp_stamps, (ox, oy), range, viewer, mask));
                let wider = mask | 0x80;
                let mut again = model.clone();
                reference_reveal(&mut again, (i32::from(w), i32::from(h)), (x, y), range, viewer, wider);
                bp.reveal_with(&flags, &mut bp_memo, &mut bp_stamps, (ox, oy), range, viewer, wider);
                proptest::prop_assert_eq!(bp.combine_flags(&flags), again);
            }
        }
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(1000))]

    /// On a map three words wide and two tall, reveals near the word boundaries of either axis
    /// match the model, and a rectangle, up to three words wide, samples the OR of its tiles'
    /// positive vision bits.
    #[test]
    fn bitplanes_match_the_reference_across_words_on_both_axes(
        seed in proptest::prelude::any::<u64>(),
        density in 0u32..4,
        reveals in proptest::collection::vec(
            (
                proptest::prop_oneof![-80i32..130 * 32 + 80, 51 * 32..77 * 32, 115 * 32..130 * 32],
                proptest::prop_oneof![-80i32..70 * 32 + 80, 51 * 32..70 * 32],
                0u32..12,
                0usize..4,
                1u32..0x100,
            ),
            1..5,
        ),
        rects in proptest::collection::vec(
            (
                proptest::prop_oneof![0u8..130, 0u8..64, 128u8..130],
                proptest::prop_oneof![0u8..130, 0u8..64, 128u8..130],
                0u8..70,
                0u8..70,
            ),
            1..8,
        ),
    ) {
        let (w, h) = (130u16, 70u16);
        // Mostly unseen tiles, so a rectangle's mask depends on what it covers.
        let flags = random_flags(seed, density, (w, h), |r| {
            if (r >> 56) % 16 == 0 { r as u32 } else { VISION_BITS }
        });
        let mut model = flags.clone();
        let mut bp = TileBitplanes::new(w, h);
        bp.load_from_flags(&flags);
        let mut memo = SightMemo::for_tiles(usize::from(w) * usize::from(h));
        let mut stamps = VisionStamps::new();
        stamps.touch_all();
        for (x, y, range, viewer, mask) in reveals {
            let before = model.clone();
            let viewer = VIEWERS[viewer];
            reference_reveal(&mut model, (i32::from(w), i32::from(h)), (x, y), range, viewer, mask);
            let changed = bp.reveal_with(&flags, &mut memo, &mut stamps, (x, y), range, viewer, mask);
            proptest::prop_assert_eq!(changed, model != before);
        }
        proptest::prop_assert_eq!(bp.combine_flags(&flags), model.clone());
        for (xa, xb, ya, yb) in rects {
            let rect = [xa.min(xb), ya.min(yb), xa.max(xb), ya.max(yb)];
            for (what, shift) in [(Sampled::Visible, 0), (Sampled::Explored, 8)] {
                let mut any = 0u8;
                for y in rect[1]..=rect[3] {
                    for x in rect[0]..=rect[2] {
                        any |= !(model[usize::from(y) * usize::from(w) + usize::from(x)] >> shift) as u8;
                    }
                }
                proptest::prop_assert_eq!(bp.sample_rect(rect, what), any, "{:?} {:?}", rect, what);
            }
        }
    }
}

/// Bitplanes match word-based visibility across 64-tile word boundaries and rectangle sampling.
#[test]
fn bitplanes_match_word_sampling_across_word_boundaries() {
    let (w, h) = (128u16, 128u16);
    let mut flags = vec![VISION_BITS; usize::from(w) * usize::from(h)];
    let mut bp = TileBitplanes::new(w, h);
    let mut memo = SightMemo::new();
    let mut stamps = VisionStamps::new();
    for (x, y, range, mask) in [
        (63 * 32, 40 * 32, 7, 0x01),
        (64 * 32, 40 * 32, 9, 0x02),
        (0, 0, 5, 0x04),
        (127 * 32, 127 * 32, 6, 0x80),
    ] {
        TileVision::new(&mut flags, w, h).reveal(x, y, range, Viewer::Ground(Elevation::Low), mask);
        bp.reveal_with(
            &flags,
            &mut memo,
            &mut stamps,
            (x, y),
            range,
            Viewer::Ground(Elevation::Low),
            mask,
        );
    }
    assert_eq!(bp.combine_flags(&flags), flags);
    for rect in [
        [62u8, 39, 65, 42],
        [0, 0, 3, 3],
        [60, 40, 63, 41],
        [64, 40, 67, 41],
        [124, 124, 127, 127],
    ] {
        for what in [Sampled::Visible, Sampled::Explored] {
            let mut all = u32::MAX;
            for y in rect[1]..=rect[3] {
                for x in rect[0]..=rect[2] {
                    all &= flags[usize::from(y) * usize::from(w) + usize::from(x)];
                }
            }
            let expected = !(if what == Sampled::Explored {
                all >> 8
            } else {
                all
            }) as u8;
            assert_eq!(bp.sample_rect(rect, what), expected, "{rect:?} {what:?}");
        }
    }
    TileVision::new(&mut flags, w, h).reset_visibility();
    bp.reset_visibility();
    assert_eq!(bp.combine_flags(&flags), flags);
}

/// Every shape, and so every subset of one, packs and unpacks to itself.
#[test]
fn packing_round_trips_every_shape() {
    for (r, t) in SIGHT_TABLES.iter().enumerate() {
        let s = *t.shape();
        assert_eq!(t.unpack(&t.pack(&s)), s, "range {r}");
    }
}
