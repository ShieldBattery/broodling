use super::*;

fn full() -> Grid {
    Grid([u64::MAX; SIDE])
}

fn count(g: &Grid) -> usize {
    g.0.iter().map(|r| r.count_ones() as usize).sum()
}

/// The scan visits rows ascending, then columns ascending: the game's row-major order.
#[test]
fn cells_scan_row_major() {
    let mut g = Grid::EMPTY;
    for &(r, c) in &[(5, 40), (5, 3), (0, 63), (63, 0), (1, 1)] {
        g.set(r, c);
    }
    let got: Vec<_> = g.cells().collect();
    assert_eq!(got, [(0, 63), (1, 1), (5, 3), (5, 40), (63, 0)]);
}

/// Equal distances keep the first cell offered; a cell within the radius beats every cell
/// beyond it, however near.
#[test]
fn picker_takes_the_first_minimum_and_prefers_the_radius() {
    let mut p = Picker::new(10);
    p.start_pass();
    p.offer(12, (0, 0));
    p.offer(11, (1, 0));
    p.offer(11, (2, 0));
    assert_eq!(p.pick(), Some((1, 0)));
    p.offer(10, (3, 0));
    p.offer(10, (4, 0));
    p.offer(4, (5, 0));
    p.offer(4, (6, 0));
    assert_eq!(p.pick(), Some((5, 0)));
    // Once a cell is within the radius, a cell beyond it is never taken.
    p.offer(11, (7, 0));
    assert_eq!(p.pick(), Some((5, 0)));
}

/// An unreachable cell (9999) still wins when nothing is within the radius, and the
/// beyond-radius best carries over into the next pass.
#[test]
fn picker_keeps_the_beyond_radius_best_across_passes() {
    let mut p = Picker::new(0x40);
    p.start_pass();
    assert_eq!(p.pick(), None);
    p.offer(9999, (3, 4));
    assert_eq!(p.pick(), Some((3, 4)));
    p.start_pass();
    p.offer(9999, (5, 6));
    assert_eq!(p.pick(), Some((3, 4)));
}

/// The order position is the footprint center from the top-left tile.
#[test]
fn center_of_is_top_left_plus_half_the_placement_size() {
    assert_eq!(center_of((10, 20), [128, 96]), Point::new(384, 688));
    assert_eq!(center_of((0, 0), [64, 64]), Point::new(32, 32));
    // A sample pixel keeps the center's offset within its tile.
    let c = Point::new(1000, 2000);
    assert_eq!(sample(c, 32, 32), c);
    assert_eq!(sample(c, 0, 1), Point::new(8, 976));
    assert_eq!(tile(-1), 0);
    assert_eq!(tile(-33), -1);
}

#[test]
fn clear_rect_clips_to_the_grid() {
    let mut g = full();
    g.clear_rect(-2, -3, 4, 5);
    assert_eq!(count(&g), 64 * 64 - 2 * 2);
    assert!(!g.get(0, 0) && !g.get(1, 1) && g.get(2, 0) && g.get(0, 2));
    let mut g = full();
    g.clear_rect(10, -5, 1, 100);
    assert_eq!(g.0[10], 0);
    assert_eq!(count(&g), 63 * 64);
}

/// A 2 × 2 building with a one-tile margin may not have its top-left within two tiles up and
/// left, or one tile down and right, of a 1 × 1 obstacle.
#[test]
fn clear_obstacle_grows_the_footprint_by_the_margin() {
    let mut g = full();
    // Center tile (100, 100); obstacle at tile (100, 100) = grid cell (32, 32).
    g.clear_obstacle((1, 1), (100, 100), (2, 2), (100, 100), 1);
    let cleared: Vec<_> = (0..SIDE)
        .flat_map(|r| (0..SIDE).map(move |c| (r, c)))
        .filter(|&(r, c)| !g.get(r, c))
        .collect();
    let want: Vec<_> = (30..=33)
        .flat_map(|r| (30..=33).map(move |c| (r, c)))
        .collect();
    assert_eq!(cleared, want);
    // An even-width obstacle starts at ox - ow / 2.
    let mut g = full();
    g.clear_obstacle((4, 3), (100, 100), (1, 1), (100, 100), 0);
    assert_eq!(count(&g), 64 * 64 - 12);
    assert!(!g.get(31, 30) && !g.get(33, 33) && g.get(31, 34) && g.get(30, 30));
}

/// The corridors clear columns 27 to 33 and rows 28 to 33, unless a line would empty the grid,
/// which undoes them all.
#[test]
fn corridors_clear_the_cross_or_nothing() {
    let mut g = full();
    g.clear_corridors();
    for r in 0..SIDE {
        for c in 0..SIDE {
            let cross = (27..=33).contains(&c) || (28..=33).contains(&r);
            assert_eq!(g.get(r, c), !cross, "({r}, {c})");
        }
    }
    // Only cells on the cross and one at (29, 10), which row 29 (the 11th line) clears.
    let mut g = Grid::EMPTY;
    g.set(5, 32);
    g.set(29, 10);
    let before = g;
    g.clear_corridors();
    assert_eq!(g, before);
}

fn erode_naive(g: &Grid, copy: &Grid) -> Grid {
    let mut out = *g;
    for (r, c) in g.cells() {
        let keep = (1..=62).contains(&r)
            && (1..=62).contains(&c)
            && [-1i32, 0, 1].iter().all(|&dr| {
                [-1i32, 0, 1].iter().all(|&dc| {
                    (dr == 0 && dc == 0)
                        || copy.get((r as i32 + dr) as usize, (c as i32 + dc) as usize)
                })
            });
        if !keep {
            out.clear(r, c);
        }
    }
    out
}

/// The bit-parallel erosion matches the game's cell-by-cell 3 × 3 test, over the copy.
#[test]
fn erosion_matches_the_naive_test() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..50 {
        let mut copy = Grid::EMPTY;
        for row in &mut copy.0 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *row = seed | seed.rotate_left(7);
        }
        let mut g = copy;
        g.clear_rect(20, 20, 5, 5);
        let want = erode_naive(&g, &copy);
        g.erode(&copy);
        assert_eq!(g, want);
    }
    let mut g = full();
    g.erode(&full());
    assert_eq!(count(&g), 62 * 62);
}

#[test]
fn spacing_masks_are_square_and_symmetric() {
    for (m, k) in SPACING_MASKS.iter().zip([17, 13, 9, 5]) {
        assert_eq!(m.len(), k);
        for (r, line) in m.iter().enumerate() {
            assert_eq!(line.len(), k);
            assert_eq!(line.bytes().rev().collect::<Vec<_>>(), line.as_bytes());
            assert_eq!(*line, m[k - 1 - r]);
        }
    }
}

/// A stamp past the bottom stops; rows above the top and columns off the sides are skipped.
#[test]
fn stamp_clips_and_stops() {
    let mut g = full();
    g.stamp(SPACING_MASKS[3], -1, -1);
    // Rows 0..4 of the grid get mask rows 1..5 at columns -1..4.
    assert!(!g.get(0, 0) && !g.get(0, 3) && g.get(0, 4));
    assert!(!g.get(3, 0) && !g.get(3, 2) && g.get(3, 3) && g.get(4, 0));
    let mut g = full();
    g.stamp(SPACING_MASKS[3], 62, 30);
    assert_eq!(count(&g), 64 * 64 - 3 - 5);
}
