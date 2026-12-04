//! Fixed-capacity storage for pools whose slot identity is not observable (kernel spec 4):
//! sprites, images, lone sprites and bullets.
//!
//! Which slot a record gets is free, so this does not reproduce the game's free-list order: the
//! free slots are a stack. What is reproduced is the count against the limit ([`PoolCount`]), so
//! an allocation fails exactly when the game's would for synced users. The storage is sized
//! once; allocating and freeing never allocate memory.
//!
//! A freed record keeps its contents, like the game's, but nothing reads it: every walk that
//! could reach a freed record is turned into an inexactness report instead (sprites spec 3.6).
//! Each slot carries a generation that changes on every free, so a walk can tell that a slot it
//! saved earlier was freed (and maybe reused) under it.

use crate::list::Slot;
use crate::pool_count::PoolCount;

/// A pool of `T` records with a fixed capacity.
#[derive(Clone, Debug)]
pub struct Arena<T> {
    records: Box<[T]>,
    live: Box<[bool]>,
    generation: Box<[u32]>,
    /// Free slots; the top is handed out next. Its capacity is the pool's, so it never grows.
    free: Vec<Slot>,
    count: PoolCount,
}

impl<T: Clone + Default> Arena<T> {
    /// An empty pool of `limit` slots.
    pub fn new(limit: u32) -> Self {
        let n = limit as usize;
        let mut free = Vec::with_capacity(n);
        free.extend((0..n).rev().map(Slot::new));
        Self {
            records: vec![T::default(); n].into_boxed_slice(),
            live: vec![false; n].into_boxed_slice(),
            generation: vec![0; n].into_boxed_slice(),
            free,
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
        let slot = self.free.pop()?;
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
        self.records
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

impl<T: Clone> crate::recopy::Recopy for Arena<T> {
    fn recopy(&mut self, src: &Self) {
        let Self {
            records,
            live,
            generation,
            free,
            count,
        } = self;
        records.recopy(&src.records);
        live.recopy(&src.live);
        generation.recopy(&src.generation);
        free.recopy(&src.free);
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
}
