//! A literal reference model of the finder, written from the spec's prose with linear scans and
//! plain `Vec` insert and remove, sharing nothing with the optimized paths.

use super::{Finder, FinderBox, Rect};
use crate::list::Slot;

/// `(coordinate, unit, is the high edge)`.
pub type Edge = (i32, Slot, bool);

#[derive(Default, Clone)]
pub struct Model {
    pub x: Vec<Edge>,
    pub y: Vec<Edge>,
}

/// Insert before the first entry whose coordinate is `>= coord` (spec 3.1).
fn insert_before_equal(v: &mut Vec<Edge>, e: Edge) {
    let mut i = 0;
    while i < v.len() && v[i].0 < e.0 {
        i += 1;
    }
    v.insert(i, e);
}

fn find(v: &[Edge], unit: Slot, high: bool) -> usize {
    v.iter()
        .position(|e| e.1 == unit && e.2 == high)
        .expect("edge present")
}

impl Model {
    pub fn contains(&self, unit: Slot) -> bool {
        self.x.iter().any(|e| e.1 == unit)
    }

    pub fn insert(&mut self, unit: Slot, b: FinderBox) {
        insert_before_equal(&mut self.x, (b.left, unit, false));
        insert_before_equal(&mut self.y, (b.top, unit, false));
        insert_before_equal(&mut self.x, (b.right, unit, true));
        insert_before_equal(&mut self.y, (b.bottom, unit, true));
    }

    pub fn remove(&mut self, unit: Slot) {
        self.x.retain(|e| e.1 != unit);
        self.y.retain(|e| e.1 != unit);
    }

    /// The box as the four coordinates currently stored for the unit.
    pub fn boxed(&self, unit: Slot) -> Option<FinderBox> {
        self.contains(unit).then(|| FinderBox {
            left: self.x[find(&self.x, unit, false)].0,
            right: self.x[find(&self.x, unit, true)].0,
            top: self.y[find(&self.y, unit, false)].0,
            bottom: self.y[find(&self.y, unit, true)].0,
        })
    }

    /// Spec 3.3 as remove-and-reinsert: an edge moving up is reinserted before the first entry at
    /// or after its old place that is not strictly smaller; one moving down after the last entry
    /// before its old place that is not strictly greater.
    pub fn shift(&mut self, unit: Slot, dx: i32, dy: i32) {
        if !self.contains(unit) {
            return;
        }
        for (v, d) in [(&mut self.x, dx), (&mut self.y, dy)] {
            for e in v.iter_mut().filter(|e| e.1 == unit) {
                e.0 += d;
            }
            // Leading edge first: high then low going up, low then high going down.
            let order = if d > 0 { [true, false] } else { [false, true] };
            if d == 0 {
                continue;
            }
            for high in order {
                let at = find(v, unit, high);
                let e = v.remove(at);
                let mut i = at;
                if d > 0 {
                    while i < v.len() && v[i].0 < e.0 {
                        i += 1;
                    }
                } else {
                    while i > 0 && v[i - 1].0 > e.0 {
                        i -= 1;
                    }
                }
                v.insert(i, e);
            }
        }
    }

    /// Units with their stored boxes, in no particular order.
    pub fn units(&self) -> Vec<(Slot, FinderBox)> {
        let mut seen = Vec::new();
        for e in &self.x {
            if !seen.contains(&e.1) {
                seen.push(e.1);
            }
        }
        seen.into_iter()
            .map(|u| (u, self.boxed(u).unwrap()))
            .collect()
    }

    /// Spec 4.1 inclusion and order, from coordinates instead of indices.
    pub fn border(&self, r: Rect) -> Vec<Slot> {
        let (l, t, rt, b) = (r.left.into(), r.top.into(), r.right.into(), r.bottom.into());
        // The y range holds an entry in `t..b`; with none, the query finds nothing.
        if !self.y.iter().any(|e| e.0 >= t && e.0 < b) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for e in &self.x {
            if e.0 >= l && e.0 < rt && !out.contains(&e.1) {
                let bx = self.boxed(e.1).unwrap();
                if bx.top < b && bx.bottom >= t {
                    out.push(e.1);
                }
            }
        }
        out
    }

    /// Spec 4.2 inclusion and order. `max` is `(maxW, maxH)`.
    pub fn area(&self, r: Rect, max: (i16, i16)) -> Vec<Slot> {
        // The scan end is the low 16 bits of its value, read unsigned.
        let axis = |lo: i16, hi: i16, m: i16| -> (i32, bool) {
            let narrow = i32::from(hi) - i32::from(lo) + 1 < i32::from(m);
            let end = if narrow {
                i32::from(lo) - 1 + i32::from(m)
            } else {
                hi.into()
            };
            (end & 0xffff, narrow)
        };
        let (x_end, x_narrow) = axis(r.left, r.right, max.0);
        let (y_end, y_narrow) = axis(r.top, r.bottom, max.1);
        let x_range = |c: i32| c >= i32::from(r.left) && c < x_end;
        let y_range = |c: i32| c >= i32::from(r.top) && c < y_end;
        // Wide, an edge in the scan range is the whole test.
        let passes = |bx: FinderBox| {
            let x_ok = if x_narrow {
                bx.left <= r.right.into() && bx.right >= r.left.into()
            } else {
                x_range(bx.left) || x_range(bx.right)
            };
            let y_ok = if y_narrow {
                bx.top <= r.bottom.into() && bx.bottom >= r.top.into()
            } else {
                y_range(bx.top) || y_range(bx.bottom)
            };
            x_ok && y_ok
        };
        // Both scan ranges must hold an entry.
        if !self.x.iter().any(|e| x_range(e.0)) || !self.y.iter().any(|e| y_range(e.0)) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for e in self.x.iter().filter(|e| x_range(e.0)) {
            if !out.contains(&e.1) && passes(self.boxed(e.1).unwrap()) {
                out.push(e.1);
            }
        }
        out
    }

    /// Spec 4.3: every edge of another unit in the swept range, array order, the other axis's
    /// overlap tested.
    pub fn sweep(&self, mover: Slot, dx: i32, dy: i32) -> Vec<Slot> {
        let Some(b) = self.boxed(mover) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if dx > 0 {
            for e in &self.x {
                if e.0 >= b.right && e.0 <= b.right + dx && e.1 != mover {
                    let u = self.boxed(e.1).unwrap();
                    if u.bottom >= b.top + dy && u.top <= b.bottom + dy {
                        out.push(e.1);
                    }
                }
            }
        } else if dx < 0 {
            for e in self.x.iter().rev() {
                if e.0 <= b.left && e.0 >= b.left + dx && e.1 != mover {
                    let u = self.boxed(e.1).unwrap();
                    if u.bottom >= b.top + dy && u.top <= b.bottom + dy {
                        out.push(e.1);
                    }
                }
            }
        }
        if dy > 0 {
            for e in &self.y {
                if e.0 >= b.bottom && e.0 <= b.bottom + dy && e.1 != mover {
                    let u = self.boxed(e.1).unwrap();
                    if u.right >= b.left + dx && u.left <= b.right + dx {
                        out.push(e.1);
                    }
                }
            }
        } else if dy < 0 {
            for e in self.y.iter().rev() {
                if e.0 <= b.top && e.0 >= b.top + dy && e.1 != mover {
                    let u = self.boxed(e.1).unwrap();
                    if u.right >= b.left + dx && u.left <= b.right + dx {
                        out.push(e.1);
                    }
                }
            }
        }
        out
    }
}

/// Assert the finder's arrays, back-indices and order equal the model's.
pub fn assert_same(f: &Finder, m: &Model) {
    for (axis, model) in [(0, &m.x), (1, &m.y)] {
        let len = f.axis_len(axis);
        let got: Vec<Edge> = (0..len)
            .map(|i| {
                let (u, c, h) = f.axis_entry(axis, i);
                (c, u, h)
            })
            .collect();
        assert_eq!(&got, model, "axis {axis} order");
        assert!(
            got.windows(2).all(|w| w[0].0 <= w[1].0),
            "axis {axis} sorted"
        );
        for (i, &(_, unit, high)) in got.iter().enumerate() {
            let slot = axis * 2 + usize::from(high);
            let p = f.edge_indices(unit).expect("unit in finder");
            assert_eq!(p[slot] as usize, i, "back-index");
            let b = m.boxed(unit).unwrap();
            let across = if axis == 0 {
                [b.top, b.bottom]
            } else {
                [b.left, b.right]
            };
            assert_eq!(f.axis_across(axis, i), across, "other-axis copy");
        }
    }
    f.assert_bands();
    f.assert_pos_consistent();
    let present = f.axis_len(0) / 2;
    let indexed = (0..f.capacity())
        .filter(|&u| f.contains(Slot::new(u)))
        .count();
    assert_eq!(present, indexed);
    assert!(
        f.marks.iter().all(|m| m.get() < super::LATE),
        "only the early generations stay"
    );
}
