//! Pools whose slot identity does not matter (kernel spec section 4): only a used count against
//! a limit. Sprites, images, bullets, orders, lone sprites and fog sprites need nothing more.

/// How many slots of a pool are in use, against the pool's limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolCount {
    used: u32,
    limit: u32,
}

impl PoolCount {
    /// An empty pool with room for `limit` slots.
    pub const fn new(limit: u32) -> Self {
        Self { used: 0, limit }
    }

    /// Slots in use.
    pub const fn used(&self) -> u32 {
        self.used
    }

    /// The pool's capacity.
    pub const fn limit(&self) -> u32 {
        self.limit
    }

    /// Slots still free.
    pub const fn free_count(&self) -> u32 {
        self.limit - self.used
    }

    /// Take a slot; false (and no change) if the pool is full.
    pub const fn try_alloc(&mut self) -> bool {
        if self.used == self.limit {
            return false;
        }
        self.used += 1;
        true
    }

    /// Return a slot. Freeing from an empty pool is a caller bug: it panics in debug builds and
    /// is ignored in release builds.
    pub const fn free(&mut self) {
        debug_assert!(self.used > 0, "freed a slot of a pool with none in use");
        self.used = self.used.saturating_sub(1);
    }

    /// True when at most `threshold` slots remain free.
    ///
    /// The spec says only that "the low-order-pool check depends on the count alone"; whether
    /// the game's comparison is inclusive is not recorded, so this takes the literal reading
    /// "free slots are at or below the threshold".
    pub const fn is_nearly_full(&self, threshold: u32) -> bool {
        self.free_count() <= threshold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_until_limit_then_fails_without_change() {
        let mut p = PoolCount::new(3);
        assert!(p.try_alloc() && p.try_alloc() && p.try_alloc());
        let full = p;
        assert!(!p.try_alloc());
        assert_eq!(p, full);
        assert_eq!(p.free_count(), 0);
    }

    #[test]
    fn free_makes_room_again() {
        let mut p = PoolCount::new(1);
        assert!(p.try_alloc());
        p.free();
        assert_eq!(p.used(), 0);
        assert!(p.try_alloc());
    }

    #[test]
    fn zero_limit_pool_never_allocates() {
        let mut p = PoolCount::new(0);
        assert!(!p.try_alloc());
        assert!(p.is_nearly_full(0));
    }

    #[test]
    fn nearly_full_threshold_is_inclusive_of_free_count() {
        let mut p = PoolCount::new(10);
        for _ in 0..7 {
            p.try_alloc();
        }
        assert_eq!(p.free_count(), 3);
        assert!(!p.is_nearly_full(2));
        assert!(p.is_nearly_full(3));
        assert!(p.is_nearly_full(4));
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "none in use")]
    fn freeing_an_empty_pool_panics_in_debug() {
        PoolCount::new(2).free();
    }
}
