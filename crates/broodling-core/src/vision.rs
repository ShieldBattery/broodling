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

mod rules;
pub mod tables;
#[cfg(test)]
mod tests;

pub use rules::{SightState, reveal_mask, sight_range, sight_upgrade};
pub use tables::{CORE, Entry, NO_PREDECESSOR, RANGES, SIGHT_TABLES, SightTable};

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
    /// Does nothing for a `range` of 12 or more or a `mask` above 0xff.
    pub fn reveal(&mut self, x: i32, y: i32, range: u32, viewer: Viewer, mask: u32) {
        if mask > 0xff || range as usize >= RANGES {
            return;
        }
        let entries = SIGHT_TABLES[range as usize].entries();
        let clear = !(mask | mask << 8);
        let (tx, ty) = (x / 32, y / 32);
        match viewer {
            Viewer::Air => {
                for e in &entries[..entries.len() - CORE] {
                    if let Some(i) = self.index(tx + i32::from(e.dx), ty + i32::from(e.dy)) {
                        self.flags[i] &= clear;
                    }
                }
            }
            Viewer::Ground(elevation) => {
                let blocking = elevation.blocking();
                // Whether each entry was revealed in this call and lets sight through.
                let mut open = [false; tables::MAX_ENTRIES];
                for (k, e) in entries.iter().enumerate() {
                    let reached = k < CORE
                        || e.pred
                            .iter()
                            .any(|&p| p != NO_PREDECESSOR && open[usize::from(p)]);
                    if !reached {
                        continue;
                    }
                    if let Some(i) = self.index(tx + i32::from(e.dx), ty + i32::from(e.dy)) {
                        let f = &mut self.flags[i];
                        *f &= clear;
                        open[k] = *f & blocking == 0;
                    }
                }
            }
        }
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        let inside =
            (0..i32::from(self.width)).contains(&x) && (0..i32::from(self.height)).contains(&y);
        inside.then(|| y as usize * usize::from(self.width) + x as usize)
    }
}
