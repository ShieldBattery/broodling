//! Receding creep's bookkeeping (creep.md 2.2): the dcreep entries, the nine lists that hold them
//! by creep-neighbour count, and the recede and retry timers.
//!
//! What leaks into the game is each list's order and size, the free count and the two timers;
//! which pool entry holds a tile and the game's lookup buckets never do. So an entry is found by
//! its tile with a scan of the pool instead of the game's hash buckets: a lookup is needed only
//! for a receding tile's neighbours when a tile changes, and the pool is small.

use crate::list::{Link, List, Slot};

/// Entries in the pool (`dcreep_state_pool`).
pub const ENTRIES: usize = 1024;
/// The lists, one per creep-neighbour count 0 to 8.
pub const LISTS: usize = 9;
/// The neighbour count a free entry holds.
const FREE: u8 = 9;

/// The recede step's wait, by the free count before the step `>> 7` (table (unnamed)).
const RECEDE_WAIT: [i32; 9] = [1, 3, 5, 6, 7, 8, 9, 9, 9];

/// One entry: its tile and its creep-neighbour count ([`FREE`] when free).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Entry {
    x: u8,
    y: u8,
    count: u8,
}

/// The receding creep of a game (creep.md 2.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecedingCreep {
    /// Each pool entry's tile and creep-neighbour count; [`ENTRIES`] long.
    entries: Box<[Entry]>,
    /// One link per entry, shared by the nine lists and the free list.
    links: Box<[Link]>,
    /// The receding tiles by their count of creep neighbours, each newest first
    /// (`dcreep_list_begin[0..9]`).
    lists: [List; LISTS],
    /// The free entries (`dcreep_list_begin[9]`); their order is never observable.
    free: List,
    /// The length of each list (`dcreep_list_size[0..9]`).
    sizes: [u16; LISTS],
    /// Free entries (`dcreep_list_size[9]`).
    free_count: u16,
    /// Object steps until the next recede step looks at the lists (`dcreep_next_update`).
    pub recede_timer: i32,
    /// Frames until a dying building held for creep retries its registration
    /// (`dcreep_unit_next_update`, creep.md 4.4).
    pub retry_timer: i32,
}

impl Default for RecedingCreep {
    /// The state `init_terrain` leaves: everything free, both timers 0.
    fn default() -> Self {
        let mut links = vec![Link::UNLINKED; ENTRIES].into_boxed_slice();
        let mut free = List::EMPTY;
        for i in 0..ENTRIES {
            free.push_head(&mut links, Slot::new(i));
        }
        Self {
            entries: vec![
                Entry {
                    x: 0,
                    y: 0,
                    count: FREE
                };
                ENTRIES
            ]
            .into_boxed_slice(),
            links,
            lists: [List::EMPTY; LISTS],
            free,
            sizes: [0; LISTS],
            free_count: ENTRIES as u16,
            recede_timer: 0,
            retry_timer: 0,
        }
    }
}

impl RecedingCreep {
    /// The state with these lists, each from the head, and timers (state import). Entries are
    /// taken in pool order; which entry holds a tile is not observable. False beyond the pool.
    pub fn from_lists(
        lists: &[Vec<(u8, u8)>; LISTS],
        recede_timer: i32,
        retry_timer: i32,
    ) -> Option<Self> {
        let mut r = Self {
            recede_timer,
            retry_timer,
            ..Self::default()
        };
        for (n, list) in lists.iter().enumerate() {
            // Pushed at the head, so the last first.
            for &(x, y) in list.iter().rev() {
                if !r.register(x, y, n as u8) {
                    return None;
                }
            }
        }
        Some(r)
    }

    /// The free count.
    pub const fn free_count(&self) -> u16 {
        self.free_count
    }

    /// The tiles of list `n` (creep-neighbour count `n`), from the head.
    pub fn list(&self, n: usize) -> impl Iterator<Item = (u8, u8)> + '_ {
        self.lists[n]
            .iter(&self.links)
            .map(|e| (self.entries[e.index()].x, self.entries[e.index()].y))
    }

    /// The length of each list.
    pub const fn sizes(&self) -> [u16; LISTS] {
        self.sizes
    }

    /// The entry holding tile `(x, y)`, if any.
    pub(super) fn find(&self, x: u8, y: u8) -> Option<Slot> {
        self.entries
            .iter()
            .position(|e| e.count != FREE && (e.x, e.y) == (x, y))
            .map(Slot::new)
    }

    /// `register_dcreep_entry`'s bookkeeping: the free head takes the tile and goes to the head
    /// of its count's list. False with no free entry.
    pub(super) fn register(&mut self, x: u8, y: u8, count: u8) -> bool {
        let Some(e) = self.free.pop_head(&mut self.links) else {
            return false;
        };
        self.free_count -= 1;
        self.entries[e.index()] = Entry { x, y, count };
        self.push(e, count);
        true
    }

    fn push(&mut self, e: Slot, count: u8) {
        self.lists[usize::from(count)].push_head(&mut self.links, e);
        self.sizes[usize::from(count)] += 1;
    }

    fn unlink(&mut self, e: Slot) {
        let count = self.entries[e.index()].count;
        self.lists[usize::from(count)].unlink(&mut self.links, e);
        self.sizes[usize::from(count)] -= 1;
    }

    /// A tile change recounted a receding neighbour: a new count moves its entry to the head of
    /// that count's list (creep.md 3.1 step 5).
    pub(super) fn refile(&mut self, e: Slot, count: u8) {
        if self.entries[e.index()].count == count {
            return;
        }
        self.unlink(e);
        self.entries[e.index()].count = count;
        self.push(e, count);
    }

    /// The entry leaves its list and goes back to the free head.
    pub(super) fn release(&mut self, e: Slot) {
        self.unlink(e);
        self.entries[e.index()].count = FREE;
        self.free_count += 1;
        self.free.push_head(&mut self.links, e);
    }

    /// The recede step's timer (creep.md 3.4 steps 1 and 2): true when this step goes on to
    /// look at the lists.
    pub(super) fn tick(&mut self) -> bool {
        if self.recede_timer != 0 {
            self.recede_timer -= 1;
            return false;
        }
        self.recede_timer = RECEDE_WAIT[usize::from(self.free_count >> 7)];
        true
    }

    /// The lowest non-empty list and its size.
    pub(super) fn lowest(&self) -> Option<(usize, u16)> {
        (0..LISTS)
            .find(|&n| self.sizes[n] != 0)
            .map(|n| (n, self.sizes[n]))
    }

    /// The entry `i` steps from the head of list `n`, and its tile.
    pub(super) fn nth(&self, n: usize, i: usize) -> Option<(Slot, u8, u8)> {
        let e = self.lists[n].iter(&self.links).nth(i)?;
        let t = self.entries[e.index()];
        Some((e, t.x, t.y))
    }
}

impl crate::recopy::Recopy for RecedingCreep {
    fn recopy(&mut self, src: &Self) {
        let Self {
            entries,
            links,
            lists,
            free,
            sizes,
            free_count,
            recede_timer,
            retry_timer,
        } = self;
        entries.recopy(&src.entries);
        links.recopy(&src.links);
        lists.clone_from(&src.lists);
        free.clone_from(&src.free);
        sizes.clone_from(&src.sizes);
        free_count.clone_from(&src.free_count);
        recede_timer.clone_from(&src.recede_timer);
        retry_timer.clone_from(&src.retry_timer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_newest_first_and_refile_to_the_head() {
        let mut r = RecedingCreep::default();
        assert!(r.register(1, 1, 3));
        assert!(r.register(2, 1, 3));
        assert!(r.register(3, 1, 5));
        assert_eq!(r.list(3).collect::<Vec<_>>(), [(2, 1), (1, 1)]);
        assert_eq!(r.free_count(), 1021);
        let e = r.find(1, 1).unwrap();
        r.refile(e, 5);
        assert_eq!(r.list(5).collect::<Vec<_>>(), [(1, 1), (3, 1)]);
        assert_eq!(r.sizes()[3], 1);
        assert_eq!(r.lowest(), Some((3, 1)));
        r.release(r.find(2, 1).unwrap());
        assert_eq!(r.lowest(), Some((5, 2)));
        assert_eq!(r.free_count(), 1022);
        assert_eq!(r.find(2, 1), None);
    }

    #[test]
    fn the_timer_cycles_by_the_free_count() {
        let mut r = RecedingCreep::default();
        assert!(r.tick());
        assert_eq!(r.recede_timer, 9, "all free");
        for _ in 0..9 {
            assert!(!r.tick());
        }
        assert!(r.tick(), "period 10");
    }

    #[test]
    fn a_full_pool_refuses() {
        let mut r = RecedingCreep::default();
        for i in 0..ENTRIES {
            assert!(r.register((i % 256) as u8, (i / 256) as u8, 0));
        }
        assert!(!r.register(0, 9, 0));
        assert_eq!(r.free_count(), 0);
    }
}
