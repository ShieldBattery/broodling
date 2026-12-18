//! Compact and wide array entries and index types for [`Finder`](super::Finder).
//!
//! Normal games fit well within 16-bit signed coordinates and 12-bit unit slots (below 4096), so
//! the finder stores 8-byte entries and 16-bit back-indices. Inputs with coordinates outside `i16`
//! or capacities of 4096 units or more fall back to 16-byte entries and 32-bit indices.

use super::FinderBox;
use crate::list::Slot;

/// The largest unit capacity whose unit slots fit in the 12-bit unit field of [`NarrowEdge::tag`]
/// (leaving 1 bit for `high` and 3 bits for the folded occupancy key) and whose array indices fit
/// in [`u16`]. Covers [`PoolLimits::EXTENDED`](crate::limits::PoolLimits::EXTENDED) (3400 units).
pub(super) const NARROW_MAX_UNITS: usize = 4095;

/// Fold a 4-bit occupancy key (`0..=15`) into a 3-bit bucket (`0..=7`) for inline filtering:
/// keys `0..=5` (players 0..5) and `11` (neutral minerals/geysers -> bucket 6) are exact;
/// remaining keys share bucket 7.
#[inline(always)]
pub(super) const fn key_bucket(key: u8) -> u8 {
    if key <= 5 {
        key
    } else if key == 11 {
        6
    } else {
        7
    }
}

/// Fold a 16-bit key mask into an 8-bit mask over [`key_bucket`]s: bit `b` is 1 iff any key in
/// bucket `b` has its bit set in `keys`.
#[inline(always)]
pub(super) const fn fold_key_mask(keys: u16) -> u8 {
    let exact_0_5 = (keys & 0x003f) as u8;
    let neutral_11 = (((keys >> 11) & 1) as u8) << 6;
    let rest = if keys & 0xf7c0 != 0 { 0x80 } else { 0 };
    exact_0_5 | neutral_11 | rest
}

/// Per-unit back-index table for narrow storage (`unit_capacity <= NARROW_MAX_UNITS`): one
/// `[u16; 4]` per unit slot, indexed by the slot's index, holding the array positions of the
/// unit's `L`, `R`, `T` and `B` entries.
#[derive(Clone, Debug)]
pub(super) struct NarrowPos(Vec<[u16; 4]>);

impl NarrowPos {
    pub(super) fn slice(&self, len: usize) -> &[[u16; 4]] {
        &self.0[..len]
    }
}

impl std::ops::Index<usize> for NarrowPos {
    type Output = [u16; 4];

    #[inline(always)]
    fn index(&self, i: usize) -> &[u16; 4] {
        &self.0[i]
    }
}

impl std::ops::IndexMut<usize> for NarrowPos {
    #[inline(always)]
    fn index_mut(&mut self, i: usize) -> &mut [u16; 4] {
        &mut self.0[i]
    }
}

/// Per-unit back-index storage (`Vec<[I; 4]>` for both narrow and wide storage).
pub(super) trait PosTable<I: Copy>:
    Clone + std::fmt::Debug + std::ops::Index<usize, Output = [I; 4]> + std::ops::IndexMut<usize>
{
    fn new(unit_capacity: usize, fill: I) -> Self;
    fn recopy_from(&mut self, src: &Self);
    fn reserve_like_from(&mut self, src: &Self);
}

impl PosTable<u16> for NarrowPos {
    fn new(unit_capacity: usize, fill: u16) -> Self {
        Self(vec![[fill; 4]; unit_capacity])
    }

    fn recopy_from(&mut self, src: &Self) {
        crate::recopy::Recopy::recopy(&mut self.0, &src.0);
    }

    fn reserve_like_from(&mut self, src: &Self) {
        crate::recopy::Recopy::reserve_like(&mut self.0, &src.0);
    }
}

impl PosTable<u32> for Vec<[u32; 4]> {
    fn new(unit_capacity: usize, fill: u32) -> Self {
        vec![[fill; 4]; unit_capacity]
    }

    fn recopy_from(&mut self, src: &Self) {
        crate::recopy::Recopy::recopy(self, src);
    }

    fn reserve_like_from(&mut self, src: &Self) {
        crate::recopy::Recopy::reserve_like(self, src);
    }
}

/// Array index type: `u16` in the narrow fast path, `u32` in the wide fallback.
pub(super) trait Idx: Copy + PartialEq + Eq + Ord {
    type Pos: PosTable<Self>;
    const NOT_IN: Self;
    const ZERO: Self;
    fn from_usize(i: usize) -> Self;
    fn as_usize(self) -> usize;
    fn as_u32(self) -> u32;
    fn inc(&mut self);
    fn dec(&mut self);
    fn add_assign(&mut self, rhs: Self);
}

impl Idx for u16 {
    type Pos = NarrowPos;
    const NOT_IN: Self = u16::MAX;
    const ZERO: Self = 0;

    #[inline(always)]
    fn from_usize(i: usize) -> Self {
        i as u16
    }

    #[inline(always)]
    fn as_usize(self) -> usize {
        self as usize
    }

    #[inline(always)]
    fn as_u32(self) -> u32 {
        u32::from(self)
    }

    #[inline(always)]
    fn inc(&mut self) {
        *self += 1;
    }

    #[inline(always)]
    fn dec(&mut self) {
        *self -= 1;
    }

    #[inline(always)]
    fn add_assign(&mut self, rhs: Self) {
        *self += rhs;
    }
}

impl Idx for u32 {
    type Pos = Vec<[u32; 4]>;
    const NOT_IN: Self = u32::MAX;
    const ZERO: Self = 0;

    #[inline(always)]
    fn from_usize(i: usize) -> Self {
        i as u32
    }

    #[inline(always)]
    fn as_usize(self) -> usize {
        self as usize
    }

    #[inline(always)]
    fn as_u32(self) -> u32 {
        self
    }

    #[inline(always)]
    fn inc(&mut self) {
        *self += 1;
    }

    #[inline(always)]
    fn dec(&mut self) {
        *self -= 1;
    }

    #[inline(always)]
    fn add_assign(&mut self, rhs: Self) {
        *self += rhs;
    }
}

/// One sorted-array entry: its coordinate, its unit, whether it is the high (`R`/`B`) edge, and
/// a copy of the unit's two stored coordinates on the other axis (`T`/`B` in x, `L`/`R` in y).
pub(super) trait Edge: Copy {
    fn new(coord: i32, unit: Slot, high: bool, across: [i32; 2], key: u8) -> Self;
    fn coord(self) -> i32;
    fn set_coord(&mut self, c: i32);
    fn unit(self) -> Slot;
    fn high(self) -> bool;
    fn key_bucket(self) -> u8;
    fn set_key(&mut self, key: u8);
    fn across(self) -> [i32; 2];
    fn set_across(&mut self, a: [i32; 2]);
    fn in_y_range(self, top: i16, bottom: i16) -> bool;
    fn in_y_le(self, top: i16, lim: i16) -> bool;
    fn overlaps_across_16(self, lo: i16, hi: i16) -> bool;
}

/// Compact 8-byte entry for coordinates in `i16` and unit slots below 4096.
///
/// Aligned to 8 bytes so copies and bubbles move one 64-bit word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C, align(8))]
pub(super) struct NarrowEdge {
    coord: i16,
    across: [i16; 2],
    /// Bits `0..12`: unit slot index; bit `12`: high (`R`/`B`) edge; bits `13..16`: key bucket.
    tag: u16,
}

impl NarrowEdge {
    const UNIT_MASK: u16 = 0x0fff;
    const HIGH_BIT: u16 = 0x1000;
    const KEY_SHIFT: u32 = 13;

    #[inline(always)]
    pub(super) const fn fits(c: i32) -> bool {
        (c as i16) as i32 == c
    }

    #[inline(always)]
    pub(super) const fn fits_box(b: FinderBox) -> bool {
        Self::fits_all4(b.left, b.right, b.top, b.bottom)
    }

    /// Whether all four coordinates fit in `i16`, tested with one unsigned range check.
    #[inline(always)]
    pub(super) const fn fits_all4(a: i32, b: i32, c: i32, d: i32) -> bool {
        let mask = (a.wrapping_add(0x8000)
            | b.wrapping_add(0x8000)
            | c.wrapping_add(0x8000)
            | d.wrapping_add(0x8000)) as u32;
        let ok = mask < 0x10000;
        debug_assert!(ok == (Self::fits(a) & Self::fits(b) & Self::fits(c) & Self::fits(d)));
        ok
    }

    #[inline(always)]
    pub(super) const fn coord_i16(self) -> i16 {
        self.coord
    }

    #[inline(always)]
    pub(super) const fn unit_raw(self) -> u16 {
        self.tag & Self::UNIT_MASK
    }
}

impl Edge for NarrowEdge {
    #[inline(always)]
    fn new(coord: i32, unit: Slot, high: bool, across: [i32; 2], key: u8) -> Self {
        debug_assert!(Self::fits(coord));
        debug_assert!(Self::fits(across[0]) && Self::fits(across[1]));
        debug_assert!(unit.index() <= NARROW_MAX_UNITS);
        debug_assert!(key < 16);
        Self {
            coord: coord as i16,
            across: [across[0] as i16, across[1] as i16],
            tag: (unit.index() as u16)
                | (u16::from(high) << 12)
                | (u16::from(key_bucket(key)) << Self::KEY_SHIFT),
        }
    }

    #[inline(always)]
    fn coord(self) -> i32 {
        i32::from(self.coord)
    }

    #[inline(always)]
    fn set_coord(&mut self, c: i32) {
        debug_assert!(Self::fits(c));
        self.coord = c as i16;
    }

    #[inline(always)]
    fn unit(self) -> Slot {
        Slot::new((self.tag & Self::UNIT_MASK) as usize)
    }

    #[inline(always)]
    fn high(self) -> bool {
        self.tag & Self::HIGH_BIT != 0
    }

    #[inline(always)]
    fn key_bucket(self) -> u8 {
        (self.tag >> Self::KEY_SHIFT) as u8
    }

    #[inline(always)]
    fn set_key(&mut self, key: u8) {
        debug_assert!(key < 16);
        self.tag = (self.tag & 0x1fff) | (u16::from(key_bucket(key)) << Self::KEY_SHIFT);
    }

    #[inline(always)]
    fn across(self) -> [i32; 2] {
        [i32::from(self.across[0]), i32::from(self.across[1])]
    }

    #[inline(always)]
    fn set_across(&mut self, a: [i32; 2]) {
        debug_assert!(Self::fits(a[0]) && Self::fits(a[1]));
        self.across = [a[0] as i16, a[1] as i16];
    }

    #[inline(always)]
    fn in_y_range(self, top: i16, bottom: i16) -> bool {
        (self.across[1] >= top) & (self.across[0] < bottom)
    }

    #[inline(always)]
    fn in_y_le(self, top: i16, lim: i16) -> bool {
        (self.across[1] >= top) & (self.across[0] <= lim)
    }

    #[inline(always)]
    fn overlaps_across_16(self, lo: i16, hi: i16) -> bool {
        (self.across[1] >= lo) & (self.across[0] <= hi)
    }
}

/// Full-width 16-byte entry for coordinates outside `i16` or unit capacities above
/// [`NARROW_MAX_UNITS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct WideEdge {
    coord: i32,
    across: [i32; 2],
    unit: Slot,
    high: bool,
    key: u8,
}

impl Edge for WideEdge {
    #[inline(always)]
    fn new(coord: i32, unit: Slot, high: bool, across: [i32; 2], key: u8) -> Self {
        Self {
            coord,
            across,
            unit,
            high,
            key,
        }
    }

    #[inline(always)]
    fn coord(self) -> i32 {
        self.coord
    }

    #[inline(always)]
    fn set_coord(&mut self, c: i32) {
        self.coord = c;
    }

    #[inline(always)]
    fn unit(self) -> Slot {
        self.unit
    }

    #[inline(always)]
    fn high(self) -> bool {
        self.high
    }

    #[inline(always)]
    fn key_bucket(self) -> u8 {
        key_bucket(self.key)
    }

    #[inline(always)]
    fn set_key(&mut self, key: u8) {
        self.key = key;
    }

    #[inline(always)]
    fn across(self) -> [i32; 2] {
        self.across
    }

    #[inline(always)]
    fn set_across(&mut self, a: [i32; 2]) {
        self.across = a;
    }

    #[inline(always)]
    fn in_y_range(self, top: i16, bottom: i16) -> bool {
        (self.across[1] >= i32::from(top)) & (self.across[0] < i32::from(bottom))
    }

    #[inline(always)]
    fn in_y_le(self, top: i16, lim: i16) -> bool {
        (self.across[1] >= i32::from(top)) & (self.across[0] <= i32::from(lim))
    }

    #[inline(always)]
    fn overlaps_across_16(self, lo: i16, hi: i16) -> bool {
        (self.across[1] as i16 >= lo) & (self.across[0] as i16 <= hi)
    }
}

const _: () = assert!(size_of::<NarrowEdge>() == 8);
const _: () = assert!(align_of::<NarrowEdge>() == 8);
const _: () = assert!(size_of::<WideEdge>() == 16);
