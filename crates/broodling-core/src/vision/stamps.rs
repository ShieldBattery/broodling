//! Change stamps on the vision bits, and a memo of sampled tile masks that they keep exact
//! (vision.md 7, "Work tracks change").
//!
//! A sprite's mask is a pure function of its box and the vision bits of the tiles the box
//! samples. Between refresh frames those bits change only where a reveal clears one, so most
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

/// Numbered changes to the vision bits (the low half of each tile word).
///
/// Every writer of those bits reports here: [`Self::touch_all`] for a write that may cover the
/// whole map (the vision cheats, the map's fog mask, a copy or import of the tiles),
/// [`Self::touch_all_visible`] for the refresh reset, which leaves the explored bits alone, and
/// [`Self::touch_run`] for a run of tiles in one row that a reveal changed.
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
        }
    }

    /// Start the numbering again, as new. Every number taken before is meaningless after.
    pub fn restart(&mut self) {
        self.now = 1;
        self.last = [1; 2];
        self.whole = [1; 2];
        self.blocks.iter_mut().for_each(|b| b.fill(0));
        self.open = 0;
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
    }

    /// Any vision bit of any tile may have changed.
    pub fn touch_all(&mut self) {
        self.now += 1;
        self.whole = [self.now; 2];
        self.last = [self.now; 2];
    }

    /// Any visible bit of any tile may have changed; no explored bit did.
    pub fn touch_all_visible(&mut self) {
        self.now += 1;
        self.whole[0] = self.now;
        self.last[0] = self.now;
    }

    /// The number of the last change.
    pub const fn now(&self) -> u32 {
        self.now
    }

    /// Whether no write that may cover the whole map came after change `since`.
    pub const fn unchanged_since_whole(&self, since: u32) -> bool {
        since >= self.whole[0] && since >= self.whole[1]
    }

    /// Start a reveal: its changes share one number, taken on its first change.
    pub(super) const fn begin(&mut self) {
        self.open = 0;
    }

    /// A reveal changed the `half` bits of tiles `x0..=x1` of row `y`, all on the map.
    pub(super) fn touch_run(&mut self, half: Sampled, y: i32, x0: i32, x1: i32) {
        if self.open == 0 {
            self.now += 1;
            self.open = self.now;
        }
        let h = half as usize;
        self.last[h] = self.open;
        let row = (y as usize >> BLOCK_SHIFT) * BLOCKS_PER_ROW;
        for b in (x0 as usize >> BLOCK_SHIFT)..=(x1 as usize >> BLOCK_SHIFT) {
            self.blocks[h][row + b] = self.open;
        }
    }

    /// Whether no bit of `half` in the blocks under tiles `rect` changed after change `since`,
    /// given that some bit of it changed somewhere after `since`. The rectangle spans at most
    /// two blocks each way.
    #[inline]
    fn unchanged_since(&self, half: usize, since: u32, [x0, y0, x1, y1]: [u8; 4]) -> bool {
        let blocks = &self.blocks[half];
        let block = |x: u8, y: u8| {
            (usize::from(y) >> BLOCK_SHIFT) * BLOCKS_PER_ROW + (usize::from(x) >> BLOCK_SHIFT)
        };
        let at = |x: u8, y: u8| blocks[block(x, y) % BLOCKS];
        let last = at(x0, y0).max(at(x1, y0)).max(at(x0, y1).max(at(x1, y1)));
        since >= self.whole[half] && last <= since
    }
}

/// The shape of an empty entry; no unit or sprite has it.
const NO_SHAPE: u16 = u16::MAX;

/// A memo entry: the sprite's position and its shape (what decides its box's size and the half
/// it samples), the number up to which the mask is known exact, the tiles `x0, y0, x1, y1`
/// (inclusive) the box sampled, which half, and the mask.
#[derive(Clone, Copy, Debug)]
struct Sample {
    pos: (i16, i16),
    since: u32,
    shape: u16,
    rect: [u8; 4],
    explored: bool,
    mask: u8,
}

// Sixteen bytes per sprite slot.
const _: () = assert!(size_of::<Sample>() == 16);

impl Default for Sample {
    fn default() -> Self {
        Self {
            pos: (0, 0),
            since: 0,
            shape: NO_SHAPE,
            rect: [0; 4],
            explored: false,
            mask: 0,
        }
    }
}

impl Sample {
    /// The mask, if the tiles are unchanged since the entry's number; that number then moves up
    /// to now, so the next check is a comparison while nothing changes.
    #[inline]
    fn exact(&mut self, stamps: &VisionStamps) -> Option<u8> {
        let half = usize::from(self.explored);
        if self.since < stamps.last[half] {
            if !stamps.unchanged_since(half, self.since, self.rect) {
                return None;
            }
            self.since = stamps.now;
        }
        Some(self.mask)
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

    /// Slot `slot`'s mask for a box of `shape` at `pos`, if its entry is for that box and still
    /// exact.
    #[inline]
    pub fn get(
        &mut self,
        stamps: &VisionStamps,
        slot: usize,
        pos: (i16, i16),
        shape: u16,
    ) -> Option<u8> {
        let s = self.slots.get_mut(slot)?;
        if s.shape != shape || s.pos != pos {
            return None;
        }
        s.exact(stamps)
    }

    /// Slot `slot`'s mask for a box of `shape` that moved to `pos` and samples tiles `rect`, if
    /// its entry sampled the same tiles and is still exact; the entry then takes the position.
    pub fn get_moved(
        &mut self,
        stamps: &VisionStamps,
        slot: usize,
        (pos, shape): ((i16, i16), u16),
        rect: [u8; 4],
    ) -> Option<u8> {
        let s = self.slots.get_mut(slot)?;
        if s.shape != shape || s.rect != rect {
            return None;
        }
        let mask = s.exact(stamps)?;
        s.pos = pos;
        Some(mask)
    }

    /// Keep `mask`, sampled now from the `what` bits of tiles `x0..=x1` by `y0..=y1` of the map,
    /// as slot `slot`'s memo for a box of `shape` at `pos`. A rectangle spanning more than two
    /// blocks either way is not kept.
    pub fn put(
        &mut self,
        stamps: &VisionStamps,
        slot: usize,
        (pos, shape): ((i16, i16), u16),
        what: Sampled,
        rect: [u8; 4],
        mask: u8,
    ) {
        let [x0, y0, x1, y1] = rect.map(|c| c >> BLOCK_SHIFT);
        if x1 - x0 > 1 || y1 - y0 > 1 {
            return;
        }
        if let Some(s) = self.slots.get_mut(slot) {
            *s = Sample {
                pos,
                since: stamps.now,
                shape,
                rect,
                explored: what == Sampled::Explored,
                mask,
            };
        }
    }
}
