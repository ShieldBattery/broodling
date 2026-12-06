//! A memo of ground reveals (vision.md 7, "Precomputed reveals").
//!
//! The tiles a ground reveal reaches depend only on its origin tile, the viewer's height class,
//! the range and the line-of-sight bits (0x07000000) of the tiles around it. Nothing writes those
//! bits after map load: creep retiles only the walkability and creep bits, footprints only the
//! occupied bit. So a reach set computed once stays exact for the whole game, and units that
//! reveal from the same tile on every refresh frame, as buildings do, walk the table once.
//!
//! A slot also remembers which players it revealed to since the last write that may have set
//! vision bits (one that may cover the whole map, [`VisionStamps::touch_all`]). Between such
//! writes vision bits are only cleared, so a reveal of the same set to players it already
//! revealed to changes nothing and is skipped: a worker walking the same tiles between its
//! depot and its mineral field reveals each of them once per refresh.
//!
//! Air reveals, whose set is the table's, share the slots under a fourth class.
//!
//! Direct mapped: a slot holds the last key that hashed to it. The memo is not game state; a
//! copy of a game starts it empty.

use super::tables::{RANGES, Rows};
use super::{Elevation, TileVision, Viewer, VisionStamps};

/// Slots. A power of two.
const SLOTS: usize = 2048;

/// The key of an empty slot: no key has all bits set (its range field would be 15).
const EMPTY: u32 = u32::MAX;

/// Reach sets by origin tile, viewer class and range.
#[derive(Clone, Debug)]
pub struct SightMemo {
    keys: Box<[u32]>,
    rows: Box<[Rows]>,
    /// The players each slot's set was revealed to, and the change number current then.
    done: Box<[(u8, u32)]>,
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
            done: vec![(0, 0); SLOTS].into_boxed_slice(),
        }
    }

    /// Forget every reach set, as when the memo's map changes.
    pub fn clear(&mut self) {
        self.keys.fill(EMPTY);
    }

    /// Forget which players each set was revealed to, as when the change numbers restart.
    pub fn forget_reveals(&mut self) {
        self.done.fill((0, 0));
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
        // An origin off the map, which units never have, is walked and not kept; its changes
        // are reported as one that may cover the whole map.
        let on_map = (tx as u32) < u32::from(self.width) && (ty as u32) < u32::from(self.height);
        if !on_map {
            let changed = self.reveal(x, y, range, viewer, mask);
            if changed {
                stamps.touch_all();
            }
            return changed;
        }
        let class = match viewer {
            Viewer::Ground(Elevation::Low) => 0,
            Viewer::Ground(Elevation::Middle) => 1,
            Viewer::Ground(Elevation::High) => 2,
            Viewer::Air => 3,
        };
        // Tile coordinates are below 256, the range below 16.
        let key = ((ty as u32) << 8 | tx as u32) << 6 | class << 4 | range;
        let slot = (key.wrapping_mul(0x9e37_79b1) >> (32 - SLOTS.trailing_zeros())) as usize;
        if memo.keys[slot] != key {
            memo.rows[slot] = match viewer {
                Viewer::Air => *super::SIGHT_TABLES[range as usize].air(),
                Viewer::Ground(e) => self.line_of_sight(tx, ty, range, e),
            };
            memo.keys[slot] = key;
            memo.done[slot] = (0, 0);
        }
        let (players, at) = &mut memo.done[slot];
        // The mask is at most 0xff.
        let mask8 = mask as u8;
        if stamps.unchanged_since_whole(*at) {
            if mask8 & !*players == 0 {
                return false;
            }
            *players |= mask8;
        } else {
            *players = mask8;
        }
        *at = stamps.now();
        self.clear_rows(&memo.rows[slot], tx, ty, range, mask, Some(stamps))
    }
}
