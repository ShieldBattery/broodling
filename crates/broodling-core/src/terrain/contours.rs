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

/// The four sorted contour arrays, by side.
#[derive(Clone, Debug, Default)]
pub struct Contours {
    sides: [Vec<Contour>; 4],
    chunks: ContourChunks,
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

    pub(super) fn build(walk: &mut WalkGrid) -> Self {
        let mut c = Self::default();
        let (mut next_x, mut next_y) = (0, 0);
        while let Some((x, y)) = next_start(walk, next_x, next_y) {
            (next_x, next_y) = (x, y);
            c.trace(walk, x, y);
        }
        for side in &mut c.sides {
            side.sort_by_key(|e| (e.pos, e.from));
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
        let e = |c: &Contour| (i32::from(c.pos), i32::from(c.from), i32::from(c.to));
        let top_side = &self.sides[0];
        let end = top_side.partition_point(|c| i32::from(c.pos) < y);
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
        let start = right_side.partition_point(|c| i32::from(c.pos) <= x);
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
        let start = bottom_side.partition_point(|c| i32::from(c.pos) <= y);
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
        let end = left_side.partition_point(|c| i32::from(c.pos) < x);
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
