//! A memo of ground reveals (vision.md 7, "Precomputed reveals").
//!
//! The tiles a ground reveal reaches depend only on its origin tile, the viewer's height class,
//! the range and the line-of-sight bits (0x07000000) of the tiles around it. Nothing writes those
//! bits after map load: creep retiles only the walkability and creep bits, footprints only the
//! occupied bit. So a reach set computed once stays exact for the whole game, and units that
//! reveal from the same tile on every refresh frame, as buildings do, walk the table once.
//!
//! Direct mapped: a slot holds the last key that hashed to it. The memo is not game state; a
//! copy of a game starts it empty.

use super::tables::{RANGES, Rows};
use super::{Elevation, TileVision, Viewer, VisionStamps};

/// Slots. A power of two.
const SLOTS: usize = 2048;

/// The key of an empty slot: no key has all bits set (its range field would be 15).
const EMPTY: u32 = u32::MAX;

/// Ground reach sets by origin tile, height class and range.
#[derive(Clone, Debug)]
pub struct SightMemo {
    keys: Box<[u32]>,
    rows: Box<[Rows]>,
}

impl Default for SightMemo {
    fn default() -> Self {
        Self::new()
    }
}

impl SightMemo {
    /// An empty memo. It allocates: make it in set-up.
    pub fn new() -> Self {
        Self {
            keys: vec![EMPTY; SLOTS].into_boxed_slice(),
            rows: vec![[0; super::tables::MAX_SIDE]; SLOTS].into_boxed_slice(),
        }
    }

    /// Forget every reach set, as when the memo's map changes.
    pub fn clear(&mut self) {
        self.keys.fill(EMPTY);
    }
}

impl TileVision<'_> {
    /// [`Self::reveal`], with ground reach sets kept in `memo` for later reveals on the same
    /// map and the changed tiles reported to `stamps`. Returns whether any vision bit changed.
    pub fn reveal_with(
        &mut self,
        memo: &mut SightMemo,
        stamps: &mut VisionStamps,
        (x, y): (i32, i32),
        range: u32,
        viewer: Viewer,
        mask: u32,
    ) -> bool {
        if mask > 0xff || range as usize >= RANGES {
            return false;
        }
        let (tx, ty) = (x / 32, y / 32);
        let elevation = match viewer {
            Viewer::Air => {
                let rows = super::SIGHT_TABLES[range as usize].air();
                return self.clear_rows(rows, tx, ty, range, mask, Some(stamps));
            }
            Viewer::Ground(e) => e,
        };
        // An origin off the map, which units never have, is walked and not kept.
        let on_map = (tx as u32) < u32::from(self.width) && (ty as u32) < u32::from(self.height);
        let rows = if on_map {
            let class = match elevation {
                Elevation::Low => 0,
                Elevation::Middle => 1,
                Elevation::High => 2,
            };
            // Tile coordinates are below 256, the range below 16.
            let key = ((ty as u32) << 8 | tx as u32) << 6 | class << 4 | range;
            let slot = (key.wrapping_mul(0x9e37_79b1) >> (32 - SLOTS.trailing_zeros())) as usize;
            if memo.keys[slot] != key {
                memo.rows[slot] = self.line_of_sight(tx, ty, range, elevation);
                memo.keys[slot] = key;
            }
            memo.rows[slot]
        } else {
            self.line_of_sight(tx, ty, range, elevation)
        };
        self.clear_rows(&rows, tx, ty, range, mask, Some(stamps))
    }
}
