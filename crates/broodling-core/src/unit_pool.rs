//! Unit slot allocation and tags (kernel spec 5.1 to 5.3).
//!
//! Which slot a new unit gets and what its tag is are both observable (tags appear in commands
//! and stored targets), so the free list is a real ordered list. It is a [`List`] over the same
//! link set the unit's main lists use: a unit is on exactly one of active, hidden, dying,
//! revealers or free. Callers therefore pass that link slice to the pool operations.
//!
//! The pool does not know about unit state. Rejecting a tag whose unit is dying or removed is
//! the caller's job; [`UnitPool::lookup`] only checks the tag's shape and use counter.

use crate::list::{Link, List, Slot};

#[cfg(test)]
mod tests;

/// Capacities up to this use an 11-bit slot field in tags; larger ones use 13 bits.
const LEGACY_CAPACITY: u32 = 1700;
const SHIFT_LEGACY: u32 = 11;
const SHIFT_EXTENDED: u32 = 13;
/// The use counter is 5 bits wide.
const COUNTER_MASK: u8 = 0x1F;

/// A unit tag: `(use_counter << shift) | (slot + 1)`. Never zero, so zero can mean "no unit".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UnitTag(u32);

impl UnitTag {
    /// The tag as the game stores it. At the larger capacity it needs more than 16 bits.
    pub const fn raw(self) -> u32 {
        self.0
    }

    /// A tag from a stored value, which may be stale or garbage; [`UnitPool::lookup`] checks it.
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
}

/// The unit slot pool: free list, unit count and per-slot use counters.
#[derive(Clone, Debug)]
pub struct UnitPool {
    free: List,
    count: u32,
    capacity: u32,
    shift: u32,
    counters: Box<[u8]>,
    /// The lowest slot other than 0 ever handed out or imported; the capacity for none
    /// ([`Self::written_from`]).
    low: u32,
}

impl UnitPool {
    /// A fresh pool of `capacity` slots. `links` must hold at least `capacity` links; the first
    /// `capacity` are reset and threaded onto the free list in the game's order: slot 0 first,
    /// then every further slot inserted after the head in index order, giving
    /// `0, N-1, N-2, ..., 1`. Every use counter starts at 0.
    pub fn new(capacity: u32, links: &mut [Link]) -> Self {
        let n = capacity as usize;
        assert!(
            links.len() >= n,
            "link slice smaller than the pool capacity"
        );
        let mut free = List::EMPTY;
        for index in 0..n {
            free.insert_second(links, Slot::new(index));
        }
        Self {
            free,
            count: 0,
            capacity,
            shift: if capacity <= LEGACY_CAPACITY {
                SHIFT_LEGACY
            } else {
                SHIFT_EXTENDED
            },
            counters: vec![0; n].into_boxed_slice(),
            low: capacity,
        }
    }

    /// A pool in a given state (state import): the free list over the caller's links, the
    /// unit count and every slot's use counter.
    pub fn from_parts(capacity: u32, free: List, count: u32, counters: Box<[u8]>) -> Self {
        Self {
            free,
            count,
            capacity,
            shift: if capacity <= LEGACY_CAPACITY {
                SHIFT_LEGACY
            } else {
                SHIFT_EXTENDED
            },
            counters,
            low: capacity,
        }
    }

    /// Record that an import wrote `slot`'s unit.
    pub(crate) fn note_written(&mut self, slot: Slot) {
        if slot.index() != 0 {
            self.low = self.low.min(slot.index() as u32);
        }
    }

    /// Slot 0 and every slot from this one up are the only unit records a game can have
    /// written; every other still holds a fresh pool's record.
    ///
    /// A unit slot is named only by the pool (the slot it hands out, or the free list's head,
    /// which a creation writes before it commits and leaves there if it fails), by a stored
    /// reference to a unit it handed out, by an import, or by a tag, and a tag naming a slot never
    /// handed out finds no sprite there and is refused (`unit_from_tag`,
    /// `unit_from_command_tag`). A fresh pool hands out slot 0 and then the last slot downward
    /// (`kernel.md` 5.1), so this is the lowest slot other than 0 handed out, or the head if
    /// lower.
    pub fn written_from(&self) -> usize {
        let head = self
            .free
            .head()
            .get()
            .map_or(usize::MAX, |s| match s.index() {
                0 => usize::MAX,
                i => i,
            });
        (self.low as usize).min(head)
    }

    /// Units currently allocated.
    pub const fn count(&self) -> u32 {
        self.count
    }

    /// Slots in the pool.
    pub const fn capacity(&self) -> u32 {
        self.capacity
    }

    /// The free list, in allocation order (head first).
    pub const fn free_list(&self) -> &List {
        &self.free
    }

    /// The slot the next allocation would take, or `None` if the unit count has reached the
    /// capacity. Looking does not change anything: a creation that fails after this point
    /// (collision box out of bounds, flingy or sprite initialization failing) simply does not
    /// call [`commit`](Self::commit), and the slot stays at the head of the free list.
    pub const fn peek_free(&self) -> Option<Slot> {
        if self.count >= self.capacity {
            None
        } else {
            self.free.head().get()
        }
    }

    /// Take `slot`, which must be the slot [`peek_free`](Self::peek_free) returned: unlink it
    /// from the free list, count it, and advance its use counter (initialization). Returns the
    /// unit's tag. The caller then links the slot onto its main list.
    pub fn commit(&mut self, links: &mut [Link], slot: Slot) -> UnitTag {
        debug_assert_eq!(
            self.peek_free(),
            Some(slot),
            "committed slot is not the head"
        );
        self.free.unlink(links, slot);
        self.count += 1;
        if slot.index() != 0 {
            self.low = self.low.min(slot.index() as u32);
        }
        let counter = &mut self.counters[slot.index()];
        *counter = counter.wrapping_add(1) & COUNTER_MASK;
        self.tag_of(slot)
    }

    /// [`peek_free`](Self::peek_free) then [`commit`](Self::commit).
    pub fn allocate(&mut self, links: &mut [Link]) -> Option<(Slot, UnitTag)> {
        let slot = self.peek_free()?;
        let tag = self.commit(links, slot);
        Some((slot, tag))
    }

    /// Return `slot` to the pool, inserted at the second position of the free list. It stays
    /// at the second position, so it is reused after exactly one other allocation.
    ///
    /// The slot must already be unlinked from its main list: the free list shares that link
    /// set. The use counter is untouched; it survives the free.
    pub fn release(&mut self, links: &mut [Link], slot: Slot) {
        debug_assert!(self.count > 0, "released a slot with no units allocated");
        self.free.insert_second(links, slot);
        self.count -= 1;
    }

    /// The slot's current use counter (0 to 31). 0 means no unit was ever created there.
    pub fn counter(&self, slot: Slot) -> u8 {
        self.counters[slot.index()]
    }

    /// The tag of the unit currently (or most recently) in `slot`.
    pub fn tag_of(&self, slot: Slot) -> UnitTag {
        UnitTag((u32::from(self.counters[slot.index()]) << self.shift) | (slot.index() as u32 + 1))
    }

    /// The slot a tag names, if the tag is well formed and its counter matches the slot's.
    ///
    /// Does not know whether the unit is dying or removed; the caller rejects those. A tag whose
    /// slot field is 0 or beyond the capacity, or that has bits above the counter, is rejected.
    pub fn lookup(&self, tag: UnitTag) -> Option<Slot> {
        let slot_field = tag.0 & ((1 << self.shift) - 1);
        let counter = tag.0 >> self.shift;
        let index = (slot_field as usize).checked_sub(1)?;
        if index >= self.counters.len() || counter != u32::from(self.counters[index]) {
            return None;
        }
        Some(Slot::new(index))
    }
}

impl crate::recopy::Recopy for UnitPool {
    fn recopy(&mut self, src: &Self) {
        let Self {
            free,
            count,
            capacity,
            shift,
            counters,
            low,
        } = self;
        free.clone_from(&src.free);
        count.clone_from(&src.count);
        capacity.clone_from(&src.capacity);
        shift.clone_from(&src.shift);
        counters.recopy(&src.counters);
        low.clone_from(&src.low);
    }
}
