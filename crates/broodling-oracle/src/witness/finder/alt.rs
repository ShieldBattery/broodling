//! A throwaway finder with switchable equal-coordinate rules, used only to show whether a real
//! dump tells the spec's rules from their opposites. It is a model for asking "would the other
//! rule have given a different answer", not a second implementation of the game.

use broodling_core::finder::FinderBox;

/// Which way equal coordinates are arranged (spec 3.1, 3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ties {
    /// The spec: inserts land before equals, an edge moving up lands before equals, one moving
    /// down lands after them.
    Spec,
    /// The opposite everywhere: inserts land after equals, moving up lands after, down before.
    Inverted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct E {
    pub coord: i32,
    pub slot: usize,
    pub high: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alt {
    pub axes: [Vec<E>; 2],
    pub ties: Ties,
}

impl Alt {
    pub fn new(ties: Ties) -> Self {
        Self {
            axes: [Vec::new(), Vec::new()],
            ties,
        }
    }

    /// `(slot, coordinate)` of every entry of `axis` in order.
    pub fn pairs(&self, axis: usize) -> Vec<(usize, i32)> {
        self.axes[axis].iter().map(|e| (e.slot, e.coord)).collect()
    }

    fn find(&self, axis: usize, slot: usize, high: bool) -> Option<usize> {
        self.axes[axis]
            .iter()
            .position(|e| e.slot == slot && e.high == high)
    }

    pub fn contains(&self, slot: usize) -> bool {
        self.find(0, slot, false).is_some()
    }

    fn put(&mut self, axis: usize, coord: i32, slot: usize, high: bool) {
        let at = match self.ties {
            Ties::Spec => self.axes[axis].partition_point(|e| e.coord < coord),
            Ties::Inverted => self.axes[axis].partition_point(|e| e.coord <= coord),
        };
        self.axes[axis].insert(at, E { coord, slot, high });
    }

    /// Spec 3.1: `L`, `T`, `R`, `B` in that order.
    pub fn insert(&mut self, slot: usize, b: FinderBox) {
        self.put(0, b.left, slot, false);
        self.put(1, b.top, slot, false);
        self.put(0, b.right, slot, true);
        self.put(1, b.bottom, slot, true);
    }

    pub fn remove(&mut self, slot: usize) {
        for a in &mut self.axes {
            a.retain(|e| e.slot != slot);
        }
    }

    /// Spec 3.3.
    pub fn shift(&mut self, slot: usize, dx: i32, dy: i32) {
        if !self.contains(slot) || (dx == 0 && dy == 0) {
            return;
        }
        for (axis, d) in [(0, dx), (1, dy)] {
            for e in self.axes[axis].iter_mut().filter(|e| e.slot == slot) {
                e.coord += d;
            }
        }
        for (axis, d) in [(0, dx), (1, dy)] {
            if d > 0 {
                self.bubble_up(axis, slot, true);
                self.bubble_up(axis, slot, false);
            } else if d < 0 {
                self.bubble_down(axis, slot, false);
                self.bubble_down(axis, slot, true);
            }
        }
    }

    fn bubble_up(&mut self, axis: usize, slot: usize, high: bool) {
        let Some(mut i) = self.find(axis, slot, high) else {
            return;
        };
        let a = &mut self.axes[axis];
        while i + 1 < a.len()
            && match self.ties {
                Ties::Spec => a[i + 1].coord < a[i].coord,
                Ties::Inverted => a[i + 1].coord <= a[i].coord,
            }
        {
            a.swap(i, i + 1);
            i += 1;
        }
    }

    fn bubble_down(&mut self, axis: usize, slot: usize, high: bool) {
        let Some(mut i) = self.find(axis, slot, high) else {
            return;
        };
        let a = &mut self.axes[axis];
        while i > 0
            && match self.ties {
                Ties::Spec => a[i - 1].coord > a[i].coord,
                Ties::Inverted => a[i - 1].coord >= a[i].coord,
            }
        {
            a.swap(i - 1, i);
            i -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use broodling_core::finder::Finder;
    use broodling_core::list::Slot;

    /// With the spec's rules the model is the core finder, whatever the operations.
    #[test]
    fn spec_ties_match_the_core_finder() {
        let mut real = Finder::new(8, 256, 160);
        let mut alt = Alt::new(Ties::Spec);
        let mut seed = 12345u32;
        let mut next = move |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        for _ in 0..400 {
            let u = next(8) as usize;
            match next(3) {
                0 if !alt.contains(u) => {
                    let (l, t) = (next(6) as i32, next(6) as i32);
                    let b = FinderBox {
                        left: l,
                        top: t,
                        right: l + 1 + next(3) as i32,
                        bottom: t + 1 + next(3) as i32,
                    };
                    real.insert(Slot::new(u), b);
                    alt.insert(u, b);
                }
                1 => {
                    real.remove(Slot::new(u));
                    alt.remove(u);
                }
                _ => {
                    let (dx, dy) = (next(5) as i32 - 2, next(5) as i32 - 2);
                    real.shift(Slot::new(u), dx, dy);
                    alt.shift(u, dx, dy);
                }
            }
            let rx: Vec<_> = real.x_entries().map(|(s, c)| (s.index(), c)).collect();
            let ry: Vec<_> = real.y_entries().map(|(s, c)| (s.index(), c)).collect();
            assert_eq!((rx, ry), (alt.pairs(0), alt.pairs(1)));
        }
    }
}
