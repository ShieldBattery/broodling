//! An index over the contours for the short search's terrain copy (pathfinding.md 1.6.2 step 2):
//! per side, the contours an expansion could keep, listed by chunk of the other axis.
//!
//! The copy walks one side's contours in array order over a band of `pos` and keeps those whose
//! range, offset by the mover's extents, meets the expansion's window `lo..=hi`. The window is at
//! most [`WINDOW`] wide and never negative, and the offsets are a unit type's extents, so a contour
//! whose range cannot reach any window starting in a chunk is left out of that chunk's list. Each
//! list keeps array order, and the copy acts only on contours it keeps, so walking a chunk's list
//! instead of the whole side changes nothing.
//!
//! Each list is also indexed by band of `pos`, so the copy starts its walk at the band's first
//! entry instead of searching the list for it.

use super::contours::Contour;
use broodling_rules::generated::units::BOUNDS;

/// Chunk width along the other axis, in pixels.
const CHUNK: i32 = 128;
/// The widest window `hi - lo` the lists allow for: an expansion's area spans at most 64 pixels
/// either side of its point.
pub const WINDOW: i32 = 128;
/// Band height along `pos`, in pixels.
const BAND: i32 = 128;

/// A contour in a chunk list: its `pos`, for finding where the walk starts, and its array index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkEntry {
    pub pos: i16,
    pub index: u16,
}

/// The chunk lists of the four sides.
#[derive(Clone, Debug, Default)]
pub struct ContourChunks {
    /// Per side, chunk `c`'s list is `items[starts[c]..starts[c + 1]]`.
    starts: [Vec<u32>; 4],
    /// Per side, entries of the side's contour array, ascending within each chunk. A side of
    /// more contours than a `u16` can index has no lists.
    items: [Vec<ChunkEntry>; 4],
    /// Per side, bands per chunk: one more than the band of the side's largest `pos`.
    bands: [usize; 4],
    /// Per side, chunk `c`'s band `b` begins at `band_starts[c * bands + b]` in its list: the
    /// first entry with `pos >= b * BAND`, and for band 0 the list's start (a contour on the
    /// map's edge can lie before 0).
    band_starts: [Vec<u16>; 4],
    /// Per offset slot, the smallest and largest offset over all unit types (`o = [top, -right,
    /// -bottom, left]`, pathfinding.md 1.6.2).
    reach: [(i32, i32); 4],
}

/// The inner offsets' bounds over every unit type's extents.
fn offset_bounds() -> [(i32, i32); 4] {
    let mut r = [(i32::MAX, i32::MIN); 4];
    for &[l, t, rt, b] in BOUNDS.iter() {
        for (k, v) in [t, -rt, -b, l].into_iter().enumerate() {
            let v = i32::from(v);
            r[k] = (r[k].0.min(v), r[k].1.max(v));
        }
    }
    r
}

impl ContourChunks {
    pub(super) fn build(sides: &[Vec<Contour>; 4]) -> Self {
        let reach = offset_bounds();
        let mut out = Self {
            reach,
            ..Self::default()
        };
        for (s, side) in sides.iter().enumerate() {
            if side.len() > usize::from(u16::MAX) {
                continue;
            }
            // Contour `i` can be kept for a window starting in chunk `c` only if its lowest
            // offset start is at most the chunk's last start plus the window, and its highest
            // offset end at least the chunk's first coordinate.
            let reach_of = |c: &Contour| {
                let lo = i32::from(c.from) + reach[usize::from(c.flags & 3)].0;
                let hi = i32::from(c.to) + reach[usize::from((c.flags >> 2) & 3)].1;
                (lo, hi)
            };
            let top = side.iter().map(|c| reach_of(c).1).max().unwrap_or(-1);
            let n = if top < 0 {
                0
            } else {
                (top / CHUNK + 1) as usize
            };
            let mut lists: Vec<Vec<ChunkEntry>> = vec![Vec::new(); n];
            for (i, c) in side.iter().enumerate() {
                let (lo, hi) = reach_of(c);
                if hi < 0 {
                    continue;
                }
                // Chunks with `c * CHUNK <= hi` and `lo <= c * CHUNK + CHUNK - 1 + WINDOW`.
                let first =
                    ((lo - CHUNK + 1 - WINDOW).max(0) as u32).div_ceil(CHUNK as u32) as usize;
                let last = (hi / CHUNK) as usize;
                for list in lists.iter_mut().take(last + 1).skip(first) {
                    list.push(ChunkEntry {
                        pos: c.pos,
                        index: i as u16,
                    });
                }
            }
            out.starts[s].push(0);
            let top_pos = side.iter().map(|c| i32::from(c.pos)).max().unwrap_or(0);
            let bands = (top_pos.max(0) / BAND + 1) as usize;
            out.bands[s] = bands;
            for list in &lists {
                out.items[s].extend_from_slice(list);
                out.starts[s].push(out.items[s].len() as u32);
                out.band_starts[s].push(0);
                for b in 1..bands {
                    let first = list.partition_point(|e| i32::from(e.pos) < b as i32 * BAND);
                    out.band_starts[s].push(first as u16);
                }
            }
        }
        out
    }

    /// The entries, ascending, of the contours on `side` whose range offset by `o` can meet a
    /// window `lo..=hi`: every one that does is among them. `None` when the index does not cover
    /// the window or the offsets, and the caller must walk the whole side.
    pub fn near(&self, side: usize, lo: i32, hi: i32, o: &[i32; 4]) -> Option<&[ChunkEntry]> {
        self.chunk(side, lo, hi, o).map(|(_, list)| list)
    }

    /// As [`Self::near`], from the first entry with `pos >= from`, found by stepping from the
    /// start of its band.
    #[inline]
    pub fn near_from(
        &self,
        side: usize,
        lo: i32,
        hi: i32,
        o: &[i32; 4],
        from: i32,
    ) -> Option<&[ChunkEntry]> {
        let (c, list) = self.chunk(side, lo, hi, o)?;
        let bands = self.bands[side];
        if list.is_empty() {
            return Some(list);
        }
        let b = (from.max(0) / BAND) as usize;
        if b >= bands {
            // Every entry's `pos` is in an earlier band.
            return Some(&[]);
        }
        let mut i = usize::from(self.band_starts[side][c * bands + b]);
        while i < list.len() && i32::from(list[i].pos) < from {
            i += 1;
        }
        Some(&list[i..])
    }

    /// As [`Self::near`], with the index in the list of its first entry with `pos >= from`,
    /// found by a binary search of its band.
    pub fn near_split(
        &self,
        side: usize,
        lo: i32,
        hi: i32,
        o: &[i32; 4],
        from: i32,
    ) -> Option<(&[ChunkEntry], usize)> {
        let (c, list) = self.chunk(side, lo, hi, o)?;
        let bands = self.bands[side];
        if list.is_empty() {
            return Some((list, 0));
        }
        let b = (from.max(0) / BAND) as usize;
        if b >= bands {
            // Every entry's `pos` is in an earlier band.
            return Some((list, list.len()));
        }
        let starts = &self.band_starts[side][c * bands..(c + 1) * bands];
        let first = usize::from(starts[b]);
        let end = starts.get(b + 1).map_or(list.len(), |&e| usize::from(e));
        let i = first + list[first..end].partition_point(|e| i32::from(e.pos) < from);
        Some((list, i))
    }

    /// The chunk of `lo` and its list, if the index covers the window and offsets.
    #[inline]
    fn chunk(&self, side: usize, lo: i32, hi: i32, o: &[i32; 4]) -> Option<(usize, &[ChunkEntry])> {
        let starts = &self.starts[side];
        let covered = !starts.is_empty()
            && lo >= 0
            && hi - lo <= WINDOW
            && o.iter()
                .zip(&self.reach)
                .all(|(&v, &(a, b))| a <= v && v <= b);
        if !covered {
            return None;
        }
        let c = (lo / CHUNK) as usize;
        if c + 1 >= starts.len() {
            return Some((0, &[]));
        }
        Some((
            c,
            &self.items[side][starts[c] as usize..starts[c + 1] as usize],
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn contour(pos: i16, from: i16, len: i16, flags: u8) -> Contour {
        Contour {
            pos,
            from,
            to: from + len,
            side: 0,
            flags,
        }
    }

    proptest! {
        /// Every contour whose offset range meets a covered window is in the window's list, and
        /// the list keeps array order.
        #[test]
        fn lists_hold_every_contour_a_window_can_keep(
            raw in prop::collection::vec((-2i16..64, 0i16..2048, 0i16..300, 0u8..16), 1..200),
            queries in prop::collection::vec((0i32..2300, 0i32..=WINDOW, 0usize..228), 1..40),
        ) {
            let mut side: Vec<Contour> =
                raw.iter().map(|&(p, f, l, fl)| contour(p * 8, f, l, fl)).collect();
            side.sort_by_key(|e| (e.pos, e.from));
            let sides = [side.clone(), side.clone(), side.clone(), side];
            let chunks = ContourChunks::build(&sides);
            for (lo, width, unit) in queries {
                let [l, t, r, b] = BOUNDS[unit].map(i32::from);
                let o = [t, -r, -b, l];
                let list = chunks.near(1, lo, lo + width, &o).expect("covered");
                for from in [-20, -16, -5, 0, 1, 63, 127, 128, 129, 200, 300, 511, 512, 600] {
                    let start = list.partition_point(|e| i32::from(e.pos) < from);
                    prop_assert_eq!(
                        chunks.near_from(1, lo, lo + width, &o, from).expect("covered"),
                        &list[start..]
                    );
                    prop_assert_eq!(
                        chunks.near_split(1, lo, lo + width, &o, from).expect("covered"),
                        (list, start)
                    );
                }
                prop_assert!(list.windows(2).all(|w| w[0].index < w[1].index));
                prop_assert!(list.iter().all(|e| e.pos == sides[1][usize::from(e.index)].pos));
                for (i, c) in sides[1].iter().enumerate() {
                    let from = i32::from(c.from) + o[usize::from(c.flags & 3)];
                    let to = i32::from(c.to) + o[usize::from((c.flags >> 2) & 3)];
                    if from <= lo + width && to >= lo {
                        prop_assert!(list.iter().any(|e| usize::from(e.index) == i), "contour {i} missing");
                    }
                }
            }
        }
    }

    #[test]
    fn uncovered_windows_fall_back() {
        let sides: [Vec<Contour>; 4] = std::array::from_fn(|_| vec![contour(0, 0, 10, 0)]);
        let chunks = ContourChunks::build(&sides);
        let o = [8, -8, -8, 8];
        assert_eq!(
            chunks.near(0, 0, 10, &o),
            Some(&[ChunkEntry { pos: 0, index: 0 }][..])
        );
        assert_eq!(chunks.near(0, 4000, 4010, &o), Some(&[][..]));
        assert_eq!(chunks.near(0, -1, 10, &o), None);
        assert_eq!(chunks.near(0, 0, WINDOW + 1, &o), None);
        assert_eq!(chunks.near(0, 0, 10, &[999, -8, -8, 8]), None);
    }
}
