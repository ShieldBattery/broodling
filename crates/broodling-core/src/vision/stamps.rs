//! Change stamps on the vision bits, and a memo of sampled tile masks that they keep exact
//! (vision.md 7, "Work tracks change").
//!
//! A sprite's mask is a pure function of its box and the vision bits of the tiles the box
//! samples. Between refresh frames those bits change only where a reveal clears one, so most
//! boxes sample the same bits frame after frame. [`VisionStamps`] numbers every change to the
//! vision bits and records, per 8x8-tile block, the number of the last change inside it;
//! [`TileSamples`] keeps each sprite slot's last sampled mask with the number current when it
//! was taken. A memo entry is exact while its key matches and no block under its rectangle
//! changed since.

/// A block is 8 by 8 tiles; a map has at most 256 by 256 tiles.
const BLOCK_SHIFT: u32 = 3;
const BLOCKS_PER_ROW: usize = 256 >> BLOCK_SHIFT;
const BLOCKS: usize = BLOCKS_PER_ROW * BLOCKS_PER_ROW;

/// Numbered changes to the vision bits (the low half of each tile word).
///
/// Every writer of those bits reports here: [`Self::touch_all`] for a write that may cover the
/// whole map (the refresh reset, the vision cheats, the map's fog mask, a copy or import of the
/// tiles), [`Self::touch_run`] for a run of tiles in one row that a reveal changed.
#[derive(Clone, Debug)]
pub struct VisionStamps {
    /// The number of the last change. Counts from 1 and never wraps in a game.
    now: u64,
    /// The number of the last change that may have touched every tile.
    whole: u64,
    /// The number of the last change inside each block, row-major.
    blocks: Box<[u64; BLOCKS]>,
    /// The number the current reveal's changes take, or 0 between reveals.
    open: u64,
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
            whole: 1,
            blocks: Box::new([0; BLOCKS]),
            open: 0,
        }
    }

    /// The vision bits of any tile may have changed.
    pub fn touch_all(&mut self) {
        self.now += 1;
        self.whole = self.now;
    }

    /// The number of the last change.
    pub const fn now(&self) -> u64 {
        self.now
    }

    /// Whether no write that may cover the whole map came after change `since`.
    pub const fn unchanged_since_whole(&self, since: u64) -> bool {
        since >= self.whole
    }

    /// Start a reveal: its changes share one number, taken on its first change.
    pub(super) const fn begin(&mut self) {
        self.open = 0;
    }

    /// A reveal changed tiles `x0..=x1` of row `y`, all on the map.
    pub(super) fn touch_run(&mut self, y: i32, x0: i32, x1: i32) {
        if self.open == 0 {
            self.now += 1;
            self.open = self.now;
        }
        let row = (y as usize >> BLOCK_SHIFT) * BLOCKS_PER_ROW;
        for b in (x0 as usize >> BLOCK_SHIFT)..=(x1 as usize >> BLOCK_SHIFT) {
            self.blocks[row + b] = self.open;
        }
    }

    /// Whether no vision bit in `blocks` changed after change `since`.
    #[inline]
    fn unchanged_since(&self, since: u64, blocks: [u16; 4]) -> bool {
        if since >= self.now {
            return true;
        }
        let at = |b: u16| self.blocks[usize::from(b) % BLOCKS];
        let last = at(blocks[0])
            .max(at(blocks[1]))
            .max(at(blocks[2]).max(at(blocks[3])));
        since >= self.whole && last <= since
    }
}

/// What a box samples: the visible bits, or the explored bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampled {
    Visible,
    Explored,
}

/// A memo entry: the key, the change number it was taken at, the blocks at the corners of the
/// tile rectangle it read (which cover it, as it spans at most two blocks each way) and the
/// mask.
#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    key: u64,
    since: u64,
    blocks: [u16; 4],
    mask: u8,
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

    /// The key of a `w` by `h` box at `(x, y)` sampling `what`, never 0 (the key of an empty
    /// entry); `None` for a negative size, which is not kept.
    pub fn key(x: i16, y: i16, w: i16, h: i16, what: Sampled) -> Option<u64> {
        let what = match what {
            Sampled::Visible => 1,
            Sampled::Explored => 2,
        };
        (w >= 0 && h >= 0).then(|| {
            u64::from(x as u16)
                | u64::from(y as u16) << 16
                | u64::from(w as u16) << 32
                | u64::from(h as u16) << 47
                | what << 62
        })
    }

    /// Slot `slot`'s memo for `key`, if it is still exact.
    #[inline]
    pub fn get(&self, stamps: &VisionStamps, slot: usize, key: u64) -> Option<u8> {
        let s = self.slots.get(slot)?;
        (s.key == key && stamps.unchanged_since(s.since, s.blocks)).then_some(s.mask)
    }

    /// Keep `mask`, sampled now from tiles `x0..=x1` by `y0..=y1` of the map, as slot `slot`'s
    /// memo for `key`. A rectangle spanning more than two blocks either way is not kept.
    pub fn put(
        &mut self,
        stamps: &VisionStamps,
        slot: usize,
        key: u64,
        [x0, y0, x1, y1]: [u8; 4],
        mask: u8,
    ) {
        let block = |x: u8, y: u8| {
            (usize::from(y) >> BLOCK_SHIFT) * BLOCKS_PER_ROW + (usize::from(x) >> BLOCK_SHIFT)
        };
        let (bx0, by0, bx1, by1) = (
            x0 >> BLOCK_SHIFT,
            y0 >> BLOCK_SHIFT,
            x1 >> BLOCK_SHIFT,
            y1 >> BLOCK_SHIFT,
        );
        if bx1 - bx0 > 1 || by1 - by0 > 1 {
            return;
        }
        let corners = [block(x0, y0), block(x1, y0), block(x0, y1), block(x1, y1)];
        if let Some(s) = self.slots.get_mut(slot) {
            *s = Sample {
                key,
                since: stamps.now,
                blocks: corners.map(|b| b as u16),
                mask,
            };
        }
    }
}
