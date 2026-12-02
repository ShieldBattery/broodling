//! The AI's fixed pools (`computer-ai.md` 2.1): records in a fixed array, each live record on
//! one doubly linked list whose head its owner keeps, and the free records on a LIFO free list.
//!
//! The game's pools are exactly this, and two things about them leak into behaviour: every
//! list is walked from its head and every insert is at the head, so a list runs newest first;
//! and a freed record is handed out again first. Slot indices are the game's own (its free
//! lists start in index order), which keeps a dump's records and the engine's slot for slot.

/// The end of a list, and the link of a record on none.
pub const NONE: u16 = u16::MAX;

/// A pool of `T` with intrusive index links.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pool<T> {
    pub rec: Box<[T]>,
    pub next: Box<[u16]>,
    pub prev: Box<[u16]>,
    /// The first free record, or [`NONE`].
    pub free: u16,
}

impl<T: Clone + Default> Pool<T> {
    /// `len` default records, all free, handed out in index order.
    pub fn new(len: usize) -> Self {
        let mut next: Box<[u16]> = (1..=len as u16).collect();
        if let Some(last) = next.last_mut() {
            *last = NONE;
        }
        let prev = (0..len as u16).map(|i| i.wrapping_sub(1)).collect();
        Self {
            rec: vec![T::default(); len].into_boxed_slice(),
            next,
            prev,
            free: if len == 0 { NONE } else { 0 },
        }
    }

    /// Takes the free head and puts it at the head of the list `head`; `None` when the pool is
    /// full. The record keeps whatever its last use left in it.
    pub fn alloc_front(&mut self, head: &mut u16) -> Option<u16> {
        let i = self.free;
        if i == NONE {
            return None;
        }
        self.free = self.next[usize::from(i)];
        if self.free != NONE {
            self.prev[usize::from(self.free)] = NONE;
        }
        self.push_front(head, i);
        Some(i)
    }

    /// Links `i` at the head of `head`.
    pub fn push_front(&mut self, head: &mut u16, i: u16) {
        self.prev[usize::from(i)] = NONE;
        self.next[usize::from(i)] = *head;
        if *head != NONE {
            self.prev[usize::from(*head)] = i;
        }
        *head = i;
    }

    /// Takes `i` off the list `head`.
    pub fn unlink(&mut self, head: &mut u16, i: u16) {
        let (n, p) = (self.next[usize::from(i)], self.prev[usize::from(i)]);
        if p == NONE {
            *head = n;
        } else {
            self.next[usize::from(p)] = n;
        }
        if n != NONE {
            self.prev[usize::from(n)] = p;
        }
    }

    /// Takes `i` off `head` and returns it to the head of the free list.
    pub fn release(&mut self, head: &mut u16, i: u16) {
        self.unlink(head, i);
        let mut free = self.free;
        self.push_front(&mut free, i);
        self.free = free;
    }

    /// The records of a list, from its head.
    pub fn iter(&self, head: u16) -> ListIter<'_> {
        ListIter {
            next: &self.next,
            cur: head,
        }
    }

    /// The free list, from its head.
    pub fn free_list(&self) -> ListIter<'_> {
        self.iter(self.free)
    }

    /// Rebuilds the links from lists given in order, and the free list from `free`
    /// ([`crate::import`]). Records not on any list are left as they are.
    pub fn relink<'a>(&mut self, lists: impl IntoIterator<Item = &'a [u16]>, free: &[u16]) {
        let mut link = |order: &[u16]| {
            for (k, &i) in order.iter().enumerate() {
                let i = usize::from(i);
                self.prev[i] = if k == 0 { NONE } else { order[k - 1] };
                self.next[i] = order.get(k + 1).copied().unwrap_or(NONE);
            }
        };
        for l in lists {
            link(l);
        }
        link(free);
        self.free = free.first().copied().unwrap_or(NONE);
    }
}

/// Walks a list by its `next` links.
pub struct ListIter<'a> {
    next: &'a [u16],
    cur: u16,
}

impl Iterator for ListIter<'_> {
    type Item = u16;

    fn next(&mut self) -> Option<u16> {
        let i = self.cur;
        if i == NONE {
            return None;
        }
        self.cur = self.next[usize::from(i)];
        Some(i)
    }
}

impl<T: Clone> crate::recopy::Recopy for Pool<T> {
    fn recopy(&mut self, src: &Self) {
        let Self {
            rec,
            next,
            prev,
            free,
        } = self;
        rec.recopy(&src.rec);
        next.recopy(&src.next);
        prev.recopy(&src.prev);
        *free = src.free;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifo_and_newest_first() {
        let mut p: Pool<u8> = Pool::new(4);
        let mut head = NONE;
        let a = p.alloc_front(&mut head).unwrap();
        let b = p.alloc_front(&mut head).unwrap();
        let c = p.alloc_front(&mut head).unwrap();
        assert_eq!((a, b, c), (0, 1, 2));
        assert_eq!(p.iter(head).collect::<Vec<_>>(), [2, 1, 0]);
        p.release(&mut head, 1);
        assert_eq!(p.iter(head).collect::<Vec<_>>(), [2, 0]);
        assert_eq!(p.free_list().collect::<Vec<_>>(), [1, 3]);
        assert_eq!(p.alloc_front(&mut head), Some(1));
        assert_eq!(p.alloc_front(&mut head), Some(3));
        assert_eq!(p.alloc_front(&mut head), None);
        assert_eq!(p.iter(head).collect::<Vec<_>>(), [3, 1, 2, 0]);
    }
}
