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
    fn line_of_sight(&self, tx: i32, ty: i32, range: u32, elevation: Elevation) -> Rows {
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
    /// players in `mask` (at most 0xff): clear `mask` and `mask << 8` in each. Each run of a row
    /// that changed is reported to `stamps`. Returns whether any bit changed.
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
        // The columns the map holds, as row bits.
        let (left, right) = ((tx - reach).max(0), (tx + reach).min(w - 1));
        if left > right {
            return false;
        }
        let columns = (u32::MAX >> (31 - (right - left))) << (left - (tx - reach));
        let bits = mask | mask << 8;
        let mut seen = 0;
        for (r, &row) in rows.iter().enumerate().take(2 * reach as usize + 1) {
            let y = ty - reach + r as i32;
            let mut m = row & columns;
            if m == 0 || !(0..h).contains(&y) {
                continue;
            }
            let start = y * w + tx - reach;
            while m != 0 {
                let lo = m.trailing_zeros();
                let run = (!(m >> lo)).trailing_zeros();
                let from = (start + lo as i32) as usize;
                let mut run_seen = 0;
                for f in &mut self.flags[from..from + run as usize] {
                    run_seen |= *f;
                    *f &= !bits;
                }
                if run_seen & bits != 0
                    && let Some(s) = stamps.as_deref_mut()
                {
                    let x = tx - reach + lo as i32;
                    let x1 = x + run as i32 - 1;
                    if run_seen & mask != 0 {
                        s.touch_run(Sampled::Visible, y, x, x1);
                    }
                    if run_seen & (mask << 8) != 0 {
                        s.touch_run(Sampled::Explored, y, x, x1);
                    }
                }
                seen |= run_seen;
                m &= !((u32::MAX >> (32 - run)) << lo);
            }
        }
        seen & bits != 0
    }
}
