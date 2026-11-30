//! Test support: a `Vec`-based model of a set of lists over one link set, and a `World` that
//! drives the real lists and the model together and compares them.

use super::{Link, List, Slot};

/// The obviously correct version: each list is a `Vec` of slot indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub lists: Vec<Vec<usize>>,
}

impl Model {
    pub fn location(&self, slot: usize) -> Option<(usize, usize)> {
        self.lists
            .iter()
            .enumerate()
            .find_map(|(l, v)| v.iter().position(|&s| s == slot).map(|p| (l, p)))
    }

    pub fn detach(&mut self, slot: usize) {
        if let Some((l, p)) = self.location(slot) {
            self.lists[l].remove(p);
        }
    }

    pub fn insert_second(&mut self, list: usize, slot: usize) {
        let v = &mut self.lists[list];
        let at = usize::from(!v.is_empty());
        v.insert(at, slot);
    }

    pub fn push_head(&mut self, list: usize, slot: usize) {
        self.lists[list].insert(0, slot);
    }

    /// The element after `slot` on its list, if it is on one and is not last.
    pub fn next_of(&self, slot: usize) -> Option<usize> {
        let (l, p) = self.location(slot)?;
        self.lists[l].get(p + 1).copied()
    }

    pub fn first_detached(&self, slots: usize) -> Option<usize> {
        (0..slots).find(|&s| self.location(s).is_none())
    }
}

/// Real lists, their link set, and the model they must agree with.
#[derive(Clone, Debug)]
pub struct World {
    pub links: Vec<Link>,
    pub lists: Vec<List>,
    pub model: Model,
}

impl World {
    /// `slots` unlinked slots and `lists` empty lists.
    pub fn new(slots: usize, lists: usize) -> Self {
        Self {
            links: vec![Link::UNLINKED; slots],
            lists: vec![List::EMPTY; lists],
            model: Model {
                lists: vec![Vec::new(); lists],
            },
        }
    }

    /// Lists with the given contents, in order, built with head pushes in reverse.
    pub fn with_lists(slots: usize, contents: &[&[usize]]) -> Self {
        let mut w = Self::new(slots, contents.len());
        for (l, items) in contents.iter().enumerate() {
            for &s in items.iter().rev() {
                w.push_head(l, s);
            }
        }
        w.check();
        w
    }

    pub fn slots(&self) -> usize {
        self.links.len()
    }

    pub fn detach(&mut self, slot: usize) {
        if let Some((l, _)) = self.model.location(slot) {
            self.lists[l].unlink(&mut self.links, Slot::new(slot));
            self.model.detach(slot);
        }
    }

    /// Insert `slot` into `list`, first detaching it from wherever it is.
    pub fn insert(&mut self, list: usize, slot: usize, at_head: bool) {
        self.detach(slot);
        if at_head {
            self.lists[list].push_head(&mut self.links, Slot::new(slot));
            self.model.push_head(list, slot);
        } else {
            self.lists[list].insert_second(&mut self.links, Slot::new(slot));
            self.model.insert_second(list, slot);
        }
    }

    pub fn push_head(&mut self, list: usize, slot: usize) {
        self.insert(list, slot, true);
    }

    pub fn insert_second(&mut self, list: usize, slot: usize) {
        self.insert(list, slot, false);
    }

    /// The real list's order as indices.
    pub fn real(&self, list: usize) -> Vec<usize> {
        self.lists[list]
            .iter(&self.links)
            .map(Slot::index)
            .collect()
    }

    /// Panics unless real and model agree on everything observable, including every link.
    pub fn check(&self) {
        for (l, list) in self.lists.iter().enumerate() {
            let expected = &self.model.lists[l];
            assert!(list.validate(&self.links), "list {l} fails validation");
            assert_eq!(&self.real(l), expected, "order of list {l}");
            assert_eq!(
                list.head().get().map(Slot::index),
                expected.first().copied()
            );
            assert_eq!(list.tail().get().map(Slot::index), expected.last().copied());
            assert_eq!(list.len(&self.links), expected.len());
            assert_eq!(list.is_empty(), expected.is_empty());
            for (p, &s) in expected.iter().enumerate() {
                let want = Link {
                    prev: p
                        .checked_sub(1)
                        .map_or(Slot::NONE, |i| Slot::new(expected[i])),
                    next: expected.get(p + 1).map_or(Slot::NONE, |&n| Slot::new(n)),
                };
                assert_eq!(self.links[s], want, "links of slot {s}");
            }
        }
        for s in 0..self.slots() {
            if self.model.location(s).is_none() {
                assert_eq!(self.links[s], Link::UNLINKED, "detached slot {s}");
            }
        }
    }
}
