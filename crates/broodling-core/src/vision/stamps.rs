//! Change stamps on the vision bits, and a memo of sampled tile masks that they keep exact
//! (vision.md 7, "Work tracks change").
//!
//! A sprite's mask is a pure function of its box and the vision bits of the tiles the box
//! samples. Between refresh frames those bits change only where a reveal sets one, so most
//! boxes sample the same bits frame after frame. [`VisionStamps`] numbers every change to the
//! vision bits and records, per 8x8-tile block and separately for the visible and the explored
//! bits, the number of the last change inside it; [`TileSamples`] keeps each sprite slot's last
//! sampled mask with the number up to which it is known exact. A memo entry is exact while its
//! box matches and no block under it changed in its half since that number.

/// A block is 8 by 8 tiles; a map has at most 256 by 256 tiles.
const BLOCK_SHIFT: u32 = 3;
const BLOCKS_PER_ROW: usize = 256 >> BLOCK_SHIFT;
const BLOCKS: usize = BLOCKS_PER_ROW * BLOCKS_PER_ROW;

/// Past this change number the numbering restarts ([`VisionStamps::needs_restart`]). A step
/// makes far fewer changes than the margin.
const RESTART_AT: u32 = u32::MAX - (1 << 24);

/// What a box samples: the visible bits, or the explored bits. Also the half of the vision bits
/// a change is recorded in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampled {
    Visible = 0,
    Explored = 1,
}

/// Numbered changes to the tile vision bitplanes.
///
/// Every writer of those bits reports here: [`Self::touch_all`] for a write that may cover the
/// whole map (the vision cheats, the map's fog mask, a copy or import of the tiles),
/// [`Self::touch_all_visible`] for the refresh reset, which leaves the explored bits alone, and
/// `touch_block` for each 8x8-tile block in which a reveal on the bitplanes set a bit.
///
/// The numbers are `u32`. The owner restarts the numbering, and forgets every number it keeps
/// with it, once [`Self::needs_restart`] says so.
#[derive(Clone, Debug)]
pub struct VisionStamps {
    /// The number of the last change. Counts from 1.
    now: u32,
    /// Per half ([`Sampled`]): the number of the last change anywhere.
    last: [u32; 2],
    /// Per half: the number of the last change that may have touched every tile.
    whole: [u32; 2],
    /// Per half: the number of the last change inside each block, row-major.
    blocks: Box<[[u32; BLOCKS]; 2]>,
    /// The number the current reveal's changes take, or 0 between reveals.
    open: u32,
    /// Bitset of 8x8 blocks whose visible bits changed since Pass 8 last consumed them
    /// (block row `by` uses bits `(by & 1) * 32 .. +32` of word `by >> 1`).
    vis_dirty: [u64; BLOCKS / 64],
    /// Bit `w` is set iff `vis_dirty[w] != 0`.
    vis_dirty_summary: u16,
    /// True if a whole-map visible change occurred since Pass 8 last consumed it.
    vis_dirty_whole: bool,
}

impl Default for VisionStamps {
    fn default() -> Self {
        Self::new()
    }
}

impl VisionStamps {
    /// No change yet. It allocates: make it in set-up.
    pub fn new() -> Self {
        Self {
            now: 1,
            last: [1; 2],
            whole: [1; 2],
            blocks: Box::new([[0; BLOCKS]; 2]),
            open: 0,
            vis_dirty: [0; BLOCKS / 64],
            vis_dirty_summary: 0,
            vis_dirty_whole: true,
        }
    }

    /// Start the numbering again, as new. Every number taken before is meaningless after.
    pub fn restart(&mut self) {
        self.now = 1;
        self.last = [1; 2];
        self.whole = [1; 2];
        self.blocks.iter_mut().for_each(|b| b.fill(0));
        self.open = 0;
        self.vis_dirty.fill(0);
        self.vis_dirty_summary = 0;
        self.vis_dirty_whole = true;
    }

    /// Whether the numbering should restart before it can run out.
    pub const fn needs_restart(&self) -> bool {
        self.now >= RESTART_AT
    }

    /// Bring the numbering to `before` changes short of where it should restart, unless it is
    /// nearer already. Every block and every entry's number is then older than the wholesale
    /// change this records.
    #[cfg(test)]
    pub(crate) fn jump_near_restart(&mut self, before: u32) {
        let to = RESTART_AT - before;
        let Some(d) = to.checked_sub(self.now) else {
            return;
        };
        self.now = to;
        self.last = self.last.map(|n| n + d);
        self.whole = self.whole.map(|n| n + d);
        self.vis_dirty_whole = true;
    }

    /// Any vision bit of any tile may have changed.
    pub fn touch_all(&mut self) {
        self.now += 1;
        self.whole = [self.now; 2];
        self.last = [self.now; 2];
        self.vis_dirty_whole = true;
    }

    /// Any visible bit of any tile may have changed; no explored bit did.
    pub fn touch_all_visible(&mut self) {
        self.now += 1;
        self.whole[0] = self.now;
        self.last[0] = self.now;
        self.vis_dirty_whole = true;
    }

    /// Mark one 8x8 block (`0..1024`) dirty for the next Pass 8 without bumping any change stamp.
    #[inline]
    pub(crate) fn mark_vis_dirty_block(&mut self, block: u16) {
        let b = usize::from(block);
        let w = b >> 6;
        self.vis_dirty[w] |= 1u64 << (b & 63);
        self.vis_dirty_summary |= 1u16 << w;
    }

    /// Consume the visible-block changes accumulated since the last Pass 8. Returns `None` if a
    /// whole-map visible change occurred, or `Some((dirty_words, summary))` otherwise (where
    /// `summary == 0` means no visible block changed).
    #[inline]
    pub(crate) fn take_vis_dirty(&mut self) -> Option<([u64; BLOCKS / 64], u16)> {
        let summary = self.vis_dirty_summary;
        if self.vis_dirty_whole {
            self.vis_dirty_whole = false;
            if summary != 0 {
                let mut s = summary;
                while s != 0 {
                    let w = s.trailing_zeros() as usize;
                    s &= s - 1;
                    self.vis_dirty[w] = 0;
                }
                self.vis_dirty_summary = 0;
            }
            return None;
        }
        if summary == 0 {
            return Some(([0; BLOCKS / 64], 0));
        }
        let dirty = self.vis_dirty;
        let mut s = summary;
        while s != 0 {
            let w = s.trailing_zeros() as usize;
            s &= s - 1;
            self.vis_dirty[w] = 0;
        }
        self.vis_dirty_summary = 0;
        Some((dirty, summary))
    }

    /// The number of the last change.
    #[inline(always)]
    pub const fn now(&self) -> u32 {
        self.now
    }

    /// The number of the last change to any visible bit.
    #[inline(always)]
    pub const fn last_visible(&self) -> u32 {
        self.last[0]
    }

    /// Whether no write that may cover the whole map came after change `since`.
    pub const fn unchanged_since_whole(&self, since: u32) -> bool {
        since >= self.whole[0] && since >= self.whole[1]
    }

    /// Start a reveal: its changes share one number, taken on its first change.
    pub(super) const fn begin(&mut self) {
        self.open = 0;
    }

    /// A reveal changed the `half` bits of block `(bx, by)`.
    #[inline]
    pub(super) fn touch_block(&mut self, half: Sampled, by: usize, bx: usize) {
        if self.open == 0 {
            self.now += 1;
            self.open = self.now;
        }
        let h = half as usize;
        self.last[h] = self.open;
        self.blocks[h][by * BLOCKS_PER_ROW + bx] = self.open;
        if h == 0 {
            let w = by >> 1;
            let bit = ((by & 1) << 5) + bx;
            self.vis_dirty[w] |= 1u64 << bit;
            self.vis_dirty_summary |= 1u16 << w;
        }
    }

    /// Whether no bit of `half` in the blocks under `block` (with `span` holding bit 0 for a
    /// second column and bit 1 for a second row) changed after change `since`, given that some
    /// bit of `half` changed somewhere after `since`.
    #[inline]
    fn unchanged_since(&self, half: usize, since: u32, block: u16, span: u8) -> bool {
        if since < self.whole[half] {
            return false;
        }
        let blocks = &self.blocks[half];
        let i = usize::from(block) & (BLOCKS - 1);
        let mut last = blocks[i];
        if span != 0 {
            let dx = usize::from(span & 1);
            let dy = usize::from(span >> 1) * BLOCKS_PER_ROW;
            last = last
                .max(blocks[(i + dx) & (BLOCKS - 1)])
                .max(blocks[(i + dy) & (BLOCKS - 1)])
                .max(blocks[(i + dx + dy) & (BLOCKS - 1)]);
        }
        last <= since
    }
}

/// The shape of an empty entry; no unit or sprite has it.
const NO_SHAPE: u16 = u16::MAX;

/// A memo entry for a sprite's cached visibility mask over a 32x32 pixel tile-box region.
///
/// Storing the region origin `(min_x, min_y)` directly (guaranteed in `-16384..=16384`) lets both
/// stationary and intra-tile moving sprites hit with a single read-only check — no writeback on
/// 1-pixel movement and no branch split between stationary and moving units. `meta` packs
/// `(shape: u16, mask: u8, explored: u8)` into one `u32`; `since` is the change number up to
/// which the mask is known exact; `block` is the top-left 8x8 block index; `span` holds the
/// block span bits (bit 0 = +x, bit 1 = +y).
#[derive(Clone, Copy, Debug)]
struct Sample {
    min_x: i16,
    min_y: i16,
    meta: u32,
    since: u32,
    block: u16,
    span: u16,
}

// Sixteen bytes per sprite slot.
const _: () = assert!(size_of::<Sample>() == 16);

impl Default for Sample {
    fn default() -> Self {
        Self {
            min_x: 0,
            min_y: 0,
            meta: pack_meta(NO_SHAPE, 0, false),
            since: 0,
            block: 0,
            span: 0,
        }
    }
}

/// Pack `(shape, mask, explored)` into a single 32-bit word.
#[inline(always)]
const fn pack_meta(shape: u16, mask: u8, explored: bool) -> u32 {
    (shape as u32) | ((mask as u32) << 16) | ((explored as u32) << 24)
}

impl Sample {
    /// Whether `pos` lies inside the cached 32x32 pixel region starting at `(min_x, min_y)`.
    ///
    /// Exact for any `pos: (i16, i16)` because `put` restricts `min_x` and `min_y` to
    /// `-16384..=16384`, so `i32::from(pos) - i32::from(min)` lies in `-49152..=49151` and can
    /// never wrap modulo 65536 into `0..32`.
    #[inline(always)]
    const fn contains(&self, pos: (i16, i16)) -> bool {
        let dx = pos.0.wrapping_sub(self.min_x) as u16;
        let dy = pos.1.wrapping_sub(self.min_y) as u16;
        (dx | dy) < 32
    }

    /// Whether the tiles under this entry's blocks are unchanged in `half` since its number; that
    /// number then moves up to `now` so the next check is one comparison while nothing changes.
    #[inline(always)]
    fn is_exact_half(&mut self, stamps: &VisionStamps, half: usize, last: u32, now: u32) -> bool {
        if self.since < last {
            if !stamps.unchanged_since(half, self.since, self.block, self.span as u8) {
                return false;
            }
            self.since = now;
        }
        true
    }
}

/// The last sampled mask of each sprite slot.
#[derive(Clone, Debug)]
pub struct TileSamples {
    slots: Box<[Sample]>,
}

impl TileSamples {
    /// Room for `sprites` sprite slots, all empty. It allocates: make it in set-up.
    pub fn new(sprites: usize) -> Self {
        Self {
            slots: vec![Sample::default(); sprites].into_boxed_slice(),
        }
    }

    /// Forget every entry, as when the stamps restart.
    pub fn clear(&mut self) {
        self.slots.fill(Sample::default());
    }

    /// The shape of a unit's sprite: its type, whose placement box it samples.
    pub const fn unit_shape(unit_id: u16) -> u16 {
        0x8000 | unit_id
    }

    /// The shape of a lone sprite: the id it was created with, which decides its size and what
    /// it samples. Sprite ids are below 0x8000.
    pub const fn lone_shape(sprite_id: u16) -> u16 {
        sprite_id & 0x7fff
    }

    /// Whether slot `slot`'s cached visible-half mask for a unit box of `shape` covers `pos`, is
    /// still exact (using hoisted `(last_vis, now)` from `stamps`), and equals `visibility`.
    #[inline(always)]
    pub fn matches_visible_hoisted(
        &mut self,
        stamps: &VisionStamps,
        (last_vis, now): (u32, u32),
        slot: usize,
        pos: (i16, i16),
        shape: u16,
        visibility: u8,
    ) -> bool {
        let Some(s) = self.slots.get_mut(slot) else {
            return false;
        };
        if s.meta != pack_meta(shape, visibility, false) || !s.contains(pos) {
            return false;
        }
        s.is_exact_half(stamps, 0, last_vis, now)
    }

    /// Whether slot `slot`'s cached visible-half mask for a unit box of `shape` covers `pos`, is
    /// still exact, and equals `visibility`.
    #[inline(always)]
    pub fn matches_visible(
        &mut self,
        stamps: &VisionStamps,
        slot: usize,
        pos: (i16, i16),
        shape: u16,
        visibility: u8,
    ) -> bool {
        self.matches_visible_hoisted(
            stamps,
            (stamps.last[0], stamps.now),
            slot,
            pos,
            shape,
            visibility,
        )
    }

    /// Whether slot `slot`'s cached mask for a box of `shape` (either visible or explored half)
    /// covers `pos`, is still exact, and equals `visibility`.
    #[inline(always)]
    pub fn matches(
        &mut self,
        stamps: &VisionStamps,
        slot: usize,
        pos: (i16, i16),
        shape: u16,
        visibility: u8,
    ) -> bool {
        let Some(s) = self.slots.get_mut(slot) else {
            return false;
        };
        let explored = (s.meta >> 24) != 0;
        if s.meta != pack_meta(shape, visibility, explored) || !s.contains(pos) {
            return false;
        }
        let half = usize::from(explored);
        s.is_exact_half(stamps, half, stamps.last[half], stamps.now)
    }

    /// Keep `mask`, sampled now from the `what` bits of tiles `x0..=x1` by `y0..=y1` of the map,
    /// as slot `slot`'s memo for a box of `shape` at `pos` inside the 32x32 pixel region starting
    /// at `min_pos`. A rectangle spanning more than two blocks either way, or a region origin too
    /// far from the map for unsigned 16-bit difference checks, is not kept.
    pub fn put(
        &mut self,
        stamps: &VisionStamps,
        slot: usize,
        (pos, min_pos, shape): ((i16, i16), (i32, i32), u16),
        what: Sampled,
        rect: [u8; 4],
        mask: u8,
    ) {
        let [x0, y0, x1, y1] = rect.map(|c| c >> BLOCK_SHIFT);
        if x1 - x0 > 1 || y1 - y0 > 1 {
            return;
        }
        if !(-16384..=16384).contains(&min_pos.0) || !(-16384..=16384).contains(&min_pos.1) {
            return;
        }
        debug_assert!(
            (0..32).contains(&(i32::from(pos.0) - min_pos.0))
                && (0..32).contains(&(i32::from(pos.1) - min_pos.1))
        );
        let block = (u16::from(y0) << (8 - BLOCK_SHIFT)) | u16::from(x0);
        let span = u16::from(x1 != x0) | (u16::from(y1 != y0) << 1);
        if let Some(s) = self.slots.get_mut(slot) {
            *s = Sample {
                min_x: min_pos.0 as i16,
                min_y: min_pos.1 as i16,
                meta: pack_meta(shape, mask, what == Sampled::Explored),
                since: stamps.now,
                block,
                span,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_contains_is_exact_across_all_i16_positions() {
        for min in [-16384i16, -32, -1, 0, 1, 4096, 16384] {
            let s = Sample {
                min_x: min,
                min_y: min,
                ..Sample::default()
            };
            for pos in [
                i16::MIN,
                i16::MIN + 1,
                -16385,
                min.wrapping_sub(1),
                min,
                min.wrapping_add(15),
                min.wrapping_add(31),
                min.wrapping_add(32),
                16385,
                i16::MAX - 1,
                i16::MAX,
            ] {
                let want = (0..32).contains(&(i32::from(pos) - i32::from(min)));
                assert_eq!(s.contains((pos, min)), want, "min={min} pos={pos}");
                assert_eq!(s.contains((min, pos)), want, "min={min} pos={pos}");
            }
        }
    }
}
