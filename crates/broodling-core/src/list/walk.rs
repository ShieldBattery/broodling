//! The two walk disciplines of kernel spec 3.3.
//!
//! Both are plain cursors that hold no borrow: each call to `advance` takes the link slice
//! only for the duration of the call, so the loop body is free to mutate any list, including
//! moving the current element or the already-chosen next element to another list.
//!
//! ```
//! use broodling_core::list::{ChooseBefore, Link, List, Slot};
//!
//! let mut links = [Link::UNLINKED; 3];
//! let mut list = List::EMPTY;
//! for i in (0..3).rev() {
//!     list.push_head(&mut links, Slot::new(i));
//! }
//! let mut seen = vec![];
//! let mut walk = ChooseBefore::new(&list);
//! while let Some(slot) = walk.advance(&links) {
//!     // The successor was read before this body; unlinking `slot` here is safe.
//!     list.unlink(&mut links, slot);
//!     seen.push(slot.index());
//! }
//! assert_eq!(seen, [0, 1, 2]);
//! ```

use super::{Link, List, Slot};

/// A walk that chooses the next element **before** running the body.
///
/// `advance` returns the current element and reads its successor right then, before the caller
/// runs the body. So the walk is unaffected by the current element being removed, and if the
/// body moves the chosen next element to another list, the walk continues along that other
/// list.
#[derive(Clone, Copy, Debug)]
pub struct ChooseBefore {
    pending: Slot,
}

impl ChooseBefore {
    /// Start at the head of `list`, as it is now.
    pub const fn new(list: &List) -> Self {
        Self::starting_at(list.head())
    }

    /// Start at `first` ([`Slot::NONE`] gives an empty walk).
    pub const fn starting_at(first: Slot) -> Self {
        Self { pending: first }
    }

    /// The next element to visit, with its successor already chosen.
    pub fn advance(&mut self, links: &[Link]) -> Option<Slot> {
        let current = self.pending.get()?;
        self.pending = links[current.index()].next;
        Some(current)
    }
}

/// A walk that chooses the next element **after** the body has run.
///
/// `advance` returns the first element on its first call. On later calls it reads the previous
/// element's link as it is *then*, after that element's body ran. So an element that moved
/// itself to another list drags the walk along with it, and one that was unlinked (its links
/// reset) ends the walk. An element inserted at the second position is visited only when the
/// walk is still at the head.
#[derive(Clone, Copy, Debug)]
pub struct ChooseAfter {
    state: AfterState,
}

#[derive(Clone, Copy, Debug)]
enum AfterState {
    /// Nothing returned yet; this is the first element.
    Start(Slot),
    /// The element whose body has just run (or is running).
    Visited(Slot),
    Done,
}

impl ChooseAfter {
    /// Start at the head of `list`, as it is now.
    pub const fn new(list: &List) -> Self {
        Self::starting_at(list.head())
    }

    /// Start at `first` ([`Slot::NONE`] gives an empty walk).
    pub const fn starting_at(first: Slot) -> Self {
        Self {
            state: AfterState::Start(first),
        }
    }

    /// The next element to visit, chosen now from the previous element's current link.
    pub fn advance(&mut self, links: &[Link]) -> Option<Slot> {
        let next = match self.state {
            AfterState::Start(first) => first,
            AfterState::Visited(prev) => links[prev.index()].next,
            AfterState::Done => Slot::NONE,
        };
        self.state = match next.get() {
            Some(slot) => AfterState::Visited(slot),
            None => AfterState::Done,
        };
        next.get()
    }
}
