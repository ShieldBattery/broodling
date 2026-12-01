//! A hatchery's larva side weights (`placement.md` 1.7): which side the next larva prefers.

use crate::game::Game;
use crate::list::Slot;

/// Indices into `larva_weights`.
const LEFT: usize = 0;
const TOP: usize = 1;
const RIGHT: usize = 2;
const BOTTOM: usize = 3;

/// The side of `b` a point is on for the weight update: top, bottom, then right if at or past
/// the left edge, else left. Not the same rule as a larva's parent side.
fn weight_side(b: crate::finder::FinderBox, x: i32, y: i32) -> usize {
    if y < b.top {
        TOP
    } else if y > b.bottom {
        BOTTOM
    } else if x >= b.left {
        RIGHT
    } else {
        LEFT
    }
}

/// Every nonzero weight decays by one, then the worker's side gains 25 if it is below 100.
fn update_weights(w: &mut [i16; 4], side: usize) {
    for x in w.iter_mut() {
        if *x != 0 {
            *x -= 1;
        }
    }
    if w[side] < 100 {
        w[side] += 25;
    }
}

impl Game {
    /// `hatchery_update_larva_spawn_side_weights`, from a worker's cargo return.
    pub(crate) fn update_larva_weights(&mut self, hatchery: Slot, worker: Slot) {
        let p = self.unit_pos(worker);
        let side = weight_side(self.unit_box(hatchery), p.x.into(), p.y.into());
        update_weights(&mut self.units[hatchery].larva_weights, side);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finder::FinderBox;

    #[test]
    fn the_side_tests_top_and_bottom_first() {
        let b = FinderBox {
            left: 100,
            top: 100,
            right: 200,
            bottom: 200,
        };
        assert_eq!(weight_side(b, 50, 99), TOP);
        assert_eq!(weight_side(b, 50, 201), BOTTOM);
        assert_eq!(weight_side(b, 100, 150), RIGHT);
        assert_eq!(weight_side(b, 99, 150), LEFT);
    }

    #[test]
    fn weights_decay_then_gain_below_100() {
        let mut w = [0, 3, 99, 100];
        update_weights(&mut w, RIGHT);
        assert_eq!(w, [0, 2, 123, 99]);
        update_weights(&mut w, BOTTOM);
        assert_eq!(w, [0, 1, 122, 123]);
    }
}
