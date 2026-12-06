//! Fixed-capacity storage for pools whose slot identity is not observable (kernel spec 4):
//! sprites, images, lone sprites and orders.
//!
//! Which slot a record gets is free, so this does not reproduce the game's free-list order: the
//! freed slots are a stack, taken before any slot never used, and slots never used are taken in
//! index order. What is reproduced is the count against the limit ([`PoolCount`]), so an
//! allocation fails exactly when the game's would for synced users. The storage is sized
//! once; allocating and freeing never allocate memory.
//!
//! A freed record keeps its contents, like the game's, but nothing reads it: every walk that
//! could reach a freed record is turned into an inexactness report instead (sprites spec 3.6).
//! Each slot carries a generation that changes on every free, so a walk can tell that a slot it
//! saved earlier was freed (and maybe reused) under it.
//!
//! A slot is only ever named by what [`Arena::alloc`] returned, so the slots at and above
//! `fresh`, never handed out, still hold a fresh pool's contents: a copy moves the slots below it
//! alone.

use crate::list::Slot;
use crate::pool_count::PoolCount;

/// A pool of `T` records with a fixed capacity.
#[derive(Debug)]
pub struct Arena<T> {
    records: Box<[T]>,
    live: Box<[bool]>,
    generation: Box<[u32]>,
    /// Freed slots; the top is handed out next. Its capacity is the pool's, so it never grows.
    free: Vec<Slot>,
    /// Every slot below this has been handed out; the next slot never used.
    fresh: u32,
    count: PoolCount,
}

impl<T: Clone + Default> Arena<T> {
    /// An empty pool of `limit` slots.
    pub fn new(limit: u32) -> Self {
        let n = limit as usize;
        Self {
            records: vec![T::default(); n].into_boxed_slice(),
            live: vec![false; n].into_boxed_slice(),
            generation: vec![0; n].into_boxed_slice(),
            free: Vec::with_capacity(n),
            fresh: 0,
            count: PoolCount::new(limit),
        }
    }
}

impl<T> Arena<T> {
    /// Take a slot, or `None` if the pool is full. The record holds whatever it held before;
    /// the caller initializes it.
    pub fn alloc(&mut self) -> Option<Slot> {
        if !self.count.try_alloc() {
            return None;
        }
        let slot = match self.free.pop() {
            Some(slot) => slot,
            // With no freed slot, every slot below `fresh` is in use, and fewer than the limit
            // are.
            None => {
                self.fresh += 1;
                Slot::new(self.fresh as usize - 1)
            }
        };
        self.live[slot.index()] = true;
        Some(slot)
    }

    /// Return `slot` to the pool. Its record is left as it was.
    pub fn free(&mut self, slot: Slot) {
        debug_assert!(self.live[slot.index()], "freeing a free slot");
        self.live[slot.index()] = false;
        self.generation[slot.index()] = self.generation[slot.index()].wrapping_add(1);
        self.count.free();
        self.free.push(slot);
    }

    /// True if `slot` is allocated.
    pub fn is_live(&self, slot: Slot) -> bool {
        slot.is_some() && self.live[slot.index()]
    }

    /// Changes every time `slot` is freed.
    pub fn generation(&self, slot: Slot) -> u32 {
        self.generation[slot.index()]
    }

    /// The use count against the limit.
    pub const fn count(&self) -> PoolCount {
        self.count
    }

    /// Every live slot with its record, in slot order. For tests and reports only: slot order
    /// is not observable.
    pub fn iter_live(&self) -> impl Iterator<Item = (Slot, &T)> {
        self.records[..self.fresh as usize]
            .iter()
            .enumerate()
            .filter(|&(i, _)| self.live[i])
            .map(|(i, r)| (Slot::new(i), r))
    }
}

impl<T> core::ops::Index<Slot> for Arena<T> {
    type Output = T;
    fn index(&self, slot: Slot) -> &T {
        &self.records[slot.index()]
    }
}

impl<T> core::ops::IndexMut<Slot> for Arena<T> {
    fn index_mut(&mut self, slot: Slot) -> &mut T {
        &mut self.records[slot.index()]
    }
}

impl<T: Clone> Clone for Arena<T> {
    /// The free stack keeps the pool's capacity, so a clone frees without allocating.
    fn clone(&self) -> Self {
        Self {
            records: self.records.clone(),
            live: self.live.clone(),
            generation: self.generation.clone(),
            free: crate::recopy::clone_keeping_capacity(&self.free),
            fresh: self.fresh,
            count: self.count,
        }
    }
}

impl<T: Clone + Default + PartialEq> crate::recopy::Recopy for Arena<T> {
    fn recopy(&mut self, src: &Self) {
        let Self {
            records,
            live,
            generation,
            free,
            fresh,
            count,
        } = self;
        if records.len() != src.records.len() {
            *self = src.clone();
            return;
        }
        // Slots from the source's `fresh` up hold a fresh pool's contents there; only those
        // this copy handed out need resetting.
        let (theirs, ours) = (src.fresh as usize, *fresh as usize);
        debug_assert!(
            src.records[theirs..].iter().all(|r| *r == T::default())
                && !src.live[theirs..].contains(&true)
                && src.generation[theirs..].iter().all(|&g| g == 0),
            "a slot never handed out was written"
        );
        records[..theirs].clone_from_slice(&src.records[..theirs]);
        live[..theirs].copy_from_slice(&src.live[..theirs]);
        generation[..theirs].copy_from_slice(&src.generation[..theirs]);
        if ours > theirs {
            records[theirs..ours].fill(T::default());
            live[theirs..ours].fill(false);
            generation[theirs..ours].fill(0);
        }
        free.recopy(&src.free);
        fresh.clone_from(&src.fresh);
        count.clone_from(&src.count);
    }

    fn reserve_like(&mut self, src: &Self) {
        self.free.reserve_like(&src.free);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_up_to_the_limit_and_counts() {
        let mut a: Arena<u8> = Arena::new(2);
        let x = a.alloc().unwrap();
        let y = a.alloc().unwrap();
        assert_ne!(x, y);
        assert_eq!(a.alloc(), None);
        assert_eq!(a.count().used(), 2);
        a.free(x);
        assert!(!a.is_live(x));
        assert_eq!(a.alloc(), Some(x));
    }

    #[test]
    fn free_changes_the_generation_and_keeps_the_record() {
        let mut a: Arena<u8> = Arena::new(1);
        let s = a.alloc().unwrap();
        a[s] = 7;
        let g = a.generation(s);
        a.free(s);
        assert_ne!(a.generation(s), g);
        assert_eq!(a[s], 7);
    }

    #[test]
    fn a_copy_over_a_further_used_pool_resets_what_the_source_never_used() {
        use crate::recopy::Recopy;
        let mut a: Arena<u8> = Arena::new(4);
        let s = a.alloc().unwrap();
        a[s] = 1;
        let mut b = a.clone();
        for _ in 0..3 {
            let t = b.alloc().unwrap();
            b[t] = 9;
        }
        b.free(s);
        b.recopy(&a);
        let fresh: Arena<u8> = Arena::new(4);
        for i in 0..4 {
            let slot = Slot::new(i);
            let want = if i == 0 { &a } else { &fresh };
            assert_eq!(b[slot], want[slot]);
            assert_eq!(b.is_live(slot), want.is_live(slot));
            assert_eq!(b.generation(slot), want.generation(slot));
        }
        // And it hands out the slots the source would.
        assert_eq!(b.alloc(), a.clone().alloc());
    }
}
