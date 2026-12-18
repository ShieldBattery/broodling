//! The short search's lookup of a node by its point (spec 1.6.1: "an existing node with the same
//! point, creation order, first match", the scan starting at node 1).
//!
//! A node is created only when no node after the root has its point, so those nodes' points are
//! distinct and the first match is the only one: a hash of point to node answers the scan. The
//! root is never entered. Entries are stamped with the search they belong to, so starting a search
//! clears nothing.

#[cfg(test)]
use crate::geom::Point;
use crate::list::Slot;

/// Slots: a power of two, at least twice the 250 nodes a search can make.
const SLOTS: usize = 512;

#[derive(Clone, Copy, Debug, Default)]
struct Entry {
    key: u32,
    /// The search the entry belongs to; 0 is never a live search.
    stamp: u16,
    node: u16,
}

const _: () = assert!(size_of::<Entry>() == 8);

#[derive(Clone, Debug)]
pub(super) struct NodeIndex {
    slots: [Entry; SLOTS],
    stamp: u16,
}

/// A point as one word.
#[cfg(test)]
#[inline(always)]
fn key(p: Point) -> u32 {
    u32::from(p.x as u16) | u32::from(p.y as u16) << 16
}

#[inline(always)]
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
    #[inline]
    pub fn clear(&mut self) {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.slots = [Entry::default(); SLOTS];
            self.stamp = 1;
        }
    }

    /// Look up packed point key `k`, returning `Ok(node)` if present or `Err(slot)` naming the
    /// empty slot where `k` can be written directly via [`Self::put_key`] without re-probing.
    #[inline]
    pub fn probe_key(&self, k: u32) -> Result<u16, usize> {
        let stamp = self.stamp;
        let mut i = home(k);
        loop {
            let s = self.slots[i];
            if s.stamp != stamp {
                return Err(i);
            }
            if s.key == k {
                return Ok(s.node);
            }
            i = (i + 1) & (SLOTS - 1);
        }
    }

    /// Write `node` at packed point key `k` into the empty `slot` returned by [`Self::probe_key`].
    #[inline]
    pub fn put_key(&mut self, slot: usize, k: u32, node: u16) {
        let slot = slot & (SLOTS - 1);
        debug_assert_ne!(self.slots[slot].stamp, self.stamp);
        self.slots[slot] = Entry {
            key: k,
            stamp: self.stamp,
            node,
        };
    }

    /// The node at `p`, if one was entered since the last clear.
    #[cfg(test)]
    pub fn get(&self, p: Point) -> Option<u16> {
        self.probe_key(key(p)).ok()
    }

    /// Enter `node` at `p`, which no entered node has.
    #[cfg(test)]
    pub fn insert(&mut self, p: Point, node: u16) {
        let k = key(p);
        let slot = self.probe_key(k).expect_err("duplicate key in NodeIndex");
        self.put_key(slot, k, node);
    }
}

/// Slots in [`BlockCache`]: power of two, 1 KiB total so it stays L1-resident.
const BLOCK_SLOTS: usize = 256;

/// Per-search stamped direct-mapped cache of `units.blocks_pathing(slot)`: avoids repeated
/// `Unit`/`Sprite` cache misses when multi-expansion short searches query the same nearby units.
#[derive(Clone, Debug)]
pub(super) struct BlockCache {
    /// Each `u32` packs `(blocks << 31) | (stamp << 16) | slot_index`.
    entries: [u32; BLOCK_SLOTS],
    /// Live search stamp in `1..=0x7fff`; `0` is never live.
    stamp: u16,
}

impl BlockCache {
    pub fn new() -> Self {
        Self {
            entries: [0; BLOCK_SLOTS],
            stamp: 0,
        }
    }

    /// Forget every cached result.
    #[inline]
    pub fn clear(&mut self) {
        self.stamp = self.stamp.wrapping_add(1) & 0x7fff;
        if self.stamp == 0 {
            self.entries = [0; BLOCK_SLOTS];
            self.stamp = 1;
        }
    }

    /// Return the cached `blocks_pathing` answer for `slot`, evaluating and storing it on a miss.
    #[inline(always)]
    pub fn get_or_eval(&mut self, slot: Slot, eval: impl FnOnce() -> bool) -> bool {
        let raw = slot.index();
        let idx = raw & (BLOCK_SLOTS - 1);
        let tag = (u32::from(self.stamp) << 16) | u32::from(raw as u16);
        let entry = self.entries[idx];
        if (entry & 0x7fff_ffff) == tag {
            let res = (entry >> 31) != 0;
            debug_assert_eq!(res, eval());
            res
        } else {
            let res = eval();
            self.entries[idx] = tag | (u32::from(res) << 31);
            res
        }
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
        index.stamp = u16::MAX;
        index.slots[home(key(Point::new(5, 5)))].stamp = 1;
        index.clear();
        assert_eq!(index.stamp, 1);
        assert_eq!(index.get(Point::new(1, 2)), None);
        assert_eq!(index.get(Point::new(5, 5)), None);
    }
}
