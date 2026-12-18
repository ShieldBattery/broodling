//! The short search's coverage map (spec 1.6.5): the areas every expansion swept, as columns of
//! sorted y intervals, and the direction mask it implies for a node.
//!
//! Limits as the game's: 128 columns and 10 intervals per column; hitting either abandons the
//! rest of the area being added.
//!
//! The columns' starts are kept apart from their interval lists, in column order and padded past
//! the last column, so finding a column is a branchless 16- or 32-wide count over one small array;
//! past 32 columns, two binary steps first pick the 32-column block. A column's intervals live in
//! a pool slot that never moves: a split shifts only the starts and the slot numbers, and copies
//! the one list it divides. Every coordinate the search produces fits 16 bits (node points are
//! 16-bit and edges offset them by a unit's extents).

const MAX_COLUMNS: usize = 128;
const MAX_INTERVALS: usize = 10;
/// Unallocated tail pool slot for columns with at most one interval.
const NO_SLOT: u8 = u8::MAX;
/// Starts past the sentinel's, so the search never moves onto them.
const PAD: i16 = i16::MAX;

/// 16-bit mask with bit `k` set iff `slice[k] > x`. Staging the booleans through `[u8; 16]` lets
/// LLVM lower the whole scan to `pcmpgtw + packsswb + pmovmskb`.
#[inline(always)]
fn gt_mask_16(slice: &[i16], x: i16) -> u32 {
    let s: &[i16; 16] = slice[..16].try_into().unwrap();
    let mut b = [0u8; 16];
    for i in 0..16 {
        b[i] = u8::from(s[i] > x);
    }
    let mut m = 0u32;
    for (i, &bit) in b.iter().enumerate() {
        m |= u32::from(bit) << i;
    }
    m
}

/// Index of the first element strictly greater than `x` in a 16-element slice, or 16 if none.
#[inline(always)]
fn first_gt_16(slice: &[i16], x: i16) -> usize {
    (gt_mask_16(slice, x) | (1 << 16)).trailing_zeros() as usize
}

/// First interval and metadata of one column, stored directly by column index so `mask`, `add`,
/// and `split` never touch the tail pool when a column has at most one interval (or `y <= bot`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct ColHead {
    top: i16,
    bot: i16,
    len: u8,
    slot: u8,
    _pad: [u8; 2],
}

impl ColHead {
    /// Empty column sentinel: `top > bot` (`i16::MAX > i16::MIN`) guarantees `y >= top && y <= bot`
    /// is false for every `i32`, letting branchless neighbor checks in [`Coverage::mask`] skip
    /// empty-column branches.
    const EMPTY: Self = Self {
        top: i16::MAX,
        bot: i16::MIN,
        len: 0,
        slot: NO_SLOT,
        _pad: [0; 2],
    };
}

/// Remaining intervals (`1..MAX_INTERVALS`) for a column with at least two intervals.
type Tail = [(i16, i16); MAX_INTERVALS - 1];

#[derive(Clone, Debug)]
pub(super) struct Coverage {
    /// Column `i` starts at `starts[i]`; `starts[n]` is the sentinel's start, `W`, and every
    /// entry after it is [`PAD`].
    starts: [i16; MAX_COLUMNS + 1],
    /// Column `i`'s first interval, total interval count, and optional tail pool slot live at
    /// `heads[i + 1]`; index `0` (left sentinel) and index `n + 1` (right sentinel) are always
    /// [`ColHead::EMPTY`], so neighbor lookups in [`Self::mask`] need no bounds or `i > 0` branch.
    heads: [ColHead; MAX_COLUMNS + 2],
    /// Tail intervals (`1..len`) for columns that have reached `len >= 2`. Each created column
    /// allocates at most one slot, so `pool_len <= n <= MAX_COLUMNS`.
    pool: [Tail; MAX_COLUMNS],
    n: usize,
    pool_len: usize,
    /// Upper bound on every column's interval count since the last reset (at most `MAX_INTERVALS`).
    max_iv_len: u8,
    /// Conservative bounds of all areas added since the last reset: any query with `x < min_x`,
    /// `x > max_x` or `y > max_y` reaches no interval.
    min_x: i32,
    max_x: i32,
    max_y: i32,
}

impl Coverage {
    pub fn new() -> Self {
        let mut c = Self {
            starts: [PAD; MAX_COLUMNS + 1],
            heads: [ColHead::EMPTY; MAX_COLUMNS + 2],
            pool: [[(0, 0); MAX_INTERVALS - 1]; MAX_COLUMNS],
            n: 1,
            pool_len: 0,
            max_iv_len: 0,
            min_x: i32::MAX,
            max_x: i32::MIN,
            max_y: i32::MIN,
        };
        c.reset(0);
        c
    }

    /// One column `[0, W)` with no intervals (`reset_pathfinder_search_bounds`).
    pub fn reset(&mut self, width: i32) {
        self.starts[2..=self.n].fill(PAD);
        self.starts[0] = 0;
        self.starts[1] = width as i16;
        self.heads[1] = ColHead::EMPTY;
        self.heads[2] = ColHead::EMPTY;
        debug_assert_eq!(self.heads[0].len, 0);
        self.n = 1;
        self.pool_len = 0;
        self.max_iv_len = 0;
        self.min_x = i32::MAX;
        self.max_x = i32::MIN;
        self.max_y = i32::MIN;
    }

    /// The column containing `x`: the last whose start is `<= x` (column 0 if none). Starts
    /// strictly increase, `starts[0] == 0`, `starts[n] == W`, and entries past `n` are `PAD`
    /// (`i16::MAX`), so finding the first start `> x` via SIMD compare + `trailing_zeros` (after
    /// 2 branchless binary steps into a 32-column block when `n > 32`) gives the exact column
    /// index without software popcount.
    #[inline(always)]
    fn column_of_i16(&self, x: i16) -> usize {
        let n = self.n.min(MAX_COLUMNS);
        let col = if n <= 16 {
            first_gt_16(&self.starts[1..17], x).min(n - 1)
        } else if n <= 32 {
            let lo = gt_mask_16(&self.starts[1..17], x);
            let hi = gt_mask_16(&self.starts[17..33], x);
            ((lo | (hi << 16)).trailing_zeros() as usize).min(n - 1)
        } else {
            let mut base = if self.starts[64] <= x {
                64usize
            } else {
                0usize
            };
            if self.starts[base + 32] <= x {
                base += 32;
            }
            let lo = gt_mask_16(&self.starts[base + 1..base + 17], x);
            let hi = gt_mask_16(&self.starts[base + 17..base + 33], x);
            (base + (lo | (hi << 16)).trailing_zeros() as usize).min(n - 1)
        };
        debug_assert_eq!(col, self.starts[1..self.n].partition_point(|&s| s <= x));
        col
    }

    /// The first interval of `column` with `y <= bottom`.
    #[inline(always)]
    fn first_reaching(&self, column: usize, y: i32) -> Option<(i32, i32)> {
        let h = self.heads[column + 1];
        if h.len == 0 {
            return None;
        }
        if y <= i32::from(h.bot) {
            return Some((i32::from(h.top), i32::from(h.bot)));
        }
        if h.len == 1 {
            return None;
        }
        self.first_reaching_tail(h, y)
    }

    #[inline(never)]
    fn first_reaching_tail(&self, h: ColHead, y: i32) -> Option<(i32, i32)> {
        let tail = &self.pool[usize::from(h.slot)][..usize::from(h.len) - 1];
        if y > i32::from(tail[tail.len() - 1].1) {
            return None;
        }
        for &(t, b) in tail {
            if y <= i32::from(b) {
                return Some((i32::from(t), i32::from(b)));
            }
        }
        None
    }

    /// Split column `i` at `x`, both halves keeping its intervals. False at the column limit.
    fn split(&mut self, i: usize, x: i32) -> bool {
        let n = self.n;
        if n == MAX_COLUMNS {
            return false;
        }
        self.starts.copy_within(i + 1..=n, i + 2);
        self.heads.copy_within(i + 2..=n + 1, i + 3);
        self.starts[i + 1] = x as i16;
        let mut h = self.heads[i + 1];
        if h.len >= 2 {
            let dst = self.pool_len;
            debug_assert!(dst < MAX_COLUMNS);
            self.pool[dst] = self.pool[usize::from(h.slot)];
            h.slot = dst as u8;
            self.pool_len = dst + 1;
        } else {
            h.slot = NO_SLOT;
        }
        self.heads[i + 2] = h;
        self.n = n + 1;
        debug_assert!(self.pool_len <= self.n);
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
        let mut i = self.column_of_i16(left as i16);
        if i32::from(self.starts[i]) < left {
            if !self.split(i, left) {
                return;
            }
            i += 1;
        }
        if left > right {
            return;
        }
        // Column 0 absorbs x < 0 and the last column absorbs x >= W, so widen the bounds
        // accordingly if either map edge is covered.
        self.min_x = if left <= 0 {
            i32::MIN
        } else {
            self.min_x.min(left)
        };
        self.max_x = if right >= i32::from(self.starts[self.n]) - 1 {
            i32::MAX
        } else {
            self.max_x.max(right)
        };
        self.max_y = self.max_y.max(bottom);
        while i < self.n && i32::from(self.starts[i]) <= right {
            if i32::from(self.starts[i + 1]) - 1 > right && !self.split(i, right + 1) {
                return;
            }
            if !self.add_interval(i, top as i16, bottom as i16) {
                return;
            }
            self.max_iv_len = self.max_iv_len.max(self.heads[i + 1].len);
            i += 1;
        }
    }

    /// Merge `[top, bottom]` into column `col`'s intervals. False if a full list refused it.
    #[inline]
    fn add_interval(&mut self, col: usize, top: i16, bottom: i16) -> bool {
        let h = &mut self.heads[col + 1];
        let len = h.len;
        if len == 0 {
            h.top = top;
            h.bot = bottom;
            h.len = 1;
            return true;
        }
        if len == 1 {
            let (t0, b0) = (h.top, h.bot);
            let (top32, bottom32) = (i32::from(top), i32::from(bottom));
            if top32 <= i32::from(b0) + 1 && bottom32 >= i32::from(t0) - 1 {
                h.top = t0.min(top);
                h.bot = b0.max(bottom);
                return true;
            }
            let slot = if h.slot == NO_SLOT {
                let s = self.pool_len;
                debug_assert!(s < MAX_COLUMNS);
                self.pool_len = s + 1;
                h.slot = s as u8;
                s
            } else {
                usize::from(h.slot)
            };
            if bottom32 < i32::from(t0) - 1 {
                self.pool[slot][0] = (t0, b0);
                h.top = top;
                h.bot = bottom;
            } else {
                self.pool[slot][0] = (top, bottom);
            }
            h.len = 2;
            debug_assert!(self.pool_len <= self.n);
            return true;
        }
        self.add_interval_multi(col, top, bottom)
    }

    fn add_interval_multi(&mut self, col: usize, top: i16, bottom: i16) -> bool {
        let h = &mut self.heads[col + 1];
        let len = usize::from(h.len);
        let tail_len = len - 1;
        let tail = &mut self.pool[usize::from(h.slot)];
        let (top32, bottom32) = (i32::from(top), i32::from(bottom));
        if top32 <= i32::from(h.bot) + 1 {
            if bottom32 < i32::from(h.top) - 1 {
                if len == MAX_INTERVALS {
                    return false;
                }
                tail.copy_within(0..tail_len, 1);
                tail[0] = (h.top, h.bot);
                h.top = top;
                h.bot = bottom;
                h.len += 1;
                return true;
            }
            h.top = h.top.min(top);
            h.bot = h.bot.max(bottom);
            let mut n = 0usize;
            while n < tail_len && i32::from(tail[n].0) - 1 <= i32::from(h.bot) {
                h.bot = h.bot.max(tail[n].1);
                n += 1;
            }
            if n > 0 {
                tail.copy_within(n..tail_len, 0);
                h.len -= n as u8;
            }
            return true;
        }
        let at = tail[..tail_len]
            .iter()
            .position(|&(_, b)| top32 <= i32::from(b) + 1);
        let insert_at = match at {
            None => Some(tail_len),
            Some(j) => {
                let (t, b) = tail[j];
                (bottom32 < i32::from(t) - 1 || top32 > i32::from(b) + 1).then_some(j)
            }
        };
        if let Some(j) = insert_at {
            if len == MAX_INTERVALS {
                return false;
            }
            tail.copy_within(j..tail_len, j + 1);
            tail[j] = (top, bottom);
            h.len += 1;
            return true;
        }
        let j = at.unwrap_or(0);
        tail[j].0 = tail[j].0.min(top);
        tail[j].1 = tail[j].1.max(bottom);
        let mut n = j + 1;
        while n < tail_len && i32::from(tail[n].0) - 1 <= i32::from(tail[j].1) {
            tail[j].1 = tail[j].1.max(tail[n].1);
            n += 1;
        }
        if n > j + 1 {
            tail.copy_within(n..tail_len, j + 1);
            h.len -= (n - (j + 1)) as u8;
        }
        true
    }

    /// Add a slice of expansion areas in order, coalescing adjacent areas that share the exact
    /// same `[left, right]` span and overlap or touch vertically whenever neither the column nor
    /// the per-column interval limit can be hit (so splits and merges are identical).
    pub fn add_areas(&mut self, areas: &[[i32; 4]]) {
        #[cfg(debug_assertions)]
        let mut check = (areas.len() > 1).then(|| self.clone());
        let mut k = 0;
        while k < areas.len() {
            let [l, mut t, r, mut b] = areas[k];
            k += 1;
            if self.n + 2 <= MAX_COLUMNS && usize::from(self.max_iv_len) < MAX_INTERVALS {
                while k < areas.len() {
                    let [nl, nt, nr, nb] = areas[k];
                    if nl == l && nr == r && t.max(nt) <= b.min(nb) + 1 {
                        t = t.min(nt);
                        b = b.max(nb);
                        k += 1;
                    } else {
                        break;
                    }
                }
            }
            self.add(l, t, r, b);
        }
        #[cfg(debug_assertions)]
        if let Some(ref mut expected) = check {
            for &[l, t, r, b] in areas {
                expected.add(l, t, r, b);
            }
            debug_assert_eq!(self.n, expected.n, "add_areas column count differs");
            debug_assert_eq!(
                &self.starts[..=self.n],
                &expected.starts[..=expected.n],
                "add_areas column starts differ"
            );
            for i in 0..self.n {
                let (h1, h2) = (self.heads[i + 1], expected.heads[i + 1]);
                debug_assert_eq!((h1.len, h1.top, h1.bot), (h2.len, h2.top, h2.bot));
                if h1.len > 1 {
                    let n = usize::from(h1.len - 1);
                    debug_assert_eq!(
                        &self.pool[usize::from(h1.slot)][..n],
                        &expected.pool[usize::from(h2.slot)][..n]
                    );
                }
            }
        }
    }

    /// `directions & keep` for a node at `(x, y)` (`mask_pathfinder_node_directions_by_coverage`).
    ///
    /// When the column and both adjacent columns hold at most one interval (the common case), the
    /// boundary and neighbor checks run branchlessly against `heads[i..=i + 2]` using the
    /// [`ColHead::EMPTY`] sentinel (`top > bot`).
    pub fn mask(&self, x: i32, y: i32, dirs: u8) -> u8 {
        debug_assert!(i32::from(x as i16) == x);
        let x16 = x as i16;
        if x < self.min_x || x > self.max_x || y > self.max_y {
            debug_assert!(self.first_reaching(self.column_of_i16(x16), y).is_none());
            return dirs;
        }
        let i = self.column_of_i16(x16);
        let h = self.heads[i + 1];
        if h.len == 1 {
            if y > i32::from(h.bot) {
                return dirs;
            }
            let hl = self.heads[i];
            let hr = self.heads[i + 2];
            if (hl.len | hr.len) <= 1 {
                let top = i32::from(h.top);
                let bot = i32::from(h.bot);
                let mut keep = (u8::from(y <= top) * 0x19) | (u8::from(y >= bot) * 0x46);

                let lt = i32::from(hl.top);
                let lb = i32::from(hl.bot);
                let at_l = x16 == self.starts[i];
                let cov_l = at_l & (y >= lt) & (y <= lb);
                let drop_l = (u8::from(cov_l) * 0x80)
                    | (u8::from(cov_l & (y > lt)) * 0x08)
                    | (u8::from(cov_l & (y < lb)) * 0x04);
                keep = (keep | (u8::from(at_l) * 0x8c)) & !drop_l;

                let rt = i32::from(hr.top);
                let rb = i32::from(hr.bot);
                let at_r = x == i32::from(self.starts[i + 1]) - 1;
                let cov_r = at_r & (y >= rt) & (y <= rb);
                let drop_r = (u8::from(cov_r) * 0x20)
                    | u8::from(cov_r & (y > rt))
                    | (u8::from(cov_r & (y < rb)) * 0x02);
                keep = (keep | (u8::from(at_r) * 0x23)) & !drop_r;

                let res = dirs & keep;
                debug_assert_eq!(res, self.mask_multi(i, x, y, dirs));
                return res;
            }
        } else if h.len == 0 {
            return dirs;
        }
        self.mask_multi(i, x, y, dirs)
    }

    #[cold]
    #[inline(never)]
    fn mask_multi(&self, i: usize, x: i32, y: i32, dirs: u8) -> u8 {
        let Some((top, bottom)) = self.first_reaching(i, y) else {
            return dirs;
        };
        let mut keep = 0u8;
        if y <= top {
            keep |= 0x19;
        }
        if y >= bottom {
            keep |= 0x46;
        }
        if dirs & 0x8c != 0 && x == i32::from(self.starts[i]) {
            keep |= 0x8c;
            if i > 0
                && let Some((t, b)) = self.first_reaching(i - 1, y)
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
        if dirs & 0x23 != 0 && x == i32::from(self.starts[i + 1]) - 1 {
            keep |= 0x23;
            if let Some((t, b)) = self.first_reaching(i + 1, y)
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
                let h = self.heads[i + 1];
                let mut iv = Vec::with_capacity(usize::from(h.len));
                if h.len > 0 {
                    iv.push((i32::from(h.top), i32::from(h.bot)));
                    if h.len > 1 {
                        for &(t, b) in &self.pool[usize::from(h.slot)][..usize::from(h.len) - 1] {
                            iv.push((i32::from(t), i32::from(b)));
                        }
                    }
                }
                (i32::from(self.starts[i]), iv)
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "coverage_tests.rs"]
mod tests;
