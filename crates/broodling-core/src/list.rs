//! Index-linked lists (kernel spec 3.3 and 3.4).
//!
//! The links live in a caller-provided slice with one [`Link`] per slot. A [`List`] is only a
//! head and a tail, so one slice can carry several lists that never share a slot at the same
//! time (a unit is on exactly one of active, hidden, dying, revealers or free), and an object
//! can carry several independent link sets in several slices (the per-player list, the
//! invisible list, the pylon list).
//!
//! The mutating operations trust that a slot is on the list they are given. Debug builds check
//! the list's structure and that membership on every call; release builds do not look.
//!
//! Walking a list while it changes is done with [`ChooseBefore`] and [`ChooseAfter`], which
//! name the two disciplines of spec 3.3.

mod walk;

#[cfg(test)]
mod model;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod walk_tests;

pub use walk::{ChooseAfter, ChooseBefore};

/// A slot index in a pool, or [`Slot::NONE`]. Two bytes; the largest pool is 3400 slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Slot(u16);

impl Slot {
    /// The explicit "no slot" value.
    pub const NONE: Self = Self(u16::MAX);

    /// Slot for `index`. Panics if `index` does not fit (indices below 65535 do).
    pub const fn new(index: usize) -> Self {
        assert!(index < u16::MAX as usize, "slot index out of range");
        Self(index as u16)
    }

    /// The index of a real slot. Must not be called on [`Slot::NONE`].
    pub const fn index(self) -> usize {
        debug_assert!(self.is_some(), "NONE has no index");
        self.0 as usize
    }

    /// True for [`Slot::NONE`].
    pub const fn is_none(self) -> bool {
        self.0 == u16::MAX
    }

    /// True for any real slot.
    pub const fn is_some(self) -> bool {
        self.0 != u16::MAX
    }

    /// `Some(self)` for a real slot, `None` for [`Slot::NONE`].
    pub const fn get(self) -> Option<Self> {
        if self.is_some() { Some(self) } else { None }
    }
}

impl Default for Slot {
    fn default() -> Self {
        Self::NONE
    }
}

/// One slot's place in a list: the neighbours on either side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub prev: Slot,
    pub next: Slot,
}

impl Link {
    /// A slot on no list.
    pub const UNLINKED: Self = Self {
        prev: Slot::NONE,
        next: Slot::NONE,
    };
}

impl Default for Link {
    fn default() -> Self {
        Self::UNLINKED
    }
}

/// Read a slot's next element ([`Slot::NONE`] at the end of a list).
pub const fn next_of(links: &[Link], slot: Slot) -> Slot {
    links[slot.index()].next
}

/// A list: its first and last slot. The elements' order is held in the links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct List {
    head: Slot,
    tail: Slot,
}

impl List {
    /// The empty list.
    pub const EMPTY: Self = Self {
        head: Slot::NONE,
        tail: Slot::NONE,
    };

    /// A list of `slots` in order, written into `links` (state import). Every slot must be off
    /// every other list of this link set.
    pub fn from_slots(links: &mut [Link], slots: &[Slot]) -> Self {
        for (i, &s) in slots.iter().enumerate() {
            links[s.index()] = Link {
                prev: if i == 0 { Slot::NONE } else { slots[i - 1] },
                next: slots.get(i + 1).copied().unwrap_or(Slot::NONE),
            };
        }
        Self {
            head: slots.first().copied().unwrap_or(Slot::NONE),
            tail: slots.last().copied().unwrap_or(Slot::NONE),
        }
    }

    /// The first slot, or [`Slot::NONE`].
    pub const fn head(&self) -> Slot {
        self.head
    }

    /// The last slot, or [`Slot::NONE`].
    pub const fn tail(&self) -> Slot {
        self.tail
    }

    /// True if nothing is on the list.
    pub const fn is_empty(&self) -> bool {
        self.head.is_none()
    }

    /// Insert `slot` at the second position ("insert after the head", spec 3.4). Into an empty
    /// list it becomes the head. The tail changes only if the list had one element.
    ///
    /// `slot` must be on no list of this link set.
    pub fn insert_second(&mut self, links: &mut [Link], slot: Slot) {
        debug_assert!(self.validate(links), "list is inconsistent");
        debug_assert!(slot.is_some());
        let head = self.head;
        if head.is_none() {
            links[slot.index()] = Link::UNLINKED;
            self.head = slot;
            self.tail = slot;
            return;
        }
        let after = links[head.index()].next;
        links[slot.index()] = Link {
            prev: head,
            next: after,
        };
        links[head.index()].next = slot;
        if after.is_some() {
            links[after.index()].prev = slot;
        } else {
            self.tail = slot;
        }
    }

    /// Insert `slot` at the head. `slot` must be on no list of this link set.
    pub fn push_head(&mut self, links: &mut [Link], slot: Slot) {
        debug_assert!(self.validate(links), "list is inconsistent");
        debug_assert!(slot.is_some());
        let old = self.head;
        links[slot.index()] = Link {
            prev: Slot::NONE,
            next: old,
        };
        if old.is_some() {
            links[old.index()].prev = slot;
        } else {
            self.tail = slot;
        }
        self.head = slot;
    }

    /// Insert `slot` directly before `anchor`, which must be on this list. `slot` must be on no
    /// list of this link set.
    pub fn insert_before(&mut self, links: &mut [Link], anchor: Slot, slot: Slot) {
        debug_assert!(self.validate(links), "list is inconsistent");
        debug_assert!(
            self.iter(links).any(|s| s == anchor),
            "anchor not on the list"
        );
        let prev = links[anchor.index()].prev;
        links[slot.index()] = Link { prev, next: anchor };
        links[anchor.index()].prev = slot;
        if prev.is_some() {
            links[prev.index()].next = slot;
        } else {
            self.head = slot;
        }
    }

    /// Insert `slot` directly after `anchor`, which must be on this list. `slot` must be on no
    /// list of this link set.
    pub fn insert_after(&mut self, links: &mut [Link], anchor: Slot, slot: Slot) {
        debug_assert!(self.validate(links), "list is inconsistent");
        debug_assert!(
            self.iter(links).any(|s| s == anchor),
            "anchor not on the list"
        );
        let next = links[anchor.index()].next;
        links[slot.index()] = Link { prev: anchor, next };
        links[anchor.index()].next = slot;
        if next.is_some() {
            links[next.index()].prev = slot;
        } else {
            self.tail = slot;
        }
    }

    /// Unlink `slot` in place; its neighbours join up. The slot's own links are reset to
    /// [`Link::UNLINKED`], so a [`ChooseAfter`] walk whose current element removed itself ends.
    ///
    /// `slot` must be on this list.
    pub fn unlink(&mut self, links: &mut [Link], slot: Slot) {
        debug_assert!(self.validate(links), "list is inconsistent");
        debug_assert!(
            self.iter(links).any(|s| s == slot),
            "unlinking a slot that is not on the list"
        );
        let Link { prev, next } = links[slot.index()];
        if prev.is_some() {
            links[prev.index()].next = next;
        } else {
            self.head = next;
        }
        if next.is_some() {
            links[next.index()].prev = prev;
        } else {
            self.tail = prev;
        }
        links[slot.index()] = Link::UNLINKED;
    }

    /// Remove and return the head, if any.
    pub fn pop_head(&mut self, links: &mut [Link]) -> Option<Slot> {
        let head = self.head.get()?;
        self.unlink(links, head);
        Some(head)
    }

    /// Read-only iteration from the head. The list cannot change while it is borrowed; use
    /// [`ChooseBefore`] or [`ChooseAfter`] for a walk whose body mutates lists.
    pub fn iter<'a>(&self, links: &'a [Link]) -> impl Iterator<Item = Slot> + use<'a> {
        let mut cur = self.head;
        core::iter::from_fn(move || {
            let slot = cur.get()?;
            cur = links[slot.index()].next;
            Some(slot)
        })
    }

    /// Number of elements. Walks the list.
    pub fn len(&self, links: &[Link]) -> usize {
        self.iter(links).count()
    }

    /// Check the list's structure: the head has no previous, the tail no next, every `prev` is
    /// the element just visited, and the walk ends at the tail without exceeding the link
    /// slice. Costs a walk, so it is only called from `debug_assert!`s and tests.
    pub fn validate(&self, links: &[Link]) -> bool {
        if self.head.is_none() || self.tail.is_none() {
            return self.head.is_none() && self.tail.is_none();
        }
        let mut prev = Slot::NONE;
        let mut cur = self.head;
        for _ in 0..=links.len() {
            let Some(slot) = cur.get() else {
                return prev == self.tail;
            };
            let Some(link) = links.get(slot.index()) else {
                return false;
            };
            if link.prev != prev {
                return false;
            }
            prev = slot;
            cur = link.next;
        }
        false
    }
}

impl Default for List {
    fn default() -> Self {
        Self::EMPTY
    }
}
