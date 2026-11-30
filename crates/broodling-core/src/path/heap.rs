//! The 1-based binary min-heap both searches use (spec 1.4, 1.6.1), read from the binary's sift
//! loops. It holds node indices; the keys (`total`, signed 32-bit) live in the caller's nodes.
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
    /// `items[1..=len]`; `items[0]` unused.
    items: [u16; N],
    len: usize,
}

impl<const N: usize> Heap<N> {
    /// A heap of at most `N - 1` entries.
    pub fn new() -> Self {
        Self {
            items: [0; N],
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

    pub fn push(&mut self, node: u16, total: &impl Fn(u16) -> i32) {
        self.len += 1;
        self.items[self.len] = node;
        self.sift_up(self.len, total);
    }

    pub fn pop(&mut self, total: &impl Fn(u16) -> i32) -> Option<u16> {
        if self.len == 0 {
            return None;
        }
        let top = self.items[1];
        let moving = self.items[self.len];
        self.len -= 1;
        if self.len > 0 {
            self.items[1] = moving;
            self.sift_down(1, total);
        }
        Some(top)
    }

    /// Re-place `node` after its total decreased.
    pub fn update(&mut self, node: u16, total: &impl Fn(u16) -> i32) {
        if let Some(i) = (1..=self.len).rev().find(|&i| self.items[i] == node) {
            self.sift_up(i, total);
        }
    }

    fn sift_up(&mut self, mut i: usize, total: &impl Fn(u16) -> i32) {
        let node = self.items[i];
        let t = total(node);
        while i > 1 && total(self.items[i / 2]) >= t {
            self.items[i] = self.items[i / 2];
            i /= 2;
        }
        self.items[i] = node;
    }

    fn sift_down(&mut self, mut i: usize, total: &impl Fn(u16) -> i32) {
        let node = self.items[i];
        let t = total(node);
        while i <= self.len / 2 {
            let mut c = 2 * i;
            if c < self.len && total(self.items[c]) > total(self.items[c + 1]) {
                c += 1;
            }
            if t <= total(self.items[c]) {
                break;
            }
            self.items[i] = self.items[c];
            i = c;
        }
        self.items[i] = node;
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
        let t = [5, 5, 5];
        let f = |n: u16| t[n as usize];
        let mut h = Heap::<8>::new();
        h.push(0, &f);
        h.push(1, &f);
        assert_eq!(h.entries(), &[1, 0]);
        h.push(2, &f);
        assert_eq!(h.entries(), &[2, 0, 1]);
        // Pop takes the latest equal one first; the left child wins a tie.
        assert_eq!(h.pop(&f), Some(2));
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
                    let t = totals.clone();
                    h.push(n, &|n| t[n as usize]);
                    m.push(n, &t);
                } else {
                    let t = totals.clone();
                    prop_assert_eq!(h.pop(&|n| t[n as usize]), m.pop(&t));
                }
                prop_assert_eq!(h.entries(), &m.v[1..]);
            }
        }
    }
}
