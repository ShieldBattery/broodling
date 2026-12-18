//! Per-player bitplanes for tile visibility and exploration (`vision.md` 1.1 to 1.6).
//!
//! Each player `0..=7` has two bitplanes: `visible` and `explored`, stored row-major as `u64`
//! words with `row_words = (width + 63) / 64` words per row (1 to 4 for maps up to 256 tiles
//! wide). Polarity is positive: a set bit means the tile is visible / explored by that player,
//! inverting the low 16 bits of SC:R's `map_tile_flags` word.
//!
//! Because each `u64` word holds 64 consecutive tiles along a row, a reveal updates up to 25 tiles
//! of a row in one or two word ORs, and each byte of the changed-bit mask maps directly to one
//! 8x8-tile block of [`VisionStamps`].

use super::VISION_BITS;
use super::stamps::{Sampled, VisionStamps};
use super::tables::Rows;

/// Number of players with tile vision bits (`0..=7`).
const PLAYERS: usize = 8;

/// Precomputed active player offsets and bit masks for one bitplane (`visible` or `explored`),
/// avoiding `tzcnt` and `p * plane_words` multiplies during point and box sampling.
#[derive(Clone, Copy, Debug, Default)]
struct ActivePlanes {
    mask: u8,
    count: u8,
    bits: [u8; PLAYERS],
    offsets: [u32; PLAYERS],
}

impl ActivePlanes {
    fn clear(&mut self) {
        self.mask = 0;
        self.count = 0;
    }

    #[cold]
    #[inline(never)]
    fn rebuild(&mut self, mask: u8, plane_words: usize) {
        self.mask = mask;
        let mut n = 0usize;
        let mut rem = mask;
        while rem != 0 {
            let p_bit = rem.isolate_lowest_one();
            let p = rem.trailing_zeros() as usize;
            rem ^= p_bit;
            self.bits[n] = p_bit;
            self.offsets[n] = (p * plane_words) as u32;
            n += 1;
        }
        self.count = n as u8;
    }

    #[inline(always)]
    fn include(&mut self, add: u8, plane_words: usize) {
        if self.mask & add != add {
            self.rebuild(self.mask | add, plane_words);
        }
    }

    #[inline(always)]
    fn collect(&self, mut test: impl FnMut(usize) -> bool) -> u8 {
        let sel = |cond: bool, bit: u8| if cond { bit } else { 0 };
        let n = usize::from(self.count);
        if n == 2 {
            return sel(test(self.offsets[0] as usize), self.bits[0])
                | sel(test(self.offsets[1] as usize), self.bits[1]);
        }
        let mut out = 0u8;
        for i in 0..n {
            out |= sel(test(self.offsets[i] as usize), self.bits[i]);
        }
        out
    }
}

/// Per-player tile visibility and exploration bitplanes for a map, together with static
/// line-of-sight blocking bitplanes for the three ground elevation classes.
#[derive(Clone, Debug)]
pub struct TileBitplanes {
    pub(super) width: u16,
    pub(super) height: u16,
    pub(super) row_words: usize,
    pub(super) col_words: usize,
    plane_words: usize,
    /// Player `p` occupies `[p * plane_words .. (p + 1) * plane_words]`. Bit `1` = visible.
    visible: Box<[u64]>,
    /// Player `p` occupies `[p * plane_words .. (p + 1) * plane_words]`. Bit `1` = explored.
    explored: Box<[u64]>,
    /// Static LOS-blocking bitplanes by elevation (`0=Low, 1=Middle, 2=High`), row-major.
    pub(super) block_rows: [Box<[u64]>; 3],
    /// Static LOS-blocking bitplanes by elevation (`0=Low, 1=Middle, 2=High`), column-major.
    pub(super) block_cols: [Box<[u64]>; 3],
    /// Active players with possible 1-bits in `visible` and their precomputed plane offsets.
    active_vis: ActivePlanes,
    /// Active players with possible 1-bits in `explored` and their precomputed plane offsets.
    active_exp: ActivePlanes,
    /// True when every set bit in `visible` is guaranteed to also be set in `explored`.
    /// Cleared only by `reveal_all_visible` (`War Aint`) or a `load_from_flags` import with
    /// visible-but-unexplored tiles; lets `reveal_rows` skip loading `explored` when `visible`
    /// already covers the revealed bits.
    visible_subset_of_explored: bool,
}

impl TileBitplanes {
    /// All tiles hidden and unexplored for every player, with no blocking terrain.
    pub fn new(width: u16, height: u16) -> Self {
        let row_words = usize::from(width).div_ceil(64).max(1);
        let col_words = usize::from(height).div_ceil(64).max(1);
        let plane_words = usize::from(height) * row_words;
        let col_plane_words = usize::from(width) * col_words;
        let total = PLAYERS * plane_words;
        Self {
            width,
            height,
            row_words,
            col_words,
            plane_words,
            visible: vec![0; total].into_boxed_slice(),
            explored: vec![0; total].into_boxed_slice(),
            block_rows: core::array::from_fn(|_| vec![0; plane_words].into_boxed_slice()),
            block_cols: core::array::from_fn(|_| vec![0; col_plane_words].into_boxed_slice()),
            active_vis: ActivePlanes::default(),
            active_exp: ActivePlanes::default(),
            visible_subset_of_explored: true,
        }
    }

    pub const fn width(&self) -> u16 {
        self.width
    }

    pub const fn height(&self) -> u16 {
        self.height
    }

    /// The refresh-frame reset (`reset_tile_visibility_for_vision_update`, 1.2): every tile
    /// becomes not visible to every player. Explored bits are untouched.
    pub fn reset_visibility(&mut self) {
        let mut active = self.active_vis.mask;
        while active != 0 {
            let p = active.trailing_zeros() as usize;
            active &= active - 1;
            let start = p * self.plane_words;
            self.visible[start..start + self.plane_words].fill(0);
        }
        self.active_vis.clear();
        debug_assert!(
            self.visible.iter().all(|&w| w == 0),
            "inactive player had nonzero visible bits after reset"
        );
    }

    /// Make every tile on the map visible to every player (`War Aint` cheat).
    pub fn reveal_all_visible(&mut self) {
        self.fill_all_planes(true, false);
        self.visible_subset_of_explored = false;
    }

    /// Make every tile on the map visible and explored to every player (`Black Sheep Wall` cheat).
    pub fn reveal_all(&mut self) {
        self.fill_all_planes(true, true);
        self.visible_subset_of_explored = true;
    }

    fn fill_all_planes(&mut self, vis: bool, exp: bool) {
        let tail_bits = usize::from(self.width) & 63;
        let last_mask = if tail_bits == 0 {
            u64::MAX
        } else {
            (1u64 << tail_bits) - 1
        };
        let fill_plane = |planes: &mut [u64], row_words: usize, plane_words: usize, h: usize| {
            for p in 0..PLAYERS {
                let base = p * plane_words;
                for y in 0..h {
                    let row = base + y * row_words;
                    for w in 0..row_words - 1 {
                        planes[row + w] = u64::MAX;
                    }
                    planes[row + row_words - 1] = last_mask;
                }
            }
        };
        let h = usize::from(self.height);
        if vis {
            fill_plane(&mut self.visible, self.row_words, self.plane_words, h);
            self.active_vis.rebuild(0xff, self.plane_words);
        }
        if exp {
            fill_plane(&mut self.explored, self.row_words, self.plane_words, h);
            self.active_exp.rebuild(0xff, self.plane_words);
        }
    }

    /// Apply a map's `MASK` section (`ums.rs`): each byte sets both the not-visible and
    /// not-explored bits of that tile, in row-major tile order.
    pub fn apply_fog_mask(&mut self, mask: &[u8]) {
        let (w, h) = (usize::from(self.width), usize::from(self.height));
        self.visible.fill(0);
        self.explored.fill(0);
        let mut active = 0u8;
        self.visible_subset_of_explored = true;
        for (i, &m) in mask.iter().take(w * h).enumerate() {
            let shown = !m;
            if shown == 0 {
                continue;
            }
            let (word, bit) = (
                (i / w) * self.row_words + ((i % w) >> 6),
                1u64 << ((i % w) & 63),
            );
            set_plane_mask(&mut self.visible, self.plane_words, word, bit, shown);
            set_plane_mask(&mut self.explored, self.plane_words, word, bit, shown);
            active |= shown;
        }
        self.active_vis.rebuild(active, self.plane_words);
        self.active_exp.rebuild(active, self.plane_words);
    }

    /// Populate both bitplanes and blocking planes from full SC:R `map_tile_flags` words
    /// (inverted low 16 bits, height bits in high 16 bits).
    pub fn load_from_flags(&mut self, flags: &[u32]) {
        self.rebuild_blocking(flags);
        let (w, h) = (usize::from(self.width), usize::from(self.height));
        self.visible.fill(0);
        self.explored.fill(0);
        let (mut vis_mask, mut exp_mask, mut subset) = (0u8, 0u8, true);
        for (i, &f) in flags.iter().take(w * h).enumerate() {
            let (vis, exp) = (!(f as u8), !((f >> 8) as u8));
            subset &= vis & !exp == 0;
            if (vis | exp) == 0 {
                continue;
            }
            let (word, bit) = (
                (i / w) * self.row_words + ((i % w) >> 6),
                1u64 << ((i % w) & 63),
            );
            set_plane_mask(&mut self.visible, self.plane_words, word, bit, vis);
            set_plane_mask(&mut self.explored, self.plane_words, word, bit, exp);
            vis_mask |= vis;
            exp_mask |= exp;
        }
        self.active_vis.rebuild(vis_mask, self.plane_words);
        self.active_exp.rebuild(exp_mask, self.plane_words);
        self.visible_subset_of_explored = subset;
    }

    /// Positive byte at tile `(x, y)` across `planes` for players in `active`.
    #[inline(always)]
    fn plane_byte_at_xy(&self, planes: &[u64], active: &ActivePlanes, x: usize, y: usize) -> u8 {
        let word = y * self.row_words + (x >> 6);
        let bit = 1u64 << (x & 63);
        debug_assert!({
            let mut inactive = !active.mask;
            let mut ok = true;
            while inactive != 0 {
                let p = inactive.trailing_zeros() as usize;
                inactive &= inactive - 1;
                ok &= planes[p * self.plane_words + word] & bit == 0;
            }
            ok
        });
        active.collect(|off| planes[off + word] & bit != 0)
    }

    /// The positive visibility byte at tile `(x, y)` (bit `p` set iff visible to player `p`).
    #[inline(always)]
    pub fn visible_byte_at_xy(&self, x: usize, y: usize) -> u8 {
        self.plane_byte_at_xy(&self.visible, &self.active_vis, x, y)
    }

    /// The positive visibility byte at linear tile index `i` (bit `p` set iff visible to player
    /// `p`).
    #[inline]
    pub fn visible_byte_at(&self, i: usize) -> u8 {
        let w = usize::from(self.width);
        self.visible_byte_at_xy(i % w, i / w)
    }

    /// The positive explored byte at linear tile index `i` (bit `p` set iff explored by player
    /// `p`).
    #[inline]
    pub fn explored_byte_at(&self, i: usize) -> u8 {
        let w = usize::from(self.width);
        self.plane_byte_at_xy(&self.explored, &self.active_exp, i % w, i / w)
    }

    /// The low 16 bits of SC:R's `map_tile_flags` at linear tile index `i` (inverted: bits 0..=7
    /// not-visible, bits 8..=15 not-explored).
    #[inline]
    pub fn tile_word(&self, i: usize) -> u32 {
        let vis = u32::from(!self.visible_byte_at(i));
        let exp = u32::from(!self.explored_byte_at(i));
        vis | (exp << 8)
    }

    /// Materialize the low 16 vision bits of every tile combined with the high 16 terrain bits of
    /// `terrain_flags`.
    pub fn combine_flags(&self, terrain_flags: &[u32]) -> Vec<u32> {
        let w = usize::from(self.width);
        let h = usize::from(self.height);
        let mut out: Vec<u32> = terrain_flags
            .iter()
            .take(w * h)
            .map(|&f| (f & !VISION_BITS) | VISION_BITS)
            .collect();
        for (planes, mut active, bit_shift) in [
            (&self.visible[..], self.active_vis.mask, 0u32),
            (&self.explored[..], self.active_exp.mask, 8u32),
        ] {
            while active != 0 {
                let p = active.trailing_zeros() as usize;
                active &= active - 1;
                let clear = !(1u32 << (bit_shift + p as u32));
                let base = p * self.plane_words;
                for y in 0..h {
                    let row = y * w;
                    let wrow = base + y * self.row_words;
                    for wi in 0..self.row_words {
                        let mut bits = planes[wrow + wi];
                        let x_base = wi * 64;
                        while bits != 0 {
                            let b = bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            let x = x_base + b;
                            if x < w {
                                out[row + x] &= clear;
                            }
                        }
                    }
                }
            }
        }
        debug_assert!(
            out.iter().enumerate().all(|(i, &f)| {
                let expected = u32::from(!self.visible_byte_at(i))
                    | (u32::from(!self.explored_byte_at(i)) << 8);
                (f & !VISION_BITS) == (terrain_flags[i] & !VISION_BITS)
                    && (f & VISION_BITS) == expected
            }),
            "combine_flags differs from per-tile vision bits"
        );
        out
    }

    /// The positive visibility or explored mask of the inclusive on-map rectangle
    /// `[x0, y0, x1, y1]`: bit `p` is set iff any tile in the rectangle has bit `p` set in
    /// `what`.
    pub fn sample_rect(&self, [x0, y0, x1, y1]: [u8; 4], what: Sampled) -> u8 {
        let (planes, active) = match what {
            Sampled::Visible => (&self.visible[..], &self.active_vis),
            Sampled::Explored => (&self.explored[..], &self.active_exp),
        };
        let res = if active.count == 0 {
            debug_assert!(planes.iter().all(|&w| w == 0));
            0
        } else {
            let (w0, w1) = (usize::from(x0) >> 6, usize::from(x1) >> 6);
            let (y0, y1) = (usize::from(y0), usize::from(y1));
            let rw = self.row_words;
            if w0 == w1 {
                let bit0 = u32::from(x0) & 63;
                let nx = u32::from(x1 - x0) + 1;
                let mask = (u64::MAX >> (64 - nx)) << bit0;
                let start = y0 * rw + w0;
                let dy = y1 - y0;
                if dy == 0 {
                    active.collect(|off| planes[off + start] & mask != 0)
                } else if dy == 1 {
                    active.collect(|off| {
                        let i = off + start;
                        (planes[i] | planes[i + rw]) & mask != 0
                    })
                } else {
                    active.collect(|off| {
                        let mut idx = off + start;
                        let mut acc = 0u64;
                        for _ in 0..=dy {
                            acc |= planes[idx];
                            idx += rw;
                        }
                        acc & mask != 0
                    })
                }
            } else if w1 == w0 + 1 {
                let mask0 = u64::MAX << (u32::from(x0) & 63);
                let mask1 = u64::MAX >> (63 - (u32::from(x1) & 63));
                let start = y0 * rw + w0;
                let dy = y1 - y0;
                active.collect(|off| {
                    let mut idx = off + start;
                    let (mut acc0, mut acc1) = (0u64, 0u64);
                    for _ in 0..=dy {
                        acc0 |= planes[idx];
                        acc1 |= planes[idx + 1];
                        idx += rw;
                    }
                    (acc0 & mask0) | (acc1 & mask1) != 0
                })
            } else {
                let mask0 = u64::MAX << (u32::from(x0) & 63);
                let mask1 = u64::MAX >> (63 - (u32::from(x1) & 63));
                active.collect(|base| {
                    let mut hit = 0u64;
                    for y in y0..=y1 {
                        let row = base + y * rw;
                        hit |= planes[row + w0] & mask0;
                        for wi in w0 + 1..w1 {
                            hit |= planes[row + wi];
                        }
                        hit |= planes[row + w1] & mask1;
                    }
                    hit != 0
                })
            }
        };
        #[cfg(debug_assertions)]
        {
            let mut naive = 0u8;
            let mw = usize::from(self.width);
            for y in usize::from(y0)..=usize::from(y1) {
                for x in usize::from(x0)..=usize::from(x1) {
                    let tile = y * mw + x;
                    naive |= match what {
                        Sampled::Visible => self.visible_byte_at(tile),
                        Sampled::Explored => self.explored_byte_at(tile),
                    };
                }
            }
            debug_assert_eq!(res, naive, "sample_rect differs from per-tile scan");
        }
        res
    }

    /// Sample an overhanging box (one whose rows may wrap linearly into the next row, as the
    /// game's flat tile index does) from tile `(x0, y0)`, `ny` rows of `nx` tiles.
    pub fn sample_overhang(&self, x0: i32, y0: i32, nx: i32, ny: i32, what: Sampled) -> u8 {
        let mw = usize::from(self.width);
        let nx = nx as usize;
        let mut start = y0 as usize * mw + x0 as usize;
        let mut out = 0u8;
        for _ in 0..ny {
            for i in start..start + nx {
                out |= match what {
                    Sampled::Visible => self.visible_byte_at(i),
                    Sampled::Explored => self.explored_byte_at(i),
                };
            }
            start += mw;
        }
        out
    }

    /// Reveal the in-map tiles of `rows`, placed for `range` around tile `(tx, ty)`, to the
    /// players in `mask` (at most 0xff). Each 8x8 block whose visibility or explored bits
    /// actually changed is reported to `stamps`. Returns whether any bit changed.
    pub fn reveal_rows(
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
        let mask8 = mask as u8;
        if mask8 == 0 {
            return false;
        }
        let reach = range as i32 + 1;
        let (w, h) = (i32::from(self.width), i32::from(self.height));
        let (left, right) = ((tx - reach).max(0), (tx + reach).min(w - 1));
        let (top, bottom) = ((ty - reach).max(0), (ty + reach).min(h - 1));
        if left > right || top > bottom {
            return false;
        }
        self.active_vis.include(mask8, self.plane_words);
        self.active_exp.include(mask8, self.plane_words);
        if !self.visible_subset_of_explored {
            return self.reveal_rows_slow::<false>(
                rows,
                (tx, ty, reach),
                (left, right, top, bottom),
                mask8,
                stamps,
            );
        }
        if left != tx - reach || right != tx + reach {
            return self.reveal_rows_slow::<true>(
                rows,
                (tx, ty, reach),
                (left, right, top, bottom),
                mask8,
                stamps,
            );
        }
        let word0 = (left as usize) >> 6;
        let bit = (left as u32) & 63;
        let spans_word = bit + (right - left + 1) as u32 > 64;
        let rw = self.row_words;
        let pw = self.plane_words;
        let by0 = (top as usize) >> 3;
        let by_end = (bottom as usize) >> 3;
        let row_bias = (reach - ty) as usize;
        let single_player = mask8 & (mask8 - 1) == 0;
        let single_base = if single_player {
            mask8.trailing_zeros() as usize * pw
        } else {
            0
        };
        #[cfg(debug_assertions)]
        let columns = u32::MAX >> (31 - (right - left));
        let mut any = 0u64;

        if !spans_word {
            assert!(word0 < rw);
            for by in by0..=by_end {
                let y_lo = (top as usize).max(by << 3);
                let y_hi = (bottom as usize).min((by << 3) + 7);
                let row_slice = &rows[y_lo.wrapping_add(row_bias)..=y_hi.wrapping_add(row_bias)];
                let (mut bv0, mut be0) = (0u64, 0u64);
                let mut players = mask8;
                loop {
                    let p_base = if single_player {
                        single_base
                    } else {
                        players.trailing_zeros() as usize * pw
                    };
                    let (lo, hi) = (p_base + y_lo * rw, p_base + (y_hi + 1) * rw);
                    for ((&r, vr), er) in row_slice
                        .iter()
                        .zip(self.visible[lo..hi].chunks_exact_mut(rw))
                        .zip(self.explored[lo..hi].chunks_exact_mut(rw))
                    {
                        #[cfg(debug_assertions)]
                        debug_assert_eq!(r & columns, r);
                        reveal_word_subset_pair(
                            &mut vr[word0],
                            &mut er[word0],
                            u64::from(r) << bit,
                            &mut bv0,
                            &mut be0,
                        );
                    }
                    if single_player {
                        break;
                    }
                    players &= players - 1;
                    if players == 0 {
                        break;
                    }
                }
                any |= stamp_pair(&mut stamps, by, word0, bv0, be0);
            }
        } else {
            assert!(word0 + 1 < rw);
            let hi_shift = 64 - bit;
            for by in by0..=by_end {
                let y_lo = (top as usize).max(by << 3);
                let y_hi = (bottom as usize).min((by << 3) + 7);
                let row_slice = &rows[y_lo.wrapping_add(row_bias)..=y_hi.wrapping_add(row_bias)];
                let (mut bv0, mut be0, mut bv1, mut be1) = (0u64, 0u64, 0u64, 0u64);
                let mut players = mask8;
                loop {
                    let p_base = if single_player {
                        single_base
                    } else {
                        players.trailing_zeros() as usize * pw
                    };
                    let (lo, hi) = (p_base + y_lo * rw, p_base + (y_hi + 1) * rw);
                    for ((&r, vr), er) in row_slice
                        .iter()
                        .zip(self.visible[lo..hi].chunks_exact_mut(rw))
                        .zip(self.explored[lo..hi].chunks_exact_mut(rw))
                    {
                        #[cfg(debug_assertions)]
                        debug_assert_eq!(r & columns, r);
                        let mu = u64::from(r);
                        reveal_word_subset_pair(
                            &mut vr[word0],
                            &mut er[word0],
                            mu << bit,
                            &mut bv0,
                            &mut be0,
                        );
                        reveal_word_subset_pair(
                            &mut vr[word0 + 1],
                            &mut er[word0 + 1],
                            mu >> hi_shift,
                            &mut bv1,
                            &mut be1,
                        );
                    }
                    if single_player {
                        break;
                    }
                    players &= players - 1;
                    if players == 0 {
                        break;
                    }
                }
                any |= stamp_pair(&mut stamps, by, word0, bv0, be0)
                    | stamp_pair(&mut stamps, by, word0 + 1, bv1, be1);
            }
        }
        any != 0
    }

    /// Edge-clipped (`SUBSET = true`) or general (`SUBSET = false`, e.g. after `War Aint`) reveal.
    #[inline(never)]
    fn reveal_rows_slow<const SUBSET: bool>(
        &mut self,
        rows: &Rows,
        (tx, ty, reach): (i32, i32, i32),
        (left, right, top, bottom): (i32, i32, i32, i32),
        mask8: u8,
        mut stamps: Option<&mut VisionStamps>,
    ) -> bool {
        let left_clip = (left - (tx - reach)) as u32;
        let columns = (u32::MAX >> (31 - (right - left))) << left_clip;
        let (word0, bit) = ((left as usize) >> 6, (left as u32) & 63);
        let spans_word = bit + (right - left + 1) as u32 > 64;
        let hi_shift = 64 - bit;
        let (rw, pw) = (self.row_words, self.plane_words);
        let (by0, by_end) = ((top as usize) >> 3, (bottom as usize) >> 3);
        let row_bias = (reach - ty) as usize;
        let mut any = 0u64;
        for by in by0..=by_end {
            let y_lo = (top as usize).max(by << 3);
            let y_hi = (bottom as usize).min((by << 3) + 7);
            let row_slice = &rows[y_lo.wrapping_add(row_bias)..=y_hi.wrapping_add(row_bias)];
            let (mut bv0, mut be0, mut bv1, mut be1) = (0u64, 0u64, 0u64, 0u64);
            let mut players = mask8;
            while players != 0 {
                let p_base = players.trailing_zeros() as usize * pw;
                players &= players - 1;
                let (lo, hi) = (p_base + y_lo * rw, p_base + (y_hi + 1) * rw);
                for ((&r, vr), er) in row_slice
                    .iter()
                    .zip(self.visible[lo..hi].chunks_exact_mut(rw))
                    .zip(self.explored[lo..hi].chunks_exact_mut(rw))
                {
                    let m = (r & columns) >> left_clip;
                    if m == 0 {
                        continue;
                    }
                    let mu = u64::from(m);
                    let w0 = mu << bit;
                    if SUBSET {
                        reveal_word_subset_pair(
                            &mut vr[word0],
                            &mut er[word0],
                            w0,
                            &mut bv0,
                            &mut be0,
                        );
                        if spans_word {
                            reveal_word_subset_pair(
                                &mut vr[word0 + 1],
                                &mut er[word0 + 1],
                                mu >> hi_shift,
                                &mut bv1,
                                &mut be1,
                            );
                        }
                    } else {
                        bv0 |= w0 & !vr[word0];
                        vr[word0] |= w0;
                        be0 |= w0 & !er[word0];
                        er[word0] |= w0;
                        if spans_word {
                            let w1 = mu >> hi_shift;
                            bv1 |= w1 & !vr[word0 + 1];
                            vr[word0 + 1] |= w1;
                            be1 |= w1 & !er[word0 + 1];
                            er[word0 + 1] |= w1;
                        }
                    }
                }
            }
            any |= stamp_pair(&mut stamps, by, word0, bv0, be0);
            if spans_word {
                any |= stamp_pair(&mut stamps, by, word0 + 1, bv1, be1);
            }
        }
        any != 0
    }
}

/// Set `bit` at `word` in `planes` for every player bit in `mask`.
fn set_plane_mask(planes: &mut [u64], pw: usize, word: usize, bit: u64, mut mask: u8) {
    while mask != 0 {
        let p = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        planes[p * pw + word] |= bit;
    }
}

/// Stamp changed visible/explored blocks in one 64-tile word column and return `bv | be`.
#[inline(always)]
fn stamp_pair(
    stamps: &mut Option<&mut VisionStamps>,
    by: usize,
    word: usize,
    bv: u64,
    be: u64,
) -> u64 {
    let ch = bv | be;
    if ch != 0
        && let Some(s) = stamps.as_deref_mut()
    {
        if bv != 0 {
            stamp_word_blocks(s, Sampled::Visible, by, word, bv);
        }
        if be != 0 {
            stamp_word_blocks(s, Sampled::Explored, by, word, be);
        }
    }
    ch
}

/// Reveal `w` in one word pair of `visible`/`explored`, skipping the `explored` load when
/// `visible` already covers `w` (exploiting `visible <= explored`).
#[inline(always)]
fn reveal_word_subset_pair(v: &mut u64, e: &mut u64, w: u64, bv: &mut u64, be: &mut u64) {
    let old_v = *v;
    let dv = w & !old_v;
    if dv != 0 {
        *v = old_v | w;
        *bv |= dv;
        let old_e = *e;
        debug_assert_eq!(old_v & !old_e, 0);
        let de = dv & !old_e;
        if de != 0 {
            *e = old_e | dv;
            *be |= de;
        }
    }
}

/// Stamp every 8-tile block in `word` of block-row `by` whose byte in `changed` is nonzero.
#[inline]
fn stamp_word_blocks(
    stamps: &mut VisionStamps,
    half: Sampled,
    by: usize,
    word: usize,
    changed: u64,
) {
    let lo = (changed.trailing_zeros() >> 3) as usize;
    let hi = ((63 - changed.leading_zeros()) >> 3) as usize;
    let base = word * 8;
    for b in lo..=hi {
        if (changed >> (b * 8)) & 0xff != 0 {
            stamps.touch_block(half, by, base + b);
        }
    }
}

impl crate::recopy::Recopy for TileBitplanes {
    fn recopy(&mut self, src: &Self) {
        let Self {
            width,
            height,
            row_words,
            col_words,
            plane_words,
            visible,
            explored,
            block_rows,
            block_cols,
            active_vis,
            active_exp,
            visible_subset_of_explored,
        } = self;
        *width = src.width;
        *height = src.height;
        *row_words = src.row_words;
        *col_words = src.col_words;
        *plane_words = src.plane_words;
        visible.recopy(&src.visible);
        explored.recopy(&src.explored);
        for (dst, s) in block_rows.iter_mut().zip(&src.block_rows) {
            dst.recopy(s);
        }
        for (dst, s) in block_cols.iter_mut().zip(&src.block_cols) {
            dst.recopy(s);
        }
        *active_vis = src.active_vis;
        *active_exp = src.active_exp;
        *visible_subset_of_explored = src.visible_subset_of_explored;
    }
}
