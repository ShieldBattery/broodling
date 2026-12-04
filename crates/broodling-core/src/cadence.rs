//! The step-counted countdowns of kernel spec 3.6 and 3.7.
//!
//! All of these count *object steps*, not frames (spec 3.1): the game makes two object steps
//! while the frame counter still reads 0, so after the Nth object step the counter reads N - 2.

/// The vision refresh countdown (spec 3.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisionCountdown(u32);

impl VisionCountdown {
    /// Steps between refreshes once the cycle is running.
    const PERIOD: u32 = 100;

    /// The countdown at game start: the first object step is a refresh.
    pub const fn new() -> Self {
        Self(1)
    }

    /// The raw countdown value, for saving state.
    pub const fn raw(&self) -> u32 {
        self.0
    }

    /// Restore from a raw countdown value.
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// Advance one object step; true if this step is a refresh step.
    ///
    /// If the countdown is 0 it becomes 100, then it decrements, and the step refreshes if it is
    /// now 0. Refreshes therefore fall on steps 1, 101, 201, and so on.
    pub const fn step(&mut self) -> bool {
        if self.0 == 0 {
            self.0 = Self::PERIOD;
        }
        self.0 -= 1;
        self.0 == 0
    }

    /// Force a refresh on the next step (optical flare).
    pub const fn force_refresh(&mut self) {
        self.0 = 1;
    }
}

impl Default for VisionCountdown {
    fn default() -> Self {
        Self::new()
    }
}

/// A timer walk countdown: read, decrement, fire when the value read was 1, then reload.
///
/// The countdown is reloaded as soon as it fires. The game reloads it after the walk it
/// triggers, but the walk never reads it, so the order is unobservable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkCountdown {
    value: u32,
    reload: u32,
}

impl WalkCountdown {
    /// The main order timer walk: first fires on object step 10, then every 150 steps.
    pub const fn main_order() -> Self {
        Self {
            value: 10,
            reload: 150,
        }
    }

    /// The secondary order timer walk: first fires on object step 150, then every 300 steps.
    pub const fn secondary_order() -> Self {
        Self {
            value: 150,
            reload: 300,
        }
    }

    /// The raw countdown value, for saving state.
    pub const fn raw(&self) -> u32 {
        self.value
    }

    /// Restore the countdown value, keeping the reload.
    pub const fn with_raw(mut self, raw: u32) -> Self {
        self.value = raw;
        self
    }

    /// Advance one object step; true if the walk runs on this step.
    ///
    /// The value is read and decremented, and the walk runs when the value read was 1. A value
    /// of 0 (unreachable from the starting values) wraps, as an unsigned decrement would.
    pub const fn step(&mut self) -> bool {
        let read = self.value;
        self.value = read.wrapping_sub(1);
        if read == 1 {
            self.value = self.reload;
            true
        } else {
            false
        }
    }
}

/// The per-unit main order gate (spec 3.7): the wait is read and decremented, and the main order
/// body runs only if the value read was 0, the wait then set to this. A unit left alone therefore
/// runs its body every 9 frames.
pub const ORDER_WAIT_AFTER_RUN: u8 = 8;

#[cfg(test)]
mod tests {
    use super::*;

    fn firing_steps(mut fire: impl FnMut() -> bool, upto: u32) -> Vec<u32> {
        (1..=upto).filter(|_| fire()).collect()
    }

    #[test]
    fn vision_fires_on_steps_1_101_201() {
        let mut v = VisionCountdown::new();
        assert_eq!(firing_steps(|| v.step(), 305), vec![1, 101, 201, 301]);
    }

    #[test]
    fn vision_value_after_each_step() {
        let mut v = VisionCountdown::new();
        assert!(v.step());
        assert_eq!(v.raw(), 0);
        assert!(!v.step());
        assert_eq!(v.raw(), 99);
    }

    #[test]
    fn vision_force_refresh_fires_next_step() {
        let mut v = VisionCountdown::new();
        for _ in 0..50 {
            v.step();
        }
        v.force_refresh();
        assert!(v.step());
        // The cycle restarts: the next refreshes are 100 and 200 steps later.
        assert_eq!(firing_steps(|| v.step(), 250), vec![100, 200]);
    }

    #[test]
    fn vision_force_refresh_before_any_step_changes_nothing() {
        let mut v = VisionCountdown::new();
        v.force_refresh();
        assert_eq!(v, VisionCountdown::new());
    }

    #[test]
    fn main_order_walk_fires_on_10_160_310() {
        let mut w = WalkCountdown::main_order();
        assert_eq!(firing_steps(|| w.step(), 470), vec![10, 160, 310, 460]);
    }

    #[test]
    fn secondary_order_walk_fires_on_150_450() {
        let mut w = WalkCountdown::secondary_order();
        assert_eq!(firing_steps(|| w.step(), 760), vec![150, 450, 750]);
    }

    #[test]
    fn walk_reloads_when_it_fires() {
        let mut w = WalkCountdown::main_order();
        for _ in 0..10 {
            w.step();
        }
        assert_eq!(w.raw(), 150);
    }

    #[test]
    fn walk_with_zero_value_wraps_without_firing() {
        let mut w = WalkCountdown::main_order().with_raw(0);
        assert!(!w.step());
        assert_eq!(w.raw(), u32::MAX);
    }
}
