//! The short search's coverage map (spec 1.6.5): the areas every expansion swept, as columns of
//! sorted y intervals, and the direction mask it implies for a node.
//!
//! Limits as the game's: 128 columns and 10 intervals per column; hitting either abandons the
//! rest of the area being added.

const MAX_COLUMNS: usize = 128;
const MAX_INTERVALS: usize = 10;

#[derive(Clone, Copy, Debug, Default)]
struct Column {
    start: i32,
    len: u8,
    /// `(top, bottom)`, inclusive, sorted and disjoint (non-touching).
    iv: [(i32, i32); MAX_INTERVALS],
}

impl Column {
    fn intervals(&self) -> &[(i32, i32)] {
        &self.iv[..usize::from(self.len)]
    }

    /// The first interval with `y <= bottom`.
    fn first_reaching(&self, y: i32) -> Option<(i32, i32)> {
        self.intervals().iter().copied().find(|&(_, b)| y <= b)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Coverage {
    /// Real columns, then the sentinel column starting at `W`.
    cols: [Column; MAX_COLUMNS + 1],
    n: usize,
}

impl Coverage {
    pub fn new() -> Self {
        Self {
            cols: [Column::default(); MAX_COLUMNS + 1],
            n: 1,
        }
    }

    /// One column `[0, W)` with no intervals (`reset_pathfinder_search_bounds`).
    pub fn reset(&mut self, width: i32) {
        self.cols[0] = Column::default();
        self.cols[1] = Column {
            start: width,
            ..Column::default()
        };
        self.n = 1;
    }

    /// The column containing `x`: the last whose start is `<= x` (column 0 if none). Starts
    /// strictly increase, since a split starts its new column inside the old one.
    fn column_of(&self, x: i32) -> usize {
        self.cols[..self.n]
            .partition_point(|c| c.start <= x)
            .saturating_sub(1)
    }

    /// Split column `i` at `x`, both halves keeping its intervals. False at the column limit.
    fn split(&mut self, i: usize, x: i32) -> bool {
        if self.n == MAX_COLUMNS {
            return false;
        }
        self.cols.copy_within(i + 1..=self.n, i + 2);
        self.cols[i + 1] = Column {
            start: x,
            ..self.cols[i]
        };
        self.n += 1;
        true
    }

    /// Add the area `left..=right` by `top..=bottom` (`add_pathfinder_area_to_coverage_map`).
    pub fn add(&mut self, left: i32, top: i32, right: i32, bottom: i32) {
        let mut i = self.column_of(left);
        if self.cols[i].start < left {
            if !self.split(i, left) {
                return;
            }
            i += 1;
        }
        if left > right {
            return;
        }
        while i < self.n && self.cols[i].start <= right {
            if self.cols[i + 1].start - 1 > right && !self.split(i, right + 1) {
                return;
            }
            if !add_interval(&mut self.cols[i], top, bottom) {
                return;
            }
            i += 1;
        }
    }

    /// `directions & keep` for a node at `(x, y)` (`mask_pathfinder_node_directions_by_coverage`).
    pub fn mask(&self, x: i32, y: i32, dirs: u8) -> u8 {
        let i = self.column_of(x);
        let c = &self.cols[i];
        let Some((top, bottom)) = c.first_reaching(y) else {
            return dirs;
        };
        let mut keep = 0u8;
        if y <= top {
            keep |= 0x19;
        }
        if y >= bottom {
            keep |= 0x46;
        }
        if x == c.start {
            keep |= 0x8c;
            if i > 0
                && let Some((t, b)) = self.cols[i - 1].first_reaching(y)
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
        if x == self.cols[i + 1].start - 1 {
            keep |= 0x23;
            if let Some((t, b)) = self.cols[i + 1].first_reaching(y)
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
        self.cols[..self.n]
            .iter()
            .map(|c| (c.start, c.intervals().to_vec()))
            .collect()
    }
}

/// Merge `[top, bottom]` into a column's intervals. False if a full list refused it.
fn add_interval(c: &mut Column, top: i32, bottom: i32) -> bool {
    let len = usize::from(c.len);
    let at = c.intervals().iter().position(|&(_, b)| top <= b + 1);
    let insert_at = match at {
        None => Some(len),
        Some(j) => {
            let (t, b) = c.iv[j];
            (bottom < t - 1 || top > b + 1).then_some(j)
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
        if c.iv[n].0 - 1 <= c.iv[t].1 {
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
mod tests {
    use super::*;

    #[test]
    fn areas_split_columns_and_merge_intervals() {
        let mut c = Coverage::new();
        c.reset(256);
        c.add(10, 10, 20, 20);
        assert_eq!(
            c.columns(),
            vec![(0, vec![]), (10, vec![(10, 20)]), (21, vec![])]
        );
        c.add(15, 21, 30, 40);
        assert_eq!(
            c.columns(),
            vec![
                (0, vec![]),
                (10, vec![(10, 20)]),
                (15, vec![(10, 40)]),
                (21, vec![(21, 40)]),
                (31, vec![]),
            ]
        );
    }

    #[test]
    fn split_happens_before_the_empty_check() {
        let mut c = Coverage::new();
        c.reset(256);
        c.add(50, 0, 40, 10);
        assert_eq!(c.columns(), vec![(0, vec![]), (50, vec![])]);
    }

    #[test]
    fn full_interval_list_abandons_the_rest() {
        let mut c = Coverage::new();
        c.reset(256);
        for k in 0..10 {
            c.add(0, k * 10, 5, k * 10 + 2);
        }
        c.add(0, 200, 10, 210);
        // Column 0..=5 is full and refused it, so the column 6..=10 was never reached.
        assert_eq!(c.columns()[0].1.len(), 10);
        assert_eq!(c.columns()[1], (6, vec![]));
    }

    #[test]
    fn column_limit_abandons_the_area() {
        let mut c = Coverage::new();
        c.reset(1024);
        for k in 0..200 {
            c.add(k * 2, 0, k * 2, 0);
        }
        assert_eq!(c.columns().len(), MAX_COLUMNS);
    }

    #[test]
    fn mask_keeps_only_directions_out_of_the_covered_area() {
        let mut c = Coverage::new();
        c.reset(256);
        c.add(10, 10, 20, 20);
        // Inside: nothing kept.
        assert_eq!(c.mask(15, 15, 0xff), 0);
        // Top edge, interior x: up directions kept.
        assert_eq!(c.mask(15, 10, 0xff), 0x19);
        // Top-left corner: up and left kept.
        assert_eq!(c.mask(10, 10, 0xff), 0x19 | 0x8c);
        // Uncovered column: unchanged.
        assert_eq!(c.mask(100, 15, 0xa5), 0xa5);
        // A neighboring covered column drops the directions into it.
        c.add(21, 5, 30, 25);
        assert_eq!(c.mask(20, 15, 0xff), 0x23 & !0x20 & !0x01 & !0x02);
    }
}
