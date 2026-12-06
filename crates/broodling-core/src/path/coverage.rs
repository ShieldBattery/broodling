//! The short search's coverage map (spec 1.6.5): the areas every expansion swept, as columns of
//! sorted y intervals, and the direction mask it implies for a node.
//!
//! Limits as the game's: 128 columns and 10 intervals per column; hitting either abandons the
//! rest of the area being added.
//!
//! The columns' starts are kept apart from their interval lists, in column order and padded past
//! the last column, so finding a column is a count over one small array. A column's
//! intervals live in a pool slot that never moves: a split shifts only the starts and the slot
//! numbers, and copies the one list it divides. Every coordinate the search produces fits 16 bits
//! (node points are 16-bit and edges offset them by a unit's extents).

const MAX_COLUMNS: usize = 128;
const MAX_INTERVALS: usize = 10;
/// The pool slot of the sentinel column, which never holds an interval.
const SENTINEL_SLOT: u8 = MAX_COLUMNS as u8;
/// Starts past the sentinel's, so the search never moves onto them.
const PAD: i16 = i16::MAX;

/// One column's intervals: `(top, bottom)`, inclusive, sorted and disjoint (non-touching).
#[derive(Clone, Copy, Debug, Default)]
struct Intervals {
    len: u8,
    iv: [(i16, i16); MAX_INTERVALS],
}

impl Intervals {
    fn as_slice(&self) -> &[(i16, i16)] {
        &self.iv[..usize::from(self.len)]
    }

    /// The first interval with `y <= bottom`.
    fn first_reaching(&self, y: i32) -> Option<(i32, i32)> {
        self.as_slice()
            .iter()
            .find(|&&(_, b)| y <= i32::from(b))
            .map(|&(t, b)| (i32::from(t), i32::from(b)))
    }
}

#[derive(Clone, Debug)]
pub(super) struct Coverage {
    /// Column `i` starts at `starts[i]`; `starts[n]` is the sentinel's start, `W`, and every
    /// entry after it is [`PAD`].
    starts: [i16; MAX_COLUMNS + 1],
    /// Column `i`'s intervals are `pool[slot[i] as usize]`.
    slot: [u8; MAX_COLUMNS + 1],
    /// Slot `k < n` belongs to the `k`-th column made since the reset; the last slot is the
    /// sentinel's, always empty.
    pool: [Intervals; MAX_COLUMNS + 1],
    n: usize,
}

impl Coverage {
    pub fn new() -> Self {
        let mut c = Self {
            starts: [PAD; MAX_COLUMNS + 1],
            slot: [SENTINEL_SLOT; MAX_COLUMNS + 1],
            pool: [Intervals::default(); MAX_COLUMNS + 1],
            n: 1,
        };
        c.reset(0);
        c
    }

    /// One column `[0, W)` with no intervals (`reset_pathfinder_search_bounds`).
    pub fn reset(&mut self, width: i32) {
        self.starts[2..=self.n].fill(PAD);
        self.starts[0] = 0;
        self.starts[1] = width as i16;
        self.slot[0] = 0;
        self.slot[1] = SENTINEL_SLOT;
        self.pool[0].len = 0;
        self.n = 1;
    }

    /// The column containing `x`: the last whose start is `<= x` (column 0 if none). Starts
    /// strictly increase, since a split starts its new column inside the old one, and column 0
    /// starts at 0, so the column's index is the count of later starts at or before `x`. The
    /// count runs over whole groups of 16 entries, without a branch per entry; the sentinel and
    /// padding it may take in lie past every real start, so they count only for a point at or
    /// past `W`, which the clamp gives the last column.
    fn column_of(&self, x: i32) -> usize {
        const LANES: usize = 16;
        let x = x.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
        let mut acc = [0u16; LANES];
        let groups = self.starts[1..].as_chunks::<LANES>().0;
        for chunk in groups.iter().take(self.n.div_ceil(LANES)) {
            for (a, &s) in acc.iter_mut().zip(chunk) {
                *a += u16::from(s <= x);
            }
        }
        usize::from(acc.iter().sum::<u16>()).min(self.n - 1)
    }

    fn intervals(&self, column: usize) -> &Intervals {
        &self.pool[usize::from(self.slot[column])]
    }

    /// Split column `i` at `x`, both halves keeping its intervals. False at the column limit.
    fn split(&mut self, i: usize, x: i32) -> bool {
        let n = self.n;
        if n == MAX_COLUMNS {
            return false;
        }
        self.starts.copy_within(i + 1..=n, i + 2);
        self.slot.copy_within(i + 1..=n, i + 2);
        self.starts[i + 1] = x as i16;
        self.pool[n] = *self.intervals(i);
        self.slot[i + 1] = n as u8;
        self.n = n + 1;
        true
    }

    /// Add the area `left..=right` by `top..=bottom` (`add_pathfinder_area_to_coverage_map`).
    /// One corner of every area is the expanded node's point, on the map, so `left < W`: no
    /// column starts at or past the sentinel, and the starts stay increasing through it.
    pub fn add(&mut self, left: i32, top: i32, right: i32, bottom: i32) {
        debug_assert!(left < i32::from(self.starts[self.n]));
        debug_assert!(
            [left, top, right + 1, bottom]
                .iter()
                .all(|&v| i32::from(v as i16) == v)
        );
        let mut i = self.column_of(left);
        if i32::from(self.starts[i]) < left {
            if !self.split(i, left) {
                return;
            }
            i += 1;
        }
        if left > right {
            return;
        }
        while i < self.n && i32::from(self.starts[i]) <= right {
            if i32::from(self.starts[i + 1]) - 1 > right && !self.split(i, right + 1) {
                return;
            }
            let slot = usize::from(self.slot[i]);
            if !add_interval(&mut self.pool[slot], top as i16, bottom as i16) {
                return;
            }
            i += 1;
        }
    }

    /// `directions & keep` for a node at `(x, y)` (`mask_pathfinder_node_directions_by_coverage`).
    pub fn mask(&self, x: i32, y: i32, dirs: u8) -> u8 {
        let i = self.column_of(x);
        let Some((top, bottom)) = self.intervals(i).first_reaching(y) else {
            return dirs;
        };
        let mut keep = 0u8;
        if y <= top {
            keep |= 0x19;
        }
        if y >= bottom {
            keep |= 0x46;
        }
        if x == i32::from(self.starts[i]) {
            keep |= 0x8c;
            if i > 0
                && let Some((t, b)) = self.intervals(i - 1).first_reaching(y)
                && t <= y
            {
                keep &= !0x80;
                if y > t {
                    keep &= !0x08;
                }
                if y < b {
                    keep &= !0x04;
                }
            }
        }
        if x == i32::from(self.starts[i + 1]) - 1 {
            keep |= 0x23;
            if let Some((t, b)) = self.intervals(i + 1).first_reaching(y)
                && t <= y
            {
                keep &= !0x20;
                if y > t {
                    keep &= !0x01;
                }
                if y < b {
                    keep &= !0x02;
                }
            }
        }
        dirs & keep
    }

    /// The columns as `(start, intervals)`, for tests.
    #[cfg(test)]
    pub fn columns(&self) -> Vec<(i32, Vec<(i32, i32)>)> {
        (0..self.n)
            .map(|i| {
                let iv = self.intervals(i).as_slice();
                let iv = iv.iter().map(|&(t, b)| (i32::from(t), i32::from(b)));
                (i32::from(self.starts[i]), iv.collect())
            })
            .collect()
    }
}

/// Merge `[top, bottom]` into a column's intervals. False if a full list refused it.
fn add_interval(c: &mut Intervals, top: i16, bottom: i16) -> bool {
    let len = usize::from(c.len);
    let (top32, bottom32) = (i32::from(top), i32::from(bottom));
    let at = c
        .as_slice()
        .iter()
        .position(|&(_, b)| top32 <= i32::from(b) + 1);
    let insert_at = match at {
        None => Some(len),
        Some(j) => {
            let (t, b) = c.iv[j];
            (bottom32 < i32::from(t) - 1 || top32 > i32::from(b) + 1).then_some(j)
        }
    };
    if let Some(j) = insert_at {
        if len == MAX_INTERVALS {
            return false;
        }
        c.iv.copy_within(j..len, j + 1);
        c.iv[j] = (top, bottom);
        c.len += 1;
        return true;
    }
    let j = at.unwrap_or(0);
    c.iv[j].0 = c.iv[j].0.min(top);
    c.iv[j].1 = c.iv[j].1.max(bottom);
    // Merge every pair that now touches, from the start of the list.
    let mut t = 0;
    let mut n = 1;
    while n < usize::from(c.len) {
        if i32::from(c.iv[n].0) - 1 <= i32::from(c.iv[t].1) {
            c.iv[t].1 = c.iv[t].1.max(c.iv[n].1);
            c.iv.copy_within(n + 1..usize::from(c.len), n);
            c.len -= 1;
        } else {
            t = n;
            n += 1;
        }
    }
    true
}

#[cfg(test)]
#[path = "coverage_tests.rs"]
mod tests;
