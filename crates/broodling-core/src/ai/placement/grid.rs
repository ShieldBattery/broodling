//! The computer AI's placement grid (`AiPlacementGrid`, 64 × 64 bytes in the game): the pure
//! parts of the search, with no game state. The game keeps a byte per cell that is only ever 0
//! or 1, so here a row is one `u64`, bit `col` set for a non-zero cell.
//!
//! Cell `(row, col)` stands for the building's top-left tile `(ctx - 32 + col, cty - 32 + row)`,
//! where `(ctx, cty)` is the search center's tile.

use crate::geom::Point;

/// The grid's side.
pub const SIDE: usize = 64;
/// A row's cells off its edge columns: columns 1 to 62.
const INTERIOR: u64 = !1 & !(1 << 63);

/// The placement grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid(pub [u64; SIDE]);

impl Grid {
    pub const EMPTY: Self = Self([0; SIDE]);

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&r| r == 0)
    }

    #[cfg(test)]
    pub fn get(&self, row: usize, col: usize) -> bool {
        self.0[row] >> col & 1 != 0
    }

    pub fn set(&mut self, row: usize, col: usize) {
        self.0[row] |= 1 << col;
    }

    pub fn clear(&mut self, row: usize, col: usize) {
        self.0[row] &= !(1 << col);
    }

    /// The non-zero cells, row-major: rows ascending, columns ascending within a row. The
    /// game's scans all run in this order.
    pub fn cells(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.0.iter().enumerate().flat_map(|(row, &bits)| {
            let mut b = bits;
            std::iter::from_fn(move || {
                (b != 0).then(|| {
                    let col = b.trailing_zeros() as usize;
                    b &= b - 1;
                    (row, col)
                })
            })
        })
    }

    /// Clears each non-zero cell `keep` rejects, asked in scan order.
    pub fn retain(&mut self, mut keep: impl FnMut(usize, usize) -> bool) {
        let snapshot = *self;
        for (row, col) in snapshot.cells() {
            if !keep(row, col) {
                self.clear(row, col);
            }
        }
    }

    /// Clears the cells of rows `row0 .. row0 + rows` and columns `col0 .. col0 + cols`, those
    /// outside the grid skipped.
    pub fn clear_rect(&mut self, row0: i32, col0: i32, rows: i32, cols: i32) {
        let (c0, c1) = (col0.max(0), (col0 + cols).min(SIDE as i32));
        if c0 >= c1 {
            return;
        }
        let width = (c1 - c0) as u32;
        let mask = if width == 64 {
            u64::MAX
        } else {
            ((1u64 << width) - 1) << c0
        };
        for row in row0.max(0)..(row0 + rows).min(SIDE as i32) {
            self.0[row as usize] &= !mask;
        }
    }

    /// `clear_ai_placement_grid_for_obstacle(ow, oh, ox, oy, id, grid, center, m)`:
    /// clears every cell whose footprint of `size` tiles, grown by `m` tiles on each side,
    /// overlaps the obstacle tiles `[ox - ow/2, ox - ow/2 + ow - 1] × [oy - oh/2, ...]`.
    /// `center` is the search center's tile.
    pub fn clear_obstacle(
        &mut self,
        (ow, oh): (u32, u32),
        (ox, oy): (i32, i32),
        size: (i32, i32),
        center: (i32, i32),
        m: i32,
    ) {
        let (bw, bh) = size;
        let (ctx, cty) = center;
        // As read: the first column is `ox - ow/2 - bw - m - ctx + 33`, and the span
        // `ow - 1 + 2m + bw` cells; rows likewise.
        let col0 = ox - (ow / 2) as i32 - bw - m - ctx + 33;
        let row0 = oy - (oh / 2) as i32 - bh - m - cty + 33;
        let cols = ow as i32 - 1 + 2 * m + bw;
        let rows = oh as i32 - 1 + 2 * m + bh;
        self.clear_rect(row0, col0, rows, cols);
    }

    /// `filter_ai_placement_grid_for_town_corridors`: the corridor lines through
    /// the center cleared in table order; if any line leaves the grid empty, the grid goes back
    /// to what it was before the first line.
    pub fn clear_corridors(&mut self) {
        let copy = *self;
        for &line in &CORRIDORS {
            match line {
                Line::Col(c) => self.0.iter_mut().for_each(|r| *r &= !(1 << c)),
                Line::Row(r) => self.0[r] = 0,
            }
            if self.is_empty() {
                *self = copy;
                return;
            }
        }
    }

    /// The erosion of `filter_ai_placement_grid_for_building_spacing`: a cell
    /// stays only off the grid's edge rows and columns and with all eight neighbors non-zero
    /// in `copy`.
    pub fn erode(&mut self, copy: &Self) {
        self.0[0] = 0;
        self.0[SIDE - 1] = 0;
        for row in 1..SIDE - 1 {
            let a = copy.0[row - 1] & copy.0[row + 1];
            let b = copy.0[row];
            // Bit c of `x << 1` is x's bit c - 1; of `x >> 1`, bit c + 1.
            let keep = (a << 1) & a & (a >> 1) & (b << 1) & (b >> 1);
            self.0[row] &= keep & INTERIOR;
        }
    }

    /// The stamp of `filter_ai_placement_grid_for_static_defense_spacing`: the
    /// mask's `x` cells cleared with its top-left at `(row0, col0)`, rows past the grid ending
    /// the stamp and those before it skipped.
    pub fn stamp(&mut self, mask: &[&str], row0: i32, col0: i32) {
        for (r, line) in mask.iter().enumerate() {
            let j = row0 + r as i32;
            if j >= SIDE as i32 {
                return;
            }
            if j < 0 {
                continue;
            }
            for (c, &b) in line.as_bytes().iter().enumerate() {
                let col = col0 + c as i32;
                if (0..SIDE as i32).contains(&col) && b == b'x' {
                    self.clear(j as usize, col as usize);
                }
            }
        }
    }
}

/// One corridor line: a whole grid column or row.
#[derive(Clone, Copy)]
enum Line {
    Col(usize),
    Row(usize),
}

/// `ai_town_placement_corridors`, in table order.
const CORRIDORS: [Line; 13] = [
    Line::Col(32),
    Line::Row(32),
    Line::Col(31),
    Line::Row(31),
    Line::Col(33),
    Line::Row(33),
    Line::Col(30),
    Line::Col(29),
    Line::Row(30),
    Line::Col(28),
    Line::Row(29),
    Line::Col(27),
    Line::Row(28),
];

/// The static defense spacing masks, profiles 0 to 3, rows top to bottom: `x` clears.
pub const SPACING_MASKS: [&[&str]; 4] = [
    &[
        "......xxxxx......",
        "....xxxxxxxxx....",
        "...xxxxxxxxxxx...",
        "..xxxxxxxxxxxxx..",
        ".xxxxxxxxxxxxxxx.",
        ".xxxxxxxxxxxxxxx.",
        "xxxxxxxxxxxxxxxxx",
        "xxxxxxxxxxxxxxxxx",
        "xxxxxxxxxxxxxxxxx",
        "xxxxxxxxxxxxxxxxx",
        "xxxxxxxxxxxxxxxxx",
        ".xxxxxxxxxxxxxxx.",
        ".xxxxxxxxxxxxxxx.",
        "..xxxxxxxxxxxxx..",
        "...xxxxxxxxxxx...",
        "....xxxxxxxxx....",
        "......xxxxx......",
    ],
    &[
        "....xxxxx....",
        "...xxxxxxx...",
        "..xxxxxxxxx..",
        ".xxxxxxxxxxx.",
        "xxxxxxxxxxxxx",
        "xxxxxxxxxxxxx",
        "xxxxxxxxxxxxx",
        "xxxxxxxxxxxxx",
        "xxxxxxxxxxxxx",
        ".xxxxxxxxxxx.",
        "..xxxxxxxxx..",
        "...xxxxxxx...",
        "....xxxxx....",
    ],
    &[
        "...xxx...",
        ".xxxxxxx.",
        ".xxxxxxx.",
        "xxxxxxxxx",
        "xxxxxxxxx",
        "xxxxxxxxx",
        ".xxxxxxx.",
        ".xxxxxxx.",
        "...xxx...",
    ],
    &[".xxx.", "xxxxx", "xxxxx", "xxxxx", ".xxx."],
];

/// Not yet a pick (`99999999`).
pub const FAR: u32 = 99_999_999;

/// The scoring of `ai_place_building`: the first cell with the least distance
/// within the radius, else the first with the least beyond it. The beyond-radius best carries
/// over from one pass to the next; the within-radius one does not.
#[derive(Clone, Copy, Debug)]
pub struct Picker {
    radius: u32,
    best_in: u32,
    best_out: u32,
    pick_in: (i32, i32),
    pick_out: (i32, i32),
}

impl Picker {
    pub const fn new(radius: u32) -> Self {
        Self {
            radius,
            best_in: FAR,
            best_out: FAR,
            pick_in: (0, 0),
            pick_out: (0, 0),
        }
    }

    /// Starts a pass.
    pub fn start_pass(&mut self) {
        self.best_in = FAR;
    }

    /// Current best within-radius distance (or [`FAR`] if none yet).
    pub const fn best_in(&self) -> u32 {
        self.best_in
    }

    /// A cell's top-left tile at path distance `d` from the target, in scan order.
    pub fn offer(&mut self, d: u32, tile: (i32, i32)) {
        if d >= self.best_in {
            return;
        }
        if d <= self.radius {
            self.best_in = d;
            self.pick_in = tile;
        } else if d < self.best_out {
            self.best_out = d;
            self.pick_out = tile;
        }
    }

    /// The pass's pick, if any.
    pub fn pick(&self) -> Option<(i32, i32)> {
        if self.best_in != FAR {
            Some(self.pick_in)
        } else if self.best_out != FAR {
            Some(self.pick_out)
        } else {
            None
        }
    }
}

/// The order position of a building whose top-left tile is `tile`: the footprint's center,
/// `tx * 32 + pw / 2` (signed halving), as `construction.md` 1.1 has it.
pub fn center_of(tile: (i32, i32), [pw, ph]: [i16; 2]) -> Point {
    Point::new(
        (tile.0 * 32 + i32::from(pw) / 2) as i16,
        (tile.1 * 32 + i32::from(ph) / 2) as i16,
    )
}

/// A cell's sample pixel: inside its top-left tile, at the center's offset within its tile.
pub fn sample(center: Point, row: usize, col: usize) -> Point {
    Point::new(
        (i32::from(center.x) - 1024 + 32 * col as i32) as i16,
        (i32::from(center.y) - 1024 + 32 * row as i32) as i16,
    )
}

/// A pixel coordinate's tile, signed division truncating toward zero.
pub const fn tile(v: i16) -> i32 {
    v as i32 / 32
}

#[cfg(test)]
#[path = "grid_tests.rs"]
mod tests;
