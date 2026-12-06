//! Per array, where each 16-pixel band of coordinates begins, so that a lower bound is a table
//! lookup and a search over one band's entries instead of one over the whole array.
//!
//! The table depends only on the multiset of coordinates in an array, never on the order of
//! equal ones, so it changes exactly when a coordinate does: an entry inserted or removed, and
//! a move whose edge crosses a band edge.

use super::{Entry, Finder};

const SHIFT: u32 = 4;
/// The low edge of band 1. Band 0 reaches down without limit and the last band up without
/// limit, so every coordinate has a band; the bands between cover a 256-tile map with margin.
const BASE: i32 = -512;
const BANDS: usize = ((8192 + 1024) >> SHIFT) as usize;

/// The band holding `c`.
fn band(c: i32) -> usize {
    (c.saturating_sub(BASE) >> SHIFT).clamp(0, BANDS as i32 - 1) as usize
}

/// For one array, `first[b]` for `b` in `0..=BANDS`: the number of entries whose coordinate lies
/// below band `b`, so `first[0]` is 0 and `first[BANDS]` the array's length.
#[derive(Clone, Debug)]
pub(super) struct Bands {
    first: Vec<u32>,
}

impl Bands {
    pub(super) fn new() -> Self {
        Self {
            first: vec![0; BANDS + 1],
        }
    }

    /// The first index of `a` (the array this table describes) whose coordinate is `>= coord`.
    pub(super) fn lower_bound(&self, a: &[Entry], coord: i32) -> usize {
        let b = band(coord);
        // Every entry before `lo` lies in a lower band, so below `coord`; every entry from `hi`
        // on in a higher band, so above it.
        let (lo, hi) = (self.first[b] as usize, self.first[b + 1] as usize);
        let at = lo + a[lo..hi].partition_point(|e| e.coord < coord);
        debug_assert_eq!(at, a.partition_point(|e| e.coord < coord));
        at
    }

    /// An entry with coordinate `c` was inserted.
    pub(super) fn inserted(&mut self, c: i32) {
        for f in &mut self.first[band(c) + 1..] {
            *f += 1;
        }
    }

    /// An entry with coordinate `c` was removed.
    pub(super) fn removed(&mut self, c: i32) {
        for f in &mut self.first[band(c) + 1..] {
            *f -= 1;
        }
    }

    /// An entry's coordinate changed from `old` to `new`.
    #[inline]
    pub(super) fn moved(&mut self, old: i32, new: i32) {
        // `BASE` is a multiple of the band width, so two coordinates in one band agree above
        // the band bits; most moves stay in their band.
        if (old ^ new) >> SHIFT != 0 {
            self.crossed(old, new);
        }
    }

    fn crossed(&mut self, old: i32, new: i32) {
        let (a, b) = (band(old), band(new));
        if b > a {
            for f in &mut self.first[a + 1..=b] {
                *f -= 1;
            }
        } else if b < a {
            for f in &mut self.first[b + 1..=a] {
                *f += 1;
            }
        }
    }

    /// The table recounted for the array `a`.
    pub(super) fn rebuild(&mut self, a: &[Entry]) {
        self.first.fill(0);
        for e in a {
            self.first[band(e.coord) + 1] += 1;
        }
        for b in 1..=BANDS {
            self.first[b] += self.first[b - 1];
        }
    }
}

impl crate::recopy::Recopy for Bands {
    fn recopy(&mut self, src: &Self) {
        let Self { first } = self;
        first.recopy(&src.first);
    }
}

impl Finder {
    /// The first index of the x (`axis` 0) or y (`axis` 1) array whose coordinate is `>= coord`.
    pub fn lower_bound(&self, axis: usize, coord: i32) -> usize {
        self.bands[axis].lower_bound(&self.axes[axis], coord)
    }
}

#[cfg(test)]
impl Finder {
    /// Assert each band table is the one recounted from its array.
    pub(super) fn assert_bands(&self) {
        for axis in 0..2 {
            let mut fresh = Bands::new();
            fresh.rebuild(&self.axes[axis]);
            assert_eq!(fresh.first, self.bands[axis].first, "axis {axis} bands");
        }
    }
}
