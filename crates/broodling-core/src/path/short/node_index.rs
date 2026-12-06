//! The short search's lookup of a node by its point (spec 1.6.1: "an existing node with the same
//! point, creation order, first match", the scan starting at node 1).
//!
//! A node is created only when no node after the root has its point, so those nodes' points are
//! distinct and the first match is the only one: a hash of point to node answers the scan. The
//! root is never entered. Entries are stamped with the search they belong to, so starting a search
//! clears nothing.

use crate::geom::Point;

/// Slots: a power of two, at least twice the 250 nodes a search can make.
const SLOTS: usize = 512;

#[derive(Clone, Copy, Debug, Default)]
struct Entry {
    /// The search the entry belongs to; 0 is never a live search.
    stamp: u32,
    key: u32,
    node: u16,
}

#[derive(Clone, Debug)]
pub(super) struct NodeIndex {
    slots: [Entry; SLOTS],
    stamp: u32,
}

/// A point as one word.
fn key(p: Point) -> u32 {
    u32::from(p.x as u16) | u32::from(p.y as u16) << 16
}

fn home(key: u32) -> usize {
    (key.wrapping_mul(0x9e37_79b1) >> (32 - SLOTS.trailing_zeros())) as usize
}

impl NodeIndex {
    pub fn new() -> Self {
        Self {
            slots: [Entry::default(); SLOTS],
            stamp: 0,
        }
    }

    /// Forget every entry.
    pub fn clear(&mut self) {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.slots = [Entry::default(); SLOTS];
            self.stamp = 1;
        }
    }

    /// The node at `p`, if one was entered since the last clear.
    pub fn get(&self, p: Point) -> Option<u16> {
        let k = key(p);
        let mut i = home(k);
        loop {
            let s = &self.slots[i];
            if s.stamp != self.stamp {
                return None;
            }
            if s.key == k {
                return Some(s.node);
            }
            i = (i + 1) % SLOTS;
        }
    }

    /// Enter `node` at `p`, which no entered node has.
    pub fn insert(&mut self, p: Point, node: u16) {
        let k = key(p);
        let mut i = home(k);
        while self.slots[i].stamp == self.stamp {
            debug_assert_ne!(self.slots[i].key, k);
            i = (i + 1) % SLOTS;
        }
        self.slots[i] = Entry {
            stamp: self.stamp,
            key: k,
            node,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Against a scan of the entered points, over several searches of up to 250 nodes on
        /// a small grid so points repeat across searches.
        #[test]
        fn matches_a_scan(searches in prop::collection::vec(
            prop::collection::vec((0i16..40, 0i16..40), 0..300), 1..6)
        ) {
            let mut index = NodeIndex::new();
            for points in searches {
                index.clear();
                let mut nodes: Vec<Point> = Vec::new();
                for (x, y) in points {
                    let p = Point::new(x * 7 - 3, y * 5);
                    let scan = nodes.iter().position(|&q| q == p).map(|i| i as u16);
                    prop_assert_eq!(index.get(p), scan);
                    if scan.is_none() && nodes.len() < 250 {
                        index.insert(p, nodes.len() as u16);
                        nodes.push(p);
                    }
                }
            }
        }
    }

    #[test]
    fn a_wrapped_stamp_clears_the_table() {
        let mut index = NodeIndex::new();
        index.clear();
        index.insert(Point::new(1, 2), 7);
        index.stamp = u32::MAX;
        index.slots[home(key(Point::new(5, 5)))].stamp = 1;
        index.clear();
        assert_eq!(index.stamp, 1);
        assert_eq!(index.get(Point::new(1, 2)), None);
        assert_eq!(index.get(Point::new(5, 5)), None);
    }
}
