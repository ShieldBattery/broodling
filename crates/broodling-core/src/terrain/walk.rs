//! The minitile (8x8 pixel) walkability grid the region and contour builders work on. It only
//! exists while building.
//!
//! Each cell is a byte: 0x80 marks an unwalkable minitile, and for a walkable one bit `d` marks
//! that the side in direction `d` (0 up, 1 right, 2 down, 3 left) borders an unwalkable minitile
//! or the map edge. Unwalkable cells never carry side bits.
//!
//! The game's grid is 1024 cells wide whatever the map size. Nothing here depends on that: the
//! diagonal neighbour checks only run where the neighbour tile exists, and contour tracing never
//! steps across a side marked as the map edge, so no read leaves the map. Reads outside it would
//! see an empty cell (walkable, no sides), like the zeroed padding of the game's array.

use super::flags::CREEP_ID_BIT;
use broodling_tiles::{Tileset, minitile};

const UNWALKABLE: u8 = 0x80;
const SIDES: u8 = 0x0f;

pub(super) struct WalkGrid {
    width: usize,
    height: usize,
    cells: Vec<u8>,
}

impl WalkGrid {
    /// The grid of a map `width` x `height` tiles with the given megatile per tile.
    pub(super) fn new(width: usize, height: usize, megatiles: &[u16], tileset: &Tileset) -> Self {
        let (ww, wh) = (width * 4, height * 4);
        let mut cells = vec![0u8; ww * wh];
        for (i, &megatile) in megatiles.iter().enumerate() {
            let (tx, ty) = (i % width, i / width);
            let minis = tileset.megatile_minitiles(megatile & !CREEP_ID_BIT);
            for (m, &flags) in minis.iter().enumerate() {
                if flags & minitile::WALKABLE == 0 {
                    cells[(ty * 4 + m / 4) * ww + tx * 4 + m % 4] = UNWALKABLE;
                }
            }
        }
        let mut grid = Self {
            width: ww,
            height: wh,
            cells,
        };
        grid.mark_console_area();
        grid.mark_sides();
        grid
    }

    /// The bottom strip the original console covered is unwalkable: 20 minitiles at each end of
    /// the last 8 rows, and the whole of the last 4.
    fn mark_console_area(&mut self) {
        let (ww, wh) = (self.width, self.height);
        if wh < 8 {
            return;
        }
        for y in wh - 8..wh {
            let full = y >= wh - 4;
            for x in 0..ww {
                if full || x < 20 || (ww >= 20 && x >= ww - 20) {
                    self.cells[y * ww + x] = UNWALKABLE;
                }
            }
        }
    }

    fn mark_sides(&mut self) {
        let (ww, wh) = (self.width, self.height);
        for y in 0..wh {
            for x in 0..ww {
                if !self.is_walkable(x, y) {
                    continue;
                }
                let mut sides = 0;
                if y == 0 || !self.is_walkable(x, y - 1) {
                    sides |= 1;
                }
                if x == ww - 1 || !self.is_walkable(x + 1, y) {
                    sides |= 2;
                }
                if y == wh - 1 || !self.is_walkable(x, y + 1) {
                    sides |= 4;
                }
                if x == 0 || !self.is_walkable(x - 1, y) {
                    sides |= 8;
                }
                self.cells[y * ww + x] |= sides;
            }
        }
    }

    pub(super) const fn width(&self) -> usize {
        self.width
    }

    pub(super) const fn height(&self) -> usize {
        self.height
    }

    /// The cell at `(x, y)`; outside the map (including wrapped negative coordinates) is empty.
    fn cell(&self, x: usize, y: usize) -> u8 {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x]
        } else {
            0
        }
    }

    pub(super) fn is_walkable(&self, x: usize, y: usize) -> bool {
        self.cell(x, y) & UNWALKABLE == 0
    }

    /// True if no side bit is set (an unwalkable cell has none).
    pub(super) fn no_sides(&self, x: usize, y: usize) -> bool {
        self.cell(x, y) & SIDES == 0
    }

    /// True if side `dir` borders unwalkable ground.
    pub(super) fn side(&self, x: usize, y: usize, dir: usize) -> bool {
        self.cell(x, y) & 1 << dir != 0
    }

    /// Toggle side `dir`. Outside the map nothing changes.
    pub(super) fn flip_side(&mut self, x: usize, y: usize, dir: usize) {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x] ^= 1 << dir;
        }
    }

    /// How many of the four minitiles `(x..x + 4, y)` are walkable.
    pub(super) fn walkable_row(&self, x: usize, y: usize) -> usize {
        (0..4)
            .filter(|&i| self.is_walkable(x.wrapping_add(i), y))
            .count()
    }

    /// How many of the four minitiles `(x, y..y + 4)` are walkable.
    pub(super) fn walkable_column(&self, x: usize, y: usize) -> usize {
        (0..4)
            .filter(|&i| self.is_walkable(x, y.wrapping_add(i)))
            .count()
    }

    /// True if the 2x2 minitiles at `(x, y)` are all walkable.
    pub(super) fn walkable_2x2(&self, x: usize, y: usize) -> bool {
        self.is_walkable(x, y)
            && self.is_walkable(x + 1, y)
            && self.is_walkable(x, y + 1)
            && self.is_walkable(x + 1, y + 1)
    }
}
