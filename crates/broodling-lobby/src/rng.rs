//! The game's synced generator (`kernel.md` 3.5), as the lobby uses it.
//!
//! The formula is `broodling_core::rng`'s; it is repeated here so a relay does not need the
//! engine, and a test checks the two agree. Every lobby draw is a ranged draw.

pub struct Rng {
    seed: u32,
    draws: u32,
}

impl Rng {
    pub const fn new(seed: u32) -> Self {
        Self { seed, draws: 0 }
    }

    /// `rand_between_synced`: one step of the generator scaled onto `0..=max`.
    /// The arithmetic is 32-bit and wraps, so `max = u32::MAX` (the game's `0 - 1`) gives 0.
    pub fn below_or_eq(&mut self, max: u32) -> u32 {
        self.seed = self.seed.wrapping_mul(0x015A_4E35).wrapping_add(1);
        self.draws += 1;
        let r = (self.seed >> 16) & 0x7FFF;
        r.wrapping_mul(max.wrapping_add(1)) >> 15
    }

    pub const fn draws(&self) -> u32 {
        self.draws
    }
}

#[cfg(test)]
mod tests {
    use super::Rng;
    use proptest::{prop_assert_eq, proptest};

    proptest! {
        #[test]
        fn agrees_with_the_engine(seed: u32, maxes in proptest::collection::vec(0u32..300, 1..40)) {
            let mut ours = Rng::new(seed);
            let mut core = broodling_core::rng::Rng::new(seed);
            for max in maxes {
                prop_assert_eq!(ours.below_or_eq(max) as i32, core.draw_range(0, max as i32));
            }
            prop_assert_eq!(ours.seed, core.seed());
        }
    }

    #[test]
    fn a_zero_span_draws_and_gives_zero() {
        let mut rng = Rng::new(12345);
        assert_eq!(rng.below_or_eq(u32::MAX), 0);
        assert_eq!(rng.draws(), 1);
    }
}
