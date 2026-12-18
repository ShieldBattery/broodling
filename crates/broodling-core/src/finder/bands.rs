//! Per array, where each 32-pixel band of coordinates begins, so that a lower bound is a table
//! lookup and a search over one band's entries instead of one over the whole array.
//!
//! The table depends only on the multiset of coordinates in an array, never on the order of
//! equal ones, so it changes exactly when a coordinate does: an entry inserted or removed, and
//! a move whose edge crosses a band edge.

use super::entry::{Edge, Idx};
use super::{Finder, Storage};

const SHIFT: u32 = 5;
/// The low edge of band 1. Band 0 reaches down without limit and the last band up without
/// limit, so every coordinate has a band; the bands between cover a 256-tile map with margin.
const BASE: i32 = -512;
const BANDS: usize = ((8192 + 1024) >> SHIFT) as usize;

/// The band holding `c`.
#[inline(always)]
fn band(c: i32) -> usize {
    (c.saturating_sub(BASE) >> SHIFT).clamp(0, BANDS as i32 - 1) as usize
}

/// For one array, `first[b]` for `b` in `0..=BANDS`: the number of entries whose coordinate lies
/// below band `b`, so `first[0]` is 0 and `first[BANDS]` the array's length.
#[derive(Clone, Debug)]
pub(super) struct Bands<I> {
    pub(super) first: Box<[I; BANDS + 1]>,
}

impl<I: Idx> Bands<I> {
    pub(super) fn new() -> Self {
        Self {
            first: Box::new([I::ZERO; BANDS + 1]),
        }
    }

    /// The first index of `a` (the array this table describes) whose coordinate is `>= coord`.
    pub(super) fn lower_bound<E: Edge>(&self, a: &[E], coord: i32) -> usize {
        let b = band(coord);
        // Every entry before `lo` lies in a lower band, so below `coord`; every entry from `hi`
        // on in a higher band, so above it.
        let (lo, hi) = (self.first[b].as_usize(), self.first[b + 1].as_usize());
        let at = if lo == hi {
            lo
        } else {
            lo + a[lo..hi].partition_point(|e| e.coord() < coord)
        };
        debug_assert_eq!(at, a.partition_point(|e| e.coord() < coord));
        at
    }

    /// Whether `a` holds at least one entry with `lo <= coord < hi`.
    ///
    /// Uses the band table alone whenever a complete band strictly between `lo` and `hi` is
    /// non-empty or every band covering `lo..hi` is empty, avoiding a binary search and `a` load.
    #[inline]
    pub(super) fn has_entry_in<E: Edge>(&self, a: &[E], lo: i32, hi: i32) -> bool {
        if lo >= hi {
            return false;
        }
        let b_lo = band(lo);
        let b_hi = band(hi);
        let has = if self.first[b_lo] == self.first[b_hi + 1] {
            false
        } else if b_lo + 1 < b_hi && self.first[b_lo + 1] < self.first[b_hi] {
            true
        } else {
            let i = self.lower_bound(a, lo);
            a.get(i).is_some_and(|e| e.coord() < hi)
        };
        debug_assert_eq!(
            has,
            a.get(self.lower_bound(a, lo))
                .is_some_and(|e| e.coord() < hi)
        );
        has
    }

    /// An entry with coordinate `c` was inserted.
    pub(super) fn inserted(&mut self, c: i32) {
        for f in &mut self.first[band(c) + 1..] {
            f.inc();
        }
    }

    /// An entry with coordinate `c` was removed.
    pub(super) fn removed(&mut self, c: i32) {
        for f in &mut self.first[band(c) + 1..] {
            f.dec();
        }
    }

    /// Two edges on this axis moved from `(old0, old1)` to `(new0, new1)`.
    /// Most steps cross neither band boundary, so combine the two checks into one branch.
    #[inline]
    pub(super) fn moved_pair(&mut self, old0: i32, new0: i32, old1: i32, new1: i32) {
        if ((old0 ^ new0) | (old1 ^ new1)) >> SHIFT != 0 {
            self.moved(old0, new0);
            self.moved(old1, new1);
        }
    }

    /// An entry's coordinate changed from `old` to `new`.
    #[inline]
    pub(super) fn moved(&mut self, old: i32, new: i32) {
        // `BASE` is a multiple of the band width, so two coordinates in one band agree above
        // the band bits; most moves stay in their band, and almost all crossings step by one.
        if (old ^ new) >> SHIFT != 0 {
            let (a, b) = (band(old), band(new));
            if b == a + 1 {
                self.first[b].dec();
            } else if a == b + 1 {
                self.first[a].inc();
            } else if a != b {
                self.crossed_far(a, b);
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn crossed_far(&mut self, a: usize, b: usize) {
        if b > a {
            for f in &mut self.first[a + 1..=b] {
                f.dec();
            }
        } else {
            for f in &mut self.first[b + 1..=a] {
                f.inc();
            }
        }
    }

    /// The table recounted for the array `a`.
    pub(super) fn rebuild<E: Edge>(&mut self, a: &[E]) {
        self.first.fill(I::ZERO);
        for e in a {
            self.first[band(e.coord()) + 1].inc();
        }
        for b in 1..=BANDS {
            let prev = self.first[b - 1];
            self.first[b].add_assign(prev);
        }
    }
}

impl Bands<u16> {
    /// Widen a 16-bit band table to 32-bit indices.
    pub(super) fn widen(&self) -> Bands<u32> {
        let mut first = Box::new([0u32; BANDS + 1]);
        for (dst, &src) in first.iter_mut().zip(self.first.iter()) {
            *dst = u32::from(src);
        }
        Bands { first }
    }
}

impl<I: Copy> crate::recopy::Recopy for Bands<I> {
    fn recopy(&mut self, src: &Self) {
        self.first.copy_from_slice(&src.first[..]);
    }
}

impl Finder {
    /// The first index of the x (`axis` 0) or y (`axis` 1) array whose coordinate is `>= coord`.
    pub fn lower_bound(&self, axis: usize, coord: i32) -> usize {
        match &self.storage {
            Storage::Narrow(c) => c.bands[axis].lower_bound(&c.axes[axis], coord),
            Storage::Wide(c) => Self::lower_bound_wide(c, axis, coord),
        }
    }

    #[cold]
    #[inline(never)]
    fn lower_bound_wide(
        c: &super::Core<super::entry::WideEdge, u32>,
        axis: usize,
        coord: i32,
    ) -> usize {
        c.bands[axis].lower_bound(&c.axes[axis], coord)
    }
}

#[cfg(test)]
impl Finder {
    /// Assert each band table is the one recounted from its array.
    pub(super) fn assert_bands(&self) {
        match &self.storage {
            Storage::Narrow(c) => {
                for axis in 0..2 {
                    let mut fresh = Bands::<u16>::new();
                    fresh.rebuild(&c.axes[axis]);
                    assert_eq!(fresh.first, c.bands[axis].first, "axis {axis} bands");
                }
            }
            Storage::Wide(c) => {
                for axis in 0..2 {
                    let mut fresh = Bands::<u32>::new();
                    fresh.rebuild(&c.axes[axis]);
                    assert_eq!(fresh.first, c.bands[axis].first, "axis {axis} bands");
                }
            }
        }
    }
}
