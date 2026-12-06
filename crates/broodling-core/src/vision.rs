//! Tile vision (vision.md 1.1 to 1.6): which tiles each player 0 to 7 currently sees and has
//! explored.
//!
//! The bits live in the low half of the per-tile flag word whose high half is terrain
//! (`terrain::flags`), at the game's positions, so other specs can quote them:
//!
//! - bits 0..=7: tile is **not** visible to player n;
//! - bits 8..=15: tile is **not** explored by player n.
//!
//! The game owns that array; this module works on a borrowed slice of it ([`TileVision`]). A
//! reveal reads the height bits of the same words for line of sight.

mod memo;
mod rules;
mod stamps;
pub mod tables;
#[cfg(test)]
mod tests;

pub use memo::SightMemo;
pub use rules::{SightState, reveal_mask, sight_range, sight_upgrade};
pub use stamps::{Sampled, TileSamples, VisionStamps};
pub use tables::{CORE, Entry, NO_PREDECESSOR, RANGES, Rows, SIGHT_TABLES, SightTable};

use crate::terrain::flags::{CREEP_ID_BIT, bit};
use broodling_tiles::{Tileset, minitile};

/// The "not visible" bits of a tile word.
pub const NOT_VISIBLE: u32 = 0x00ff;
/// The "not explored" bits of a tile word.
pub const NOT_EXPLORED: u32 = 0xff00;
/// Every vision bit; the value of each word's low half at game start.
pub const VISION_BITS: u32 = NOT_VISIBLE | NOT_EXPLORED;

/// The height class of the minitile a ground viewer stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Elevation {
    Low,
    Middle,
    High,
}

impl Elevation {
    /// The tile bits that stop line of sight past a tile, for a viewer at this height.
    pub const fn blocking(self) -> u32 {
        match self {
            Self::High => bit::BLOCKS_VIEW,
            Self::Middle => bit::BLOCKS_VIEW | bit::HIGH,
            Self::Low => bit::BLOCKS_VIEW | bit::HIGH | bit::MIDDLE,
        }
    }

    /// The class of the minitile under pixel `(x, y)` of a megatile with these minitile flags.
    pub const fn of_minitile(minitiles: &[u8; 16], x: i32, y: i32) -> Self {
        let m = minitiles[(((y >> 3) & 3) * 4 + ((x >> 3) & 3)) as usize];
        if m & minitile::HIGH != 0 {
            Self::High
        } else if m & minitile::MID != 0 {
            Self::Middle
        } else {
            Self::Low
        }
    }

    /// The class at pixel `(x, y)`, given the megatile of the tile holding it **before creep**
    /// (`get_terrain_elevation_at_position`: the creep-original tile when its id is nonzero,
    /// else the current tile). The creep bit 15 of a `Terrain` megatile is ignored.
    pub fn at(tileset: &Tileset, megatile: u16, x: i32, y: i32) -> Self {
        Self::of_minitile(tileset.megatile_minitiles(megatile & !CREEP_ID_BIT), x, y)
    }
}

/// How a reveal propagates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Viewer {
    /// Line of sight from a ground viewer at this height.
    Ground(Elevation),
    /// No line of sight; the table's last nine entries are skipped.
    Air,
}

/// The tile words of a map: `width * height` of them, row-major.
#[derive(Debug)]
pub struct TileVision<'a> {
    flags: &'a mut [u32],
    width: u16,
    height: u16,
}

impl<'a> TileVision<'a> {
    /// # Panics
    /// If `flags` holds fewer than `width * height` words.
    pub fn new(flags: &'a mut [u32], width: u16, height: u16) -> Self {
        assert!(flags.len() >= usize::from(width) * usize::from(height));
        Self {
            flags,
            width,
            height,
        }
    }

    /// The refresh-frame reset (`reset_tile_visibility_for_vision_update`, 1.2): every tile of
    /// the map becomes not visible to every player. Explored bits are untouched.
    pub fn reset_visibility(&mut self) {
        let n = usize::from(self.width) * usize::from(self.height);
        for f in &mut self.flags[..n] {
            *f |= NOT_VISIBLE;
        }
    }

    /// `reveal_fog_area` (1.6): reveal the tiles around pixel `(x, y)` to the players in `mask`.
    /// Does nothing for a `range` of 12 or more or a `mask` above 0xff. Returns whether any
    /// vision bit changed.
    pub fn reveal(&mut self, x: i32, y: i32, range: u32, viewer: Viewer, mask: u32) -> bool {
        if mask > 0xff || range as usize >= RANGES {
            return false;
        }
        let (tx, ty) = (x / 32, y / 32);
        let rows = match viewer {
            Viewer::Air => *SIGHT_TABLES[range as usize].air(),
            Viewer::Ground(elevation) => self.line_of_sight(tx, ty, range, elevation),
        };
        self.clear_rows(&rows, tx, ty, range, mask, None)
    }

    /// The tiles a ground reveal of `range` from tile `(tx, ty)` reaches, as [`Rows`]: walk the
    /// entries in order; a core entry is reached, a later one when a predecessor was reached and
    /// has none of the `elevation`'s blocking bits; a tile off the map is never reached.
    ///
    /// Computed a ring at a time on whole rows and columns of bits. Every predecessor of a ring
    /// `k` tile lies in ring `k - 1`: for a tile `(x, y)` with `|y| > |x|`, the tiles
    /// `(x, y - sgn y)` and the one beside it toward column 0; for `|x| > |y|` the same with
    /// the axes swapped; for a diagonal tile the previous diagonal tile. So the previous
    /// ring's open tiles of row `-k + 1`, shifted one place outward on each side and ORed with
    /// themselves, are the reached tiles of row `-k` (the diagonal ones included), and
    /// likewise for the other three sides; the shape is the same transposed.
    fn line_of_sight(&self, tx: i32, ty: i32, range: u32, elevation: Elevation) -> Rows {
        let table = &SIGHT_TABLES[range as usize];
        let shape = table.shape();
        let h = range as i32 + 1;
        let blocking = elevation.blocking();
        let (w, ht) = (i32::from(self.width), i32::from(self.height));
        // Bit `i` of a row (or a column) is the tile at offset `i - h` along it.
        let span = |lo: i32, hi: i32| -> u32 {
            let (lo, hi) = (lo.max(-h), hi.min(h));
            if lo > hi {
                0
            } else {
                (u32::MAX >> (31 - (hi - lo))) << (lo + h)
            }
        };
        let (cols_on, rows_on) = (span(-tx, w - 1 - tx), span(-ty, ht - 1 - ty));
        let (outward_pos, outward_neg) = (span(1, h), span(-h, -1));
        let grow = |o: u32| o | ((o << 1) & outward_pos) | ((o >> 1) & outward_neg);
        // Of the reached tiles of a row whose offset 0 is tile index `start`, those that let
        // sight through.
        let open_row = |reached: u32, start: i32| -> u32 {
            if reached == 0 {
                return 0;
            }
            let (lo, hi) = (reached.trailing_zeros(), 31 - reached.leading_zeros());
            let from = (start - h + lo as i32) as usize;
            let tiles = &self.flags[from..=from + (hi - lo) as usize];
            let blocked = tiles
                .iter()
                .enumerate()
                .fold(0, |b, (i, &f)| b | u32::from(f & blocking != 0) << i);
            reached & !(blocked << lo)
        };
        // The same for a column whose offset 0 is tile index `start`; each reached tile is
        // also added to `rows` at bit `bit`.
        let open_column = |rows: &mut Rows, reached: u32, start: i32, bit: usize| -> u32 {
            let mut blocked = 0;
            let mut m = reached;
            while m != 0 {
                let i = m.trailing_zeros();
                m &= m - 1;
                rows[i as usize] |= 1 << bit;
                let f = self.flags[(start + (i as i32 - h) * w) as usize];
                blocked |= u32::from(f & blocking != 0) << i;
            }
            reached & !blocked
        };
        let row = |dy: i32| (0..ht).contains(&(ty + dy));
        let column = |dx: i32| (0..w).contains(&(tx + dx));
        let line_start = |dx: i32, dy: i32| (ty + dy) * w + tx + dx;
        let mut rows = [0; tables::MAX_SIDE];
        // Rings 0 and 1, the core: reached where on the map.
        let core = span(-1, 1);
        let core_row = |dy| if row(dy) { core & cols_on } else { 0 };
        let core_column = |dx| if column(dx) { core & rows_on } else { 0 };
        for dy in -1..=1 {
            rows[(dy + h) as usize] = core_row(dy);
        }
        let mut top = open_row(core_row(-1), line_start(0, -1));
        let mut bottom = open_row(core_row(1), line_start(0, 1));
        // The core columns' tiles are in the rows already.
        let mut scratch = [0; tables::MAX_SIDE];
        let mut left = open_column(&mut scratch, core_column(-1), line_start(-1, 0), 0);
        let mut right = open_column(&mut scratch, core_column(1), line_start(1, 0), 0);
        for k in 2..=h {
            let (ring, inner) = (span(-k, k), span(-k + 1, k - 1));
            let (near, far) = ((h - k) as usize, (h + k) as usize);
            // Rows -k and k, with the diagonal tiles at their ends.
            let side_row = |o: u32, dy: i32, s: usize| {
                if row(dy) {
                    grow(o) & ring & shape[s] & cols_on
                } else {
                    0
                }
            };
            let (reach_top, reach_bottom) = (side_row(top, -k, near), side_row(bottom, k, far));
            rows[near] |= reach_top;
            rows[far] |= reach_bottom;
            top = open_row(reach_top, line_start(0, -k));
            bottom = open_row(reach_bottom, line_start(0, k));
            // Columns -k and k between the diagonal tiles, which come from the rows.
            let side_column = |o: u32, dx: i32, s: usize| {
                if column(dx) {
                    grow(o) & inner & shape[s] & rows_on
                } else {
                    0
                }
            };
            let (reach_left, reach_right) =
                (side_column(left, -k, near), side_column(right, k, far));
            let corners = |at: usize| ((top >> at) & 1) << near | ((bottom >> at) & 1) << far;
            left = open_column(&mut rows, reach_left, line_start(-k, 0), near) | corners(near);
            right = open_column(&mut rows, reach_right, line_start(k, 0), far) | corners(far);
        }
        debug_assert_eq!(
            rows,
            self.line_of_sight_by_entries(tx, ty, range, elevation),
            "line of sight by rings differs from the walk"
        );
        rows
    }

    /// [`Self::line_of_sight`] entry by entry in the table's order, as the game walks it.
    fn line_of_sight_by_entries(&self, tx: i32, ty: i32, range: u32, elevation: Elevation) -> Rows {
        let links = SIGHT_TABLES[range as usize].links();
        let reach = range as i32 + 1;
        let blocking = elevation.blocking();
        let (w, h) = (u32::from(self.width), u32::from(self.height));
        // Slot k + 1: entry k was reached and lets sight through. Slot 0, which the core
        // entries name, is always open.
        let mut open = [false; tables::MAX_ENTRIES + 1];
        open[0] = true;
        let mut rows = [0; tables::MAX_SIDE];
        for (k, l) in links.iter().enumerate() {
            let (dx, dy) = (i32::from(l.dx), i32::from(l.dy));
            let (x, y) = ((tx + dx) as u32, (ty + dy) as u32);
            let on_map = x < w && y < h;
            let reached = on_map & (open[usize::from(l.via[0])] | open[usize::from(l.via[1])]);
            rows[(dy + reach) as usize] |= u32::from(reached) << (dx + reach);
            // Off the map the read goes to tile 0, and is not used.
            let f = self.flags[if on_map { (y * w + x) as usize } else { 0 }];
            open[k + 1] = reached & (f & blocking == 0);
        }
        rows
    }

    /// Reveal the in-map tiles of `rows`, placed for `range` around tile `(tx, ty)`, to the
    /// players in `mask` (at most 0xff): clear `mask` and `mask << 8` in each. Each row that
    /// changed is reported to `stamps` from its first tile to its last. Returns whether any bit
    /// changed.
    fn clear_rows(
        &mut self,
        rows: &Rows,
        tx: i32,
        ty: i32,
        range: u32,
        mask: u32,
        mut stamps: Option<&mut VisionStamps>,
    ) -> bool {
        if let Some(s) = stamps.as_deref_mut() {
            s.begin();
        }
        let reach = range as i32 + 1;
        let (w, h) = (i32::from(self.width), i32::from(self.height));
        // The columns and rows the map holds.
        let (left, right) = ((tx - reach).max(0), (tx + reach).min(w - 1));
        let (top, bottom) = ((ty - reach).max(0), (ty + reach).min(h - 1));
        if left > right || top > bottom {
            return false;
        }
        let columns = (u32::MAX >> (31 - (right - left))) << (left - (tx - reach));
        let bits = mask | mask << 8;
        let mut seen = 0;
        for y in top..=bottom {
            let m = rows[(y - ty + reach) as usize] & columns;
            if m == 0 {
                continue;
            }
            let (lo, hi) = (m.trailing_zeros(), 31 - m.leading_zeros());
            let from = (y * w + tx - reach + lo as i32) as usize;
            let tiles = &mut self.flags[from..=from + (hi - lo) as usize];
            let mut row_seen = 0;
            if m >> lo == u32::MAX >> (31 - (hi - lo)) {
                for f in tiles {
                    row_seen |= *f;
                    *f &= !bits;
                }
            } else {
                for (i, f) in tiles.iter_mut().enumerate() {
                    // All of `bits` for a tile of the set, none for one in a gap.
                    let clear = bits & ((m >> (lo as usize + i)) & 1).wrapping_neg();
                    row_seen |= *f & clear;
                    *f &= !clear;
                }
            }
            if row_seen & bits != 0
                && let Some(s) = stamps.as_deref_mut()
            {
                let x = tx - reach + lo as i32;
                let x1 = tx - reach + hi as i32;
                if row_seen & mask != 0 {
                    s.touch_run(Sampled::Visible, y, x, x1);
                }
                if row_seen & (mask << 8) != 0 {
                    s.touch_run(Sampled::Explored, y, x, x1);
                }
            }
            seen |= row_seen;
        }
        seen & bits != 0
    }
}
