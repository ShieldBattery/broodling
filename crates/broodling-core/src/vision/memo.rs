//! A memo of ground reveals (vision.md 7, "Precomputed reveals").
//!
//! The tiles a ground reveal reaches depend only on its origin tile, the viewer's height class,
//! the range and the line-of-sight bits (0x07000000) of the tiles around it. Nothing writes those
//! bits after map load: creep retiles only the walkability and creep bits, footprints only the
//! occupied bit. So a reach set computed once stays exact for the whole game, and units that
//! reveal from the same tile on every refresh frame, as buildings do, walk the table once.
//!
//! A slot also remembers which players it revealed to since the last write that may have cleared
//! vision bits (one that may cover the whole map, [`VisionStamps::touch_all`] or the refresh
//! reset's [`VisionStamps::touch_all_visible`]). Between such writes vision bits are only set, so
//! a reveal of the same set to players it already revealed to changes nothing and is skipped: a
//! worker walking the same tiles between its depot and its mineral field reveals each of them
//! once per refresh.
//!
//! Air reveals, whose set is the table's, share the slots under a fourth class for that skip;
//! their slots keep no set. Ground reveals in open areas (no blocking tile inside the inner
//! `(2*range + 1)^2` box) likewise flag `full_shape` and reuse the compact static shape table
//! without touching `sets`.
//!
//! Four-way set associative: a key hashes to a set of four slots, and a new key takes the one
//! chosen by 3-bit tree pseudo-LRU. Sets are kept as [`Rows`] so a hit hands its row masks
//! straight to revealing without unpacking. The memo also caches uniform-elevation map tiles
//! (2 bits per tile) to avoid repeated `megatiles` and `Tileset` lookups on ground reveals.
//! The memo is not game state; a copy of a game starts it empty.

use std::sync::OnceLock;

use broodling_tiles::minitile;

use super::bitplanes::TileBitplanes;
use super::los::Los;
use super::tables::{MAX_SIDE, RANGES, Rows};
use super::{Elevation, SIGHT_TABLES, Viewer, VisionStamps, line_of_sight_on_flags};
use crate::terrain::Terrain;
use crate::terrain::flags::CREEP_ID_BIT;

/// Slots per set.
const WAYS: usize = 4;
/// Sets. A power of two.
const SETS: usize = 512;

/// The key of an empty slot: no key has all bits set (its range field would be 15).
const EMPTY: u32 = u32::MAX;

/// Default number of packed elevation bytes (for tests without an explicit map tile count).
const DEFAULT_TILE_ELEV_BYTES: usize = (256 * 256) / 4;

/// Contiguous L1-friendly copies of each range's static shape and air row masks (2.4 KB total,
/// avoiding the 8 KB stride between entries of [`SIGHT_TABLES`]).
#[derive(Debug)]
struct CompactRows {
    shape: [Rows; RANGES],
    air: [Rows; RANGES],
}

static COMPACT_ROWS: OnceLock<CompactRows> = OnceLock::new();

fn compact_rows() -> &'static CompactRows {
    COMPACT_ROWS.get_or_init(|| CompactRows {
        shape: core::array::from_fn(|r| *SIGHT_TABLES[r].shape()),
        air: core::array::from_fn(|r| *SIGHT_TABLES[r].air()),
    })
}

/// Metadata for one 4-way associative set, packed into 32 bytes (two sets per 64-byte cache line;
/// 16 KB total across 512 sets) so lookups stay L1-resident.
#[derive(Clone, Copy, Debug)]
#[repr(C, align(32))]
struct SetMeta {
    keys: [u32; WAYS],
    done_epoch: [u16; WAYS],
    done_players: [u8; WAYS],
    /// Bit `w` is set when way `w` is an open-area ground reveal whose reach set equals the
    /// sight table's full shape clipped to the map (so `sets[slot]` is neither written nor read).
    full_shape: u8,
    /// 3-bit tree pseudo-LRU state (`bit 0`: victim half; `bit 1`: victim in `{0, 1}`;
    /// `bit 2`: victim in `{2, 3}`).
    plru: u8,
    _pad: [u8; 2],
}

const _: () = assert!(size_of::<SetMeta>() == 32);

impl Default for SetMeta {
    fn default() -> Self {
        Self {
            keys: [EMPTY; WAYS],
            done_epoch: [0; WAYS],
            done_players: [0; WAYS],
            full_shape: 0,
            plru: 0,
            _pad: [0; 2],
        }
    }
}

/// Reach sets by origin tile, viewer class and range, plus a per-tile uniform-elevation cache.
#[derive(Clone, Debug)]
pub struct SightMemo {
    meta: Box<[SetMeta]>,
    /// Change stamp of the last observed whole-map vision change. While
    /// `stamps.unchanged_since_whole(epoch_stamp)` holds, `epoch` stays valid.
    epoch_stamp: u32,
    /// Monotonic whole-map reveal epoch (`1..=u16::MAX`; `0` never matches).
    epoch: u16,
    sets: Box<[Rows]>,
    /// 2 bits per map tile (`0`: unknown or mixed minitiles; `1`: Low; `2`: Middle; `3`: High).
    tile_elev: Box<[u8]>,
    compact: &'static CompactRows,
}

impl Default for SightMemo {
    fn default() -> Self {
        Self::new()
    }
}

impl SightMemo {
    /// An empty memo sized for up to a 256x256 map. It allocates: make it in set-up.
    pub fn new() -> Self {
        Self::for_tiles(DEFAULT_TILE_ELEV_BYTES * 4)
    }

    /// An empty memo with its uniform-elevation cache sized for `tile_count` map tiles.
    pub fn for_tiles(tile_count: usize) -> Self {
        let elev_bytes = tile_count.div_ceil(4).max(1);
        Self {
            meta: vec![SetMeta::default(); SETS].into_boxed_slice(),
            epoch_stamp: 0,
            epoch: 1,
            sets: vec![[0; MAX_SIDE]; SETS * WAYS].into_boxed_slice(),
            tile_elev: vec![0; elev_bytes].into_boxed_slice(),
            compact: compact_rows(),
        }
    }

    /// Forget every reach set and cached tile elevation, as when the memo's map changes.
    pub fn clear(&mut self) {
        self.meta.fill(SetMeta::default());
        self.epoch_stamp = 0;
        self.epoch = 1;
        self.tile_elev.fill(0);
    }

    /// Forget which players each set was revealed to, as when the change numbers restart.
    pub fn forget_reveals(&mut self) {
        self.epoch_stamp = 0;
        self.epoch = 1;
        for m in &mut self.meta {
            m.done_epoch = [0; WAYS];
            m.done_players = [0; WAYS];
        }
    }

    /// Advance the reveal epoch if a whole-map vision change occurred since `epoch_stamp`.
    #[inline(always)]
    fn sync_epoch(&mut self, stamps: &VisionStamps) -> u16 {
        if !stamps.unchanged_since_whole(self.epoch_stamp) {
            self.advance_epoch(stamps.now());
        }
        self.epoch
    }

    #[inline(never)]
    fn advance_epoch(&mut self, now: u32) {
        self.epoch_stamp = now;
        let next = self.epoch.wrapping_add(1);
        if next == 0 {
            self.epoch = 1;
            for m in &mut self.meta {
                m.done_epoch = [0; WAYS];
            }
        } else {
            self.epoch = next;
        }
    }

    /// Ground elevation at on-map tile `tile_idx` and pixel `(x, y)`, cached for tiles whose
    /// 16 minitiles all share one elevation class.
    #[inline(always)]
    pub(crate) fn elevation_at(
        &mut self,
        terrain: &Terrain,
        tile_idx: usize,
        x: i32,
        y: i32,
    ) -> Elevation {
        let byte_idx = tile_idx >> 2;
        if let Some(&byte) = self.tile_elev.get(byte_idx) {
            let shift = (tile_idx & 3) * 2;
            let code = (byte >> shift) & 3;
            if code != 0 {
                let elev = match code {
                    1 => Elevation::Low,
                    2 => Elevation::Middle,
                    _ => Elevation::High,
                };
                debug_assert_eq!(
                    elev,
                    Elevation::at(terrain.tileset(), terrain.megatiles()[tile_idx], x, y),
                    "cached tile elevation differs from terrain"
                );
                return elev;
            }
        }
        self.elevation_at_miss(terrain, tile_idx, x, y)
    }

    #[inline(never)]
    fn elevation_at_miss(
        &mut self,
        terrain: &Terrain,
        tile_idx: usize,
        x: i32,
        y: i32,
    ) -> Elevation {
        let megatile = terrain.megatiles()[tile_idx];
        let minitiles = terrain
            .tileset()
            .megatile_minitiles(megatile & !CREEP_ID_BIT);
        let elev = Elevation::of_minitile(minitiles, x, y);
        let class_of = |m: u8| -> u8 {
            if m & minitile::HIGH != 0 {
                3
            } else if m & minitile::MID != 0 {
                2
            } else {
                1
            }
        };
        let c0 = class_of(minitiles[0]);
        if minitiles[1..].iter().all(|&m| class_of(m) == c0)
            && let Some(slot) = self.tile_elev.get_mut(tile_idx >> 2)
        {
            let shift = (tile_idx & 3) * 2;
            *slot |= c0 << shift;
        }
        elev
    }
}

/// Find `key` in a 4-way set, or `None`.
#[inline(always)]
fn find_way(keys: &[u32; WAYS], key: u32) -> Option<usize> {
    if keys[0] == key {
        Some(0)
    } else if keys[1] == key {
        Some(1)
    } else if keys[2] == key {
        Some(2)
    } else if keys[3] == key {
        Some(3)
    } else {
        None
    }
}

/// Pick the 3-bit tree-PLRU victim way in a 4-way set.
#[inline(always)]
const fn plru_victim(plru: u8) -> usize {
    if plru & 1 == 0 {
        ((plru >> 1) & 1) as usize
    } else {
        2 + ((plru >> 2) & 1) as usize
    }
}

/// Update 3-bit tree-PLRU state after accessing `way` (`0..4`), branchlessly.
#[inline(always)]
const fn plru_touch(plru: u8, way: usize) -> u8 {
    const AND: [u8; 4] = [0xff, !0b010, !0b001, !0b101];
    const OR: [u8; 4] = [0b011, 0b001, 0b100, 0];
    (plru & AND[way & 3]) | OR[way & 3]
}

impl TileBitplanes {
    /// Reveal around pixel `(x, y)` on these bitplanes, reading static line-of-sight bits from
    /// `terrain_flags`, keeping ground reach sets in `memo`, and reporting changed blocks to
    /// `stamps`. Returns whether any vision bit changed.
    #[allow(clippy::too_many_arguments)] // Mirrors `TileVision::reveal` plus memo, stamps, and terrain flags.
    pub fn reveal_with(
        &mut self,
        terrain_flags: &[u32],
        memo: &mut SightMemo,
        stamps: &mut VisionStamps,
        (x, y): (i32, i32),
        range: u32,
        viewer: Viewer,
        mask: u32,
    ) -> bool {
        self.reveal_tile_with(
            terrain_flags,
            memo,
            stamps,
            (x / 32, y / 32),
            range,
            viewer,
            mask,
        )
    }

    /// [`Self::reveal_with`] when the caller has already truncated `(x, y)` to tile `(tx, ty)`.
    #[allow(clippy::too_many_arguments)] // Mirrors `reveal_with` with pre-divided tile coordinates.
    pub fn reveal_tile_with(
        &mut self,
        terrain_flags: &[u32],
        memo: &mut SightMemo,
        stamps: &mut VisionStamps,
        (tx, ty): (i32, i32),
        range: u32,
        viewer: Viewer,
        mask: u32,
    ) -> bool {
        if mask > 0xff || range as usize >= RANGES {
            return false;
        }
        let (w, h) = (self.width(), self.height());
        // An origin off the map, which units never have, is walked and not kept; its changes
        // are reported as one that may cover the whole map.
        let on_map = (tx as u32) < u32::from(w) && (ty as u32) < u32::from(h);
        if !on_map {
            let rows = match viewer {
                Viewer::Air => memo.compact.air[range as usize],
                Viewer::Ground(e) => self.line_of_sight(terrain_flags, tx, ty, range, e),
            };
            let changed = self.reveal_rows(&rows, tx, ty, range, mask, None);
            if changed {
                stamps.touch_all();
            }
            return changed;
        }
        let epoch = memo.sync_epoch(stamps);
        let class = match viewer {
            Viewer::Ground(Elevation::Low) => 0,
            Viewer::Ground(Elevation::Middle) => 1,
            Viewer::Ground(Elevation::High) => 2,
            Viewer::Air => 3,
        };
        // Tile coordinates are below 256, the range below 16.
        let key = ((ty as u32) << 8 | tx as u32) << 6 | class << 4 | range;
        let set = (key.wrapping_mul(0x9e37_79b1) >> (32 - SETS.trailing_zeros())) as usize;
        let meta = &mut memo.meta[set];
        let way = match find_way(&meta.keys, key) {
            Some(way) => way,
            None => {
                let way = plru_victim(meta.plru);
                let slot = set * WAYS + way;
                let bit = 1u8 << way;
                if let Viewer::Ground(e) = viewer {
                    match self.line_of_sight_classified(terrain_flags, tx, ty, range, e) {
                        Los::FullShape => meta.full_shape |= bit,
                        Los::Custom(rows) => {
                            memo.sets[slot] = rows;
                            meta.full_shape &= !bit;
                        }
                    }
                } else {
                    meta.full_shape &= !bit;
                }
                meta.keys[way] = key;
                meta.done_players[way] = 0;
                meta.done_epoch[way] = 0;
                way
            }
        };
        meta.plru = plru_touch(meta.plru, way);
        let mask8 = mask as u8;
        let todo = if meta.done_epoch[way] == epoch {
            let todo = mask8 & !meta.done_players[way];
            if todo == 0 {
                return false;
            }
            meta.done_players[way] |= todo;
            todo
        } else {
            meta.done_epoch[way] = epoch;
            meta.done_players[way] = mask8;
            mask8
        };
        let is_full = meta.full_shape & (1 << way) != 0;
        let rows: &Rows = match viewer {
            Viewer::Air => &memo.compact.air[range as usize],
            Viewer::Ground(e) => {
                if is_full {
                    let shape = &memo.compact.shape[range as usize];
                    #[cfg(debug_assertions)]
                    {
                        let reach = range as i32 + 1;
                        let (wi, hi) = (i32::from(w), i32::from(h));
                        let (lo, rhi) = ((-tx).max(-reach), (wi - 1 - tx).min(reach));
                        let cols_on = if lo > rhi {
                            0
                        } else {
                            (u32::MAX >> (31 - (rhi - lo))) << (lo + reach)
                        };
                        let mut clipped = [0; MAX_SIDE];
                        for yy in (ty - reach).max(0)..=(ty + reach).min(hi - 1) {
                            let s = (yy - ty + reach) as usize;
                            clipped[s] = shape[s] & cols_on;
                        }
                        debug_assert_eq!(
                            clipped,
                            line_of_sight_on_flags(terrain_flags, w, h, tx, ty, range, e),
                            "a full-shape memo entry differs from its walk"
                        );
                    }
                    shape
                } else {
                    let rows = &memo.sets[set * WAYS + way];
                    debug_assert_eq!(
                        *rows,
                        line_of_sight_on_flags(terrain_flags, w, h, tx, ty, range, e),
                        "a kept reach set differs from its walk"
                    );
                    rows
                }
            }
        };
        self.reveal_rows(rows, tx, ty, range, u32::from(todo), Some(stamps))
    }
}
