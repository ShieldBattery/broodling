//! The 1-based binary min-heap both searches use (spec 1.4, 1.6.1), read from the binary's sift
//! loops. It holds node indices alongside their inline signed 32-bit `total` keys, with sentinels
//! at indices 0 (`i32::MIN`) and `len + 1` (`i32::MAX`).
//!
//! - Push: append, then sift up while the parent's total is **greater than or equal to** the new
//!   node's, so a pushed node rises above parents with an equal total.
//! - Pop: take index 1, shrink, move the old last entry to 1 and sift down: the left child unless
//!   the right child exists and is strictly smaller; stop when the moving total is `<=` the
//!   child's.
//! - Update: find the node scanning from the last index down, then sift up as for a push.
//!
//! The game keeps a sentinel of total -1 at index 0; totals are never negative, so stopping the
//! sift-up at index 1 is the same.

#[derive(Clone, Debug)]
pub(super) struct Heap<const N: usize> {
    /// `items[1..=len]` and their keys `keys[1..=len]`; index 0 is unused.
    items: [u16; N],
    keys: [i32; N],
    len: usize,
}

impl<const N: usize> Heap<N> {
    /// A heap of at most `N - 2` entries (index 0 holds the `-∞` sift-up sentinel and index
    /// `len + 1` holds the `+∞` sift-down sentinel).
    pub fn new() -> Self {
        let mut keys = [i32::MAX; N];
        keys[0] = i32::MIN;
        Self {
            items: [0; N],
            keys,
            len: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Entries in heap order (index 1 first).
    #[cfg(test)]
    pub fn entries(&self) -> &[u16] {
        &self.items[1..=self.len]
    }

    /// Debug cross-check: verify every stored key matches the caller's node total.
    #[cfg(debug_assertions)]
    pub fn debug_keys_match(&self, mut total_of: impl FnMut(u16) -> i32) -> bool {
        (1..=self.len).all(|i| self.keys[i] == total_of(self.items[i]))
    }

    #[inline]
    pub fn push(&mut self, node: u16, total: i32) {
        debug_assert!(total > i32::MIN);
        self.len += 1;
        let i = self.len;
        self.items[i] = node;
        self.keys[i] = total;
        self.sift_up(i);
    }

    #[inline]
    pub fn pop(&mut self) -> Option<u16> {
        let len = self.len;
        if len == 0 {
            return None;
        }
        let top = self.items[1];
        let moving = self.items[len];
        let moving_key = self.keys[len];
        let new_len = len - 1;
        self.len = new_len;
        if new_len > 0 {
            // Sentinel at `new_len + 1` lets `sift_down` compare both children branchlessly.
            self.keys[new_len + 1] = i32::MAX;
            let mut i = 1usize;
            let half = new_len / 2;
            while i <= half {
                let mut c = 2 * i;
                c += usize::from(self.keys[c] > self.keys[c + 1]);
                if moving_key <= self.keys[c] {
                    break;
                }
                self.items[i] = self.items[c];
                self.keys[i] = self.keys[c];
                i = c;
            }
            self.items[i] = moving;
            self.keys[i] = moving_key;
        }
        Some(top)
    }

    /// Re-place `node` after its total decreased.
    #[inline]
    pub fn update(&mut self, node: u16, total: i32) {
        debug_assert!(total > i32::MIN);
        if let Some(i) = (1..=self.len).rev().find(|&i| self.items[i] == node) {
            self.keys[i] = total;
            self.sift_up(i);
        }
    }

    #[inline]
    fn sift_up(&mut self, mut i: usize) {
        let node = self.items[i];
        let t = self.keys[i];
        while self.keys[i / 2] >= t {
            self.items[i] = self.items[i / 2];
            self.keys[i] = self.keys[i / 2];
            i /= 2;
        }
        self.items[i] = node;
        self.keys[i] = t;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A literal model: a `Vec` with index 0 as the sentinel, swaps instead of hole moves.
    struct Model {
        v: Vec<u16>,
    }

    impl Model {
        fn push(&mut self, n: u16, t: &[i32]) {
            self.v.push(n);
            let mut i = self.v.len() - 1;
            while i > 1 && t[self.v[i / 2] as usize] >= t[self.v[i] as usize] {
                self.v.swap(i, i / 2);
                i /= 2;
            }
        }
        fn pop(&mut self, t: &[i32]) -> Option<u16> {
            if self.v.len() < 2 {
                return None;
            }
            let top = self.v[1];
            let last = self.v.pop().unwrap();
            if self.v.len() > 1 {
                self.v[1] = last;
                let size = self.v.len() - 1;
                let mut i = 1;
                while i <= size / 2 {
                    let mut c = 2 * i;
                    if c < size && t[self.v[c] as usize] > t[self.v[c + 1] as usize] {
                        c += 1;
                    }
                    if t[self.v[i] as usize] <= t[self.v[c] as usize] {
                        break;
                    }
                    self.v.swap(i, c);
                    i = c;
                }
            }
            Some(top)
        }
    }

    #[test]
    fn equal_totals_rise_above_parents() {
        let mut h = Heap::<8>::new();
        h.push(0, 5);
        h.push(1, 5);
        assert_eq!(h.entries(), &[1, 0]);
        h.push(2, 5);
        assert_eq!(h.entries(), &[2, 0, 1]);
        // Pop takes the latest equal one first; the left child wins a tie.
        assert_eq!(h.pop(), Some(2));
        assert_eq!(h.entries(), &[1, 0]);
    }

    proptest! {
        #[test]
        fn matches_literal_model(ops in prop::collection::vec((0u8..3, 0i32..20), 1..200)) {
            let mut totals: Vec<i32> = Vec::new();
            let mut h = Heap::<128>::new();
            let mut m = Model { v: vec![u16::MAX] };
            for (op, key) in ops {
                if op < 2 && h.len() < 127 {
                    let n = totals.len() as u16;
                    totals.push(key);
                    h.push(n, key);
                    m.push(n, &totals);
                } else {
                    prop_assert_eq!(h.pop(), m.pop(&totals));
                }
                prop_assert_eq!(h.entries(), &m.v[1..]);
            }
        }
    }
}
