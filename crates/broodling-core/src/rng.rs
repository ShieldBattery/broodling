//! The synced random number generator (kernel spec 3.5).
//!
//! The game's generator is one `u32` of state. Whether it is enabled is a property of which
//! phase of the frame is running (replay commands, the object step, the trigger step), not of
//! the generator, so there is no enable flag here: a caller that must not draw does not call.
//! The per-source draw counters in the game are debug-only and are not reproduced.

/// Multiplier of the linear congruential step.
const MULTIPLIER: u32 = 0x015A_4E35;

/// The synced generator: a single 32-bit seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rng {
    seed: u32,
}

impl Rng {
    /// A generator starting from `seed`, as supplied by a replay header.
    pub const fn new(seed: u32) -> Self {
        Self { seed }
    }

    /// The current seed, which is the whole generator state.
    pub const fn seed(&self) -> u32 {
        self.seed
    }

    /// One draw: `seed = seed * 0x015A4E35 + 1` (wrapping at 32 bits), returning bits 16..31 of
    /// the new seed, a value in `0..=0x7FFF`.
    pub const fn draw(&mut self) -> u16 {
        self.seed = self.seed.wrapping_mul(MULTIPLIER).wrapping_add(1);
        ((self.seed >> 16) & 0x7FFF) as u16
    }

    /// A draw scaled onto `min..=max`: `((r * (max - min + 1)) >> 15) + min`.
    ///
    /// Arguments and result are `i32`, because the game's callers draw both signed and unsigned
    /// ranges and two's complement makes the arithmetic identical. The span `max - min + 1`, the
    /// product with the 15-bit draw `r`, and the final addition all wrap at 32 bits. The shift
    /// is applied to the wrapped product as an *unsigned* value (a logical shift); the spec does
    /// not say which kind of shift the game uses. The two differ only when the product reaches
    /// `2^31`, which needs a span above 65536.
    ///
    /// A single-value range (`min == max`) still consumes a draw. If `max < min` the span wraps
    /// and the result is whatever the formula yields; the game does the same arithmetic.
    pub const fn draw_range(&mut self, min: i32, max: i32) -> i32 {
        let r = self.draw() as u32;
        let span = max.wrapping_sub(min).wrapping_add(1) as u32;
        let scaled = r.wrapping_mul(span) >> 15;
        (scaled as i32).wrapping_add(min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::{prop_assert, prop_assert_eq, proptest};

    /// A reference written with 64-bit arithmetic and explicit masks.
    struct Reference {
        seed: u64,
    }

    impl Reference {
        fn draw(&mut self) -> u64 {
            self.seed = (self.seed * 0x015A_4E35 + 1) & 0xFFFF_FFFF;
            (self.seed >> 16) & 0x7FFF
        }

        fn draw_range(&mut self, min: i64, max: i64) -> i64 {
            let r = self.draw();
            let span = ((max - min + 1) as u64) & 0xFFFF_FFFF;
            let scaled = ((r * span) & 0xFFFF_FFFF) >> 15;
            let sum = (scaled as i64 + min) & 0xFFFF_FFFF;
            // Reinterpret the low 32 bits as signed.
            i64::from(sum as u32 as i32)
        }
    }

    #[test]
    fn first_draws_from_zero_seed() {
        let mut rng = Rng::new(0);
        assert_eq!(rng.draw(), 0);
        assert_eq!(rng.seed(), 1);
        // 1 * 0x015A4E35 + 1 = 0x015A4E36.
        assert_eq!(u32::from(rng.draw()), 0x015A_4E36 >> 16);
        assert_eq!(rng.seed(), 0x015A_4E36);
    }

    #[test]
    fn draw_drops_the_top_bit_of_the_seed() {
        let mut rng = Rng::new(0xFFFF_FFFF);
        let expected_seed = 0xFFFF_FFFFu32.wrapping_mul(MULTIPLIER).wrapping_add(1);
        assert_eq!(u32::from(rng.draw()), (expected_seed >> 16) & 0x7FFF);
        for _ in 0..1000 {
            assert!(rng.draw() <= 0x7FFF);
        }
    }

    #[test]
    fn range_matches_formula_by_hand() {
        let rng = Rng::new(1);
        let r = u32::from(rng.clone().draw());
        let mut a = rng;
        assert_eq!(a.draw_range(10, 19), (((r * 10) >> 15) + 10) as i32);
    }

    #[test]
    fn range_stays_within_bounds_for_ordinary_spans() {
        let mut rng = Rng::new(12345);
        for _ in 0..10_000 {
            assert!((-7..=5).contains(&rng.draw_range(-7, 5)));
        }
    }

    #[test]
    fn single_value_range_returns_min_and_still_advances() {
        let mut rng = Rng::new(99);
        let before = rng.seed();
        assert_eq!(rng.draw_range(42, 42), 42);
        assert_ne!(rng.seed(), before);
    }

    #[test]
    fn product_wraps_at_32_bits() {
        // Span 2^20 times a 15-bit draw overflows 32 bits; only the low 12 bits of r survive.
        let mut rng = Rng::new(7);
        let r = u32::from(rng.clone().draw());
        let expected = (r.wrapping_mul(1 << 20) >> 15) as i32;
        assert_eq!(rng.draw_range(0, (1 << 20) - 1), expected);
    }

    #[test]
    fn extreme_and_inverted_ranges_wrap_without_panicking() {
        let mut rng = Rng::new(5);
        let _ = rng.draw_range(10, 3);
        let _ = rng.draw_range(i32::MIN, i32::MAX);
        let _ = rng.draw_range(i32::MAX, i32::MIN);
    }

    proptest! {
        #[test]
        fn draw_sequence_matches_reference(seed: u32, n in 1usize..200) {
            let mut rng = Rng::new(seed);
            let mut reference = Reference { seed: u64::from(seed) };
            for _ in 0..n {
                prop_assert_eq!(u64::from(rng.draw()), reference.draw());
                prop_assert_eq!(u64::from(rng.seed()), reference.seed);
            }
        }

        #[test]
        fn ranged_draw_matches_reference(seed: u32, min: i32, max: i32) {
            let mut rng = Rng::new(seed);
            let mut reference = Reference { seed: u64::from(seed) };
            let got = rng.draw_range(min, max);
            let want = reference.draw_range(i64::from(min), i64::from(max));
            prop_assert_eq!(i64::from(got), want);
            prop_assert_eq!(u64::from(rng.seed()), reference.seed);
        }

        #[test]
        fn small_ranges_stay_in_bounds(seed: u32, min in -30_000i32..30_000, len in 0i32..30_000) {
            let max = min + len;
            let mut rng = Rng::new(seed);
            let v = rng.draw_range(min, max);
            prop_assert!(v >= min && v <= max);
        }
    }
}
