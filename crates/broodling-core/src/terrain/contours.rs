//! The terrain contours: every boundary between walkable and unwalkable minitiles as axis-aligned
//! edges, in four arrays by the side of the walkable area they bound, each sorted for binary
//! search. Collision against terrain is tested against these. Port of OpenBW's
//! `create_contours`.

use super::contour_chunks::ContourChunks;
use super::walk::WalkGrid;

/// One contour edge.
///
/// For a horizontal edge (sides 0 and 2) `pos` is its y and `from`, `to` its x range; for a
/// vertical one (sides 1 and 3) `pos` is its x and `from`, `to` its y range. Coordinates are
/// pixels, one outside the walkable area on sides 0 and 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contour {
    pub pos: i16,
    pub from: i16,
    pub to: i16,
    /// The side of the walkable area: 0 top, 1 right, 2 bottom, 3 left.
    pub side: u8,
    /// Corner kinds at the two ends: bits 0-1 and 2-3 select which unit extent offsets each end,
    /// bits 4 and 5 whether each end turns convex.
    pub flags: u8,
}

/// Band height along `pos` for per-side contour bound lookups, in pixels (4 minitiles).
const POS_BAND: i32 = 32;

/// The four sorted contour arrays, by side, plus the chunk index, per-side `pos` band starts, and
/// tile-level clearance grid.
#[derive(Clone, Debug, Default)]
pub struct Contours {
    sides: [Vec<Contour>; 4],
    /// Per side, `pos_bands[s][b]` is the first index in `sides[s]` with `pos >= b * POS_BAND`
    /// (band 0 is 0 to include map-edge `pos == -1`), ending with `sides[s].len()`. Empty when a
    /// side exceeds `u16::MAX` contours.
    pos_bands: [Vec<u16>; 4],
    chunks: ContourChunks,
    /// Tile (32x32 pixel = 4x4 minitile) grid width and height.
    tile_w: usize,
    tile_h: usize,
    /// Per 32x32 tile, the minimum over its 4x4 minitiles of each minitile's Chebyshev distance,
    /// in minitiles, to the nearest unwalkable minitile or minitile off the map (0 if any of them
    /// is unwalkable, 1 if one is on the map's edge or 8-adjacent to an unwalkable one), capped at
    /// 255. Fits in L1/L2 cache (16 KiB on 128x128, 64 KiB on 256x256).
    tile_clearance: Vec<u8>,
}

// Lookup tables of the corner offsets, (x, y) pairs indexed by side + 4 * (corner kind).
const START: [i32; 16] = [-1, -1, 8, -1, 8, 8, -1, 8, 0, -1, 8, 0, 7, 8, -1, 7];
const NEXT: [i32; 16] = [8, -1, 8, 8, -1, 8, -1, -1, 7, -1, 8, 7, 0, 8, -1, 0];
const DIAGONAL: [[isize; 2]; 4] = [[1, -1], [1, 1], [-1, 1], [-1, -1]];

impl Contours {
    /// The edges bounding the walkable area on `side` (0 top, 1 right, 2 bottom, 3 left), sorted
    /// by `pos` then `from`.
    pub fn side(&self, side: usize) -> &[Contour] {
        &self.sides[side]
    }

    /// The sides' contours listed by chunk, for the short search's terrain copy.
    pub fn chunks(&self) -> &ContourChunks {
        &self.chunks
    }

    /// First index in `side(s)` with `c.pos >= key` (`partition_point(|c| c.pos < key)`),
    /// narrowed to one 32-pixel `pos` band before searching.
    #[inline]
    pub fn side_lower_bound(&self, s: usize, key: i32) -> usize {
        let side = &self.sides[s];
        let bands = &self.pos_bands[s];
        let idx = if bands.is_empty() {
            side.partition_point(|c| i32::from(c.pos) < key)
        } else {
            let b = (key.max(0) >> 5) as usize;
            if b + 1 >= bands.len() {
                side.len()
            } else {
                let lo = usize::from(bands[b]);
                let hi = usize::from(bands[b + 1]);
                lo + side[lo..hi].partition_point(|c| i32::from(c.pos) < key)
            }
        };
        debug_assert_eq!(idx, side.partition_point(|c| i32::from(c.pos) < key));
        idx
    }

    /// First index in `side(s)` with `c.pos > key` (`partition_point(|c| c.pos <= key)`),
    /// narrowed to one 32-pixel `pos` band before searching.
    #[inline]
    pub fn side_upper_bound(&self, s: usize, key: i32) -> usize {
        let side = &self.sides[s];
        let bands = &self.pos_bands[s];
        let idx = if bands.is_empty() {
            side.partition_point(|c| i32::from(c.pos) <= key)
        } else {
            let b = (key.max(0) >> 5) as usize;
            if b + 1 >= bands.len() {
                side.len()
            } else {
                let lo = usize::from(bands[b]);
                let hi = usize::from(bands[b + 1]);
                lo + side[lo..hi].partition_point(|c| i32::from(c.pos) <= key)
            }
        };
        debug_assert_eq!(idx, side.partition_point(|c| i32::from(c.pos) <= key));
        idx
    }

    /// Conservative lower bound in pixels on the Chebyshev distance from `(x, y)` to any contour
    /// edge (0 if off-map or any minitile in the containing 32x32 tile is unwalkable).
    ///
    /// A convex outer corner on an unwalkable minitile can extend to the boundary of that minitile
    /// on the perpendicular axis, so a minitile at Chebyshev distance `d >= 1` guarantees at least
    /// `(d - 1) * 8` pixels of clearance in every direction.
    #[inline]
    pub fn clear_px(&self, x: i32, y: i32) -> i32 {
        if x < 0 || y < 0 {
            return 0;
        }
        let (tx, ty) = ((x as usize) >> 5, (y as usize) >> 5);
        if tx >= self.tile_w || ty >= self.tile_h {
            return 0;
        }
        let d = i32::from(self.tile_clearance[ty * self.tile_w + tx]);
        if d == 0 { 0 } else { (d - 1) * 8 }
    }

    /// Whether [`Self::clear_px`]`(x, y) > needed` (for `needed >= 0`), using the L1/L2-resident
    /// 32x32 tile minimum clearance grid. Its callers skip a contour scan when it holds; debug
    /// builds run the scan anyway and check that it agrees.
    #[inline]
    pub fn is_clear_beyond(&self, x: i32, y: i32, needed: i32) -> bool {
        if x < 0 || y < 0 || needed < 0 {
            return false;
        }
        let need_d = (needed >> 3) + 2;
        if need_d > i32::from(u8::MAX) {
            return false;
        }
        let (tx, ty) = ((x as usize) >> 5, (y as usize) >> 5);
        tx < self.tile_w
            && ty < self.tile_h
            && self.tile_clearance[ty * self.tile_w + tx] >= need_d as u8
    }

    pub(super) fn build(walk: &mut WalkGrid) -> Self {
        let walk_w = walk.width();
        let walk_h = walk.height();
        let clearance = build_clearance(walk);
        let tile_w = walk_w / 4;
        let tile_h = walk_h / 4;
        let tile_clearance = build_tile_clearance(&clearance, walk_w, tile_w, tile_h);
        let mut c = Self {
            tile_w,
            tile_h,
            tile_clearance,
            ..Self::default()
        };
        let (mut next_x, mut next_y) = (0, 0);
        while let Some((x, y)) = next_start(walk, next_x, next_y) {
            (next_x, next_y) = (x, y);
            c.trace(walk, x, y);
        }
        for (s, side) in c.sides.iter_mut().enumerate() {
            side.sort_by_key(|e| (e.pos, e.from));
            if !side.is_empty() && side.len() <= usize::from(u16::MAX) {
                let top_pos = i32::from(side[side.len() - 1].pos).max(0);
                let n_bands = (top_pos / POS_BAND + 1) as usize;
                let mut bands = Vec::with_capacity(n_bands + 1);
                bands.push(0u16);
                let mut cur = 0usize;
                for b in 1..n_bands {
                    let threshold = (b as i32 * POS_BAND) as i16;
                    while cur < side.len() && side[cur].pos < threshold {
                        cur += 1;
                    }
                    bands.push(cur as u16);
                }
                bands.push(side.len() as u16);
                c.pos_bands[s] = bands;
            }
        }
        c.chunks = ContourChunks::build(&c.sides);
        c
    }

    /// Follow one closed contour from the cell `(x, y)`, consuming its side bits.
    fn trace(&mut self, walk: &mut WalkGrid, mut x: usize, mut y: usize) {
        if !walk.side(x, y, 0) && !walk.side(x, y, 1) && walk.side(x, y, 2) {
            y += 1;
            x = x.wrapping_sub(1);
        }
        let mut convex = usize::from(!(walk.side(x, y, 0) && walk.side(x, y, 3)));
        let first = (0..4).find(|&d| walk.side(x, y, d)).unwrap_or(0);
        let ci = first + 4 * convex;
        let start = (
            START[ci * 2] + x as i32 * 8,
            START[ci * 2 + 1] + y as i32 * 8,
        );
        walk.flip_side(x, y, first);
        let (mut cx, mut cy) = start;
        let mut dir = first;
        loop {
            let next_dir = (dir + 1) & 3;
            let rel_x: isize = match next_dir {
                1 => 1,
                3 => -1,
                _ => 0,
            };
            let rel_y: isize = match next_dir {
                0 => -1,
                2 => 1,
                _ => 0,
            };
            walk.flip_side(x, y, dir);
            let mut next_open = 0;
            if !walk.side(x, y, next_dir) {
                next_open = 1;
                loop {
                    let (nx, ny) = (x.wrapping_add_signed(rel_x), y.wrapping_add_signed(rel_y));
                    if !walk.side(nx, ny, dir) {
                        break;
                    }
                    (x, y) = (nx, ny);
                    walk.flip_side(x, y, dir);
                    if walk.side(x, y, next_dir) {
                        next_open = 0;
                        break;
                    }
                }
            }
            let ni = dir + 4 * next_open;
            let nx = NEXT[ni * 2] + x as i32 * 8;
            let ny = NEXT[ni * 2 + 1] + y as i32 * 8;
            let (d, open_start, open_end) = (dir as u8, convex as u8, next_open as u8);
            let f0 = (d ^ (2 * open_start) ^ (!(2 * d) & 3)) & 3;
            let f1 = (d ^ (2 * (open_end ^ (d & 1))) ^ 1) & 3;
            // Sides 2 and 3 run backwards, so their ends swap.
            let flags = if dir < 2 {
                f0 | (f1 << 2) | (open_start << 4) | (open_end << 5)
            } else {
                f1 | (f0 << 2) | (open_end << 4) | (open_start << 5)
            };
            let v = |a: i32| a as i16;
            let edge = match dir {
                0 => [cy, cx, nx],
                1 => [cx, cy, ny],
                2 => [cy, nx, cx],
                _ => [cx, ny, cy],
            };
            self.sides[dir].push(Contour {
                pos: v(edge[0]),
                from: v(edge[1]),
                to: v(edge[2]),
                side: d,
                flags,
            });
            if next_open == 0 {
                dir = next_dir;
            } else {
                x = x.wrapping_add_signed(DIAGONAL[dir][0]);
                y = y.wrapping_add_signed(DIAGONAL[dir][1]);
                dir = (dir + 3) & 3;
            }
            (cx, cy) = (nx, ny);
            convex = next_open;
            if (cx, cy) == start {
                break;
            }
        }
        walk.flip_side(x, y, dir);
    }

    /// Whether a box with extents `[left, top, right, bottom]` (a unit type's dimensions) around
    /// `(x, y)` crosses no contour edge (placement.md 1.1 step 3).
    ///
    /// Read against the game's `dynamic_pathing_position_is_clear`: per side a
    /// binary search for the first edge at or past the point, then a walk away from it that stops
    /// once an edge is out of the box's reach. The game offsets each edge by the bound of the
    /// edge's own side byte; for terrain edges that is the array's side. Not confirmed against a
    /// dump.
    pub fn box_is_clear(&self, x: i16, y: i16, extents: [i16; 4]) -> bool {
        let (x, y) = (i32::from(x), i32::from(y));
        let [left, top, right, bottom] = extents.map(i32::from);
        let max_ext = left.max(top).max(right).max(bottom);
        if max_ext >= 0 && self.is_clear_beyond(x, y, max_ext) {
            debug_assert!(self.box_is_clear_scan(x, y, [left, top, right, bottom]));
            return true;
        }
        self.box_is_clear_scan(x, y, [left, top, right, bottom])
    }

    fn box_is_clear_scan(&self, x: i32, y: i32, [left, top, right, bottom]: [i32; 4]) -> bool {
        let e = |c: &Contour| (i32::from(c.pos), i32::from(c.from), i32::from(c.to));
        let top_side = &self.sides[0];
        let end = self.side_lower_bound(0, y);
        for c in top_side[..end].iter().rev() {
            let (pos, from, to) = e(c);
            if top + pos < y {
                break;
            }
            if from - right <= x && to + left >= x {
                return false;
            }
        }
        let right_side = &self.sides[1];
        let start = self.side_upper_bound(1, x);
        for c in &right_side[start..] {
            let (pos, from, to) = e(c);
            if pos - right > x {
                break;
            }
            if from - bottom <= y && to + top >= y {
                return false;
            }
        }
        let bottom_side = &self.sides[2];
        let start = self.side_upper_bound(2, y);
        for c in &bottom_side[start..] {
            let (pos, from, to) = e(c);
            if pos - bottom > y {
                break;
            }
            if from - right <= x && to + left >= x {
                return false;
            }
        }
        let left_side = &self.sides[3];
        let end = self.side_lower_bound(3, x);
        for c in left_side[..end].iter().rev() {
            let (pos, from, to) = e(c);
            if left + pos < x {
                break;
            }
            if from - bottom <= y && to + top >= y {
                return false;
            }
        }
        true
    }
}

/// Exact two-pass Chebyshev distance transform over the minitile walkability grid: 0 for
/// unwalkable cells, 1 on the map border or 8-adjacent to an unwalkable cell, capped at 255.
fn build_clearance(walk: &WalkGrid) -> Vec<u8> {
    let (ww, wh) = (walk.width(), walk.height());
    let mut dist = vec![0u8; ww * wh];
    if ww == 0 || wh == 0 {
        return dist;
    }
    // Border cells are distance 1 if walkable, 0 if unwalkable.
    for x in 0..ww {
        if walk.is_walkable(x, 0) {
            dist[x] = 1;
        }
        if walk.is_walkable(x, wh - 1) {
            dist[(wh - 1) * ww + x] = 1;
        }
    }
    for y in 1..wh.saturating_sub(1) {
        let row = y * ww;
        if walk.is_walkable(0, y) {
            dist[row] = 1;
        }
        if walk.is_walkable(ww - 1, y) {
            dist[row + ww - 1] = 1;
        }
    }
    if ww <= 2 || wh <= 2 {
        return dist;
    }
    // Forward pass over interior cells: top-left, top, top-right, left neighbors.
    for y in 1..wh - 1 {
        let row = y * ww;
        let prev = row - ww;
        for x in 1..ww - 1 {
            if !walk.is_walkable(x, y) {
                continue;
            }
            let n = dist[row + x - 1]
                .min(dist[prev + x - 1])
                .min(dist[prev + x])
                .min(dist[prev + x + 1]);
            dist[row + x] = n.saturating_add(1);
        }
    }
    // Backward pass over interior cells: right, bottom-left, bottom, bottom-right neighbors.
    for y in (1..wh - 1).rev() {
        let row = y * ww;
        let next = row + ww;
        for x in (1..ww - 1).rev() {
            let cur = dist[row + x];
            if cur <= 1 {
                continue;
            }
            let n = dist[row + x + 1]
                .min(dist[next + x - 1])
                .min(dist[next + x])
                .min(dist[next + x + 1]);
            dist[row + x] = cur.min(n.saturating_add(1));
        }
    }
    dist
}

/// Minimum of `clearance` over each 4x4 minitile (32x32 pixel) tile.
fn build_tile_clearance(clearance: &[u8], walk_w: usize, tile_w: usize, tile_h: usize) -> Vec<u8> {
    let mut tile = vec![0u8; tile_w * tile_h];
    for ty in 0..tile_h {
        let base_y = ty * 4;
        for tx in 0..tile_w {
            let base_x = tx * 4;
            let mut m = u8::MAX;
            for dy in 0..4 {
                let row = (base_y + dy) * walk_w + base_x;
                for dx in 0..4 {
                    m = m.min(clearance[row + dx]);
                }
            }
            tile[ty * tile_w + tx] = m;
        }
    }
    tile
}

/// The next cell to start tracing from, scanning from `(x, y)` in row order: the first walkable
/// minitile with a side bit still set. `None` once a full wrap finds none.
fn next_start(walk: &WalkGrid, x: usize, y: usize) -> Option<(usize, usize)> {
    let (ww, wh) = (walk.width(), walk.height());
    let (mut x, mut y) = (x / 4 * 4, y);
    let start = (x, y);
    while (0..4).all(|i| walk.no_sides(x + i, y)) {
        x += 4;
        if x == ww {
            x = 0;
            y += 1;
            if y == wh {
                y = 0;
            }
        }
        if (x, y) == start {
            return None;
        }
    }
    while !walk.is_walkable(x, y) || walk.no_sides(x, y) {
        x += 1;
    }
    Some((x, y))
}

#[cfg(test)]
mod tests {
    use crate::terrain::{MapTiles, Terrain};
    use broodling_tiles::Tileset;

    const W: u8 = 0x01;
    static PATTERNS: [[u8; 16]; 2] = [[0; 16], [W; 16]];
    static MEGATILE_PATTERN: [u16; 2] = [0, 1];
    static GROUP_MEGATILES: [[u16; 16]; 2] = [[0; 16], [1; 16]];
    static GROUP_FLAGS: [u16; 2] = [0, 0];
    static TEST_TILESET: Tileset = Tileset {
        name: "clearance_test",
        group_flags: &GROUP_FLAGS,
        group_megatiles: &GROUP_MEGATILES,
        megatile_pattern: &MEGATILE_PATTERN,
        patterns: &PATTERNS,
    };

    #[test]
    fn clearance_matches_bruteforce_and_outer_corners() {
        let (tw, th) = (12usize, 10usize);
        let mut tiles = vec![0x10u16; tw * th];
        // Punch an unwalkable hole in the middle so interior distances vary across tiles.
        tiles[4 * tw + 5] = 0x00;
        let map = MapTiles {
            width: tw as u16,
            height: th as u16,
            tileset: 0,
            tiles: &tiles,
        };
        let terrain = Terrain::build_with(&map, &TEST_TILESET).expect("builds");
        let c = terrain.contours();
        let (ww, wh) = (c.tile_w * 4, c.tile_h * 4);

        // Each minitile's clearance by brute force: 0 if unwalkable, else the Chebyshev distance
        // in minitiles to the nearest unwalkable or off-map minitile, capped at 255.
        let mut minitile = vec![0u8; ww * wh];
        for my in 0..wh {
            for mx in 0..ww {
                if !terrain.is_walkable((mx * 8) as u16, (my * 8) as u16) {
                    continue;
                }
                let border = mx.min(my).min(ww - 1 - mx).min(wh - 1 - my) + 1;
                let mut best = border;
                for uy in 0..wh {
                    for ux in 0..ww {
                        if !terrain.is_walkable((ux * 8) as u16, (uy * 8) as u16) {
                            best = best.min(mx.abs_diff(ux).max(my.abs_diff(uy)));
                        }
                    }
                }
                minitile[my * ww + mx] = best.min(usize::from(u8::MAX)) as u8;
            }
        }
        // A tile cell holds the minimum over its 4x4 minitiles, exactly.
        let mut values = std::collections::BTreeSet::new();
        for ty in 0..c.tile_h {
            for tx in 0..c.tile_w {
                let want = (0..16)
                    .map(|k| minitile[(ty * 4 + k / 4) * ww + tx * 4 + k % 4])
                    .min()
                    .unwrap();
                assert_eq!(
                    c.tile_clearance[ty * c.tile_w + tx],
                    want,
                    "tile ({tx}, {ty})"
                );
                values.insert(want);
            }
        }
        // The map gives the tiles a spread of values, so the comparison is not vacuous.
        assert!(values.len() >= 4, "tile clearances {values:?}");

        // Verify clear_px is a true lower bound against every contour edge (including outer
        // corners) and is_clear_beyond agrees with clear_px across every threshold.
        for y in (-8..(wh * 8 + 8) as i32).step_by(3) {
            for x in (-8..(ww * 8 + 8) as i32).step_by(3) {
                let clr = c.clear_px(x, y);
                if clr > 0 {
                    for s in 0..4 {
                        for e in c.side(s) {
                            let (dx, dy) = if s % 2 == 0 {
                                let dx = (i32::from(e.from) - x).max(x - i32::from(e.to)).max(0);
                                (dx, (i32::from(e.pos) - y).abs())
                            } else {
                                let dy = (i32::from(e.from) - y).max(y - i32::from(e.to)).max(0);
                                ((i32::from(e.pos) - x).abs(), dy)
                            };
                            assert!(
                                dx.max(dy) >= clr,
                                "clear_px({x},{y})={clr} exceeded dist to {e:?}"
                            );
                        }
                    }
                }
                for needed in [-1, 0, 1, 7, 8, 9, 15, 16, 24, 32, 64, 80, 128, 3000] {
                    assert_eq!(
                        c.is_clear_beyond(x, y, needed),
                        needed >= 0 && clr > needed,
                        "mismatch at ({x},{y}) needed={needed}"
                    );
                }
            }
        }
    }
}
