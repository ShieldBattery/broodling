//! Adopting arrays verbatim: the way state import (and the oracle witness) builds a [`Finder`]
//! whose equal-coordinate arrangement is given rather than derived from a history.

use super::entry::{Edge, Idx, NarrowEdge};
use super::{Core, Finder, FinderBox, Storage, X, Y};
use crate::list::Slot;

/// Why a set of arrays cannot be a finder state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// The x and y arrays have different lengths (they share one entry count).
    LengthMismatch { x: usize, y: usize },
    /// An array's length is not twice the number of units with indices.
    CountMismatch { entries: usize, units: usize },
    /// A unit slot is not below the finder's unit capacity, or appears twice in the index list.
    BadUnit(Slot),
    /// An array is not sorted ascending: entry `at` is smaller than the one before it.
    NotSorted { axis: u8, at: usize },
    /// A unit's stored index is past the end of its array.
    IndexOutOfRange { unit: Slot, edge: u8 },
    /// The entry a unit's stored index names belongs to another unit.
    WrongOwner { unit: Slot, edge: u8 },
    /// Two edges name the same entry.
    EntryClaimedTwice { axis: u8, at: usize },
}

impl Finder {
    /// A finder holding exactly the given arrays, entry for entry.
    ///
    /// `x` and `y` are the arrays in order as `(unit, coordinate)`; `indices` gives, for every unit
    /// in the finder, the positions of its `L`, `R`, `T` and `B` entries (the per-unit indices of
    /// spec 2.1). Nothing is re-sorted: the arrangement of equal coordinates is kept as given.
    /// The arrays must be sorted, every index must name an entry of its own unit, and every entry
    /// must be named by exactly one index. The finder starts past the generation window (spec
    /// 4.6).
    pub fn from_arrays(
        unit_capacity: usize,
        max_width: i16,
        max_height: i16,
        x: &[(Slot, i32)],
        y: &[(Slot, i32)],
        indices: &[(Slot, [u32; 4])],
    ) -> Result<Self, ImportError> {
        if x.len() != y.len() {
            return Err(ImportError::LengthMismatch {
                x: x.len(),
                y: y.len(),
            });
        }
        if x.len() != 2 * indices.len() {
            return Err(ImportError::CountMismatch {
                entries: x.len(),
                units: indices.len(),
            });
        }
        for (axis, a) in [x, y].into_iter().enumerate() {
            if let Some(at) = a.windows(2).position(|w| w[1].1 < w[0].1) {
                return Err(ImportError::NotSorted {
                    axis: axis as u8,
                    at: at + 1,
                });
            }
        }
        let mut f = Self::new(unit_capacity, max_width, max_height);
        if matches!(f.storage, Storage::Narrow(_))
            && (x.iter().any(|&(_, c)| !NarrowEdge::fits(c))
                || y.iter().any(|&(_, c)| !NarrowEdge::fits(c)))
        {
            f.widen();
        }
        // Arrays carry no marks: the state is taken to be past the generation window.
        f.close_generation_window();
        // `None` until an edge claims the entry; then whether it is the high edge.
        let mut claimed: [Vec<Option<bool>>; 2] = [vec![None; x.len()], vec![None; y.len()]];
        match &mut f.storage {
            Storage::Narrow(c) => import_into(c, unit_capacity, x, y, indices, &mut claimed)?,
            Storage::Wide(c) => import_into(c, unit_capacity, x, y, indices, &mut claimed)?,
        }
        let is_narrow = matches!(f.storage, Storage::Narrow(_));
        for &(unit, [l, r, t, b]) in indices {
            let bx = FinderBox {
                left: x[l as usize].1,
                right: x[r as usize].1,
                top: y[t as usize].1,
                bottom: y[b as usize].1,
            };
            if is_narrow {
                f.grid.inserted(unit, bx);
            }
            f.occupancy.inserted(unit, bx);
        }
        Ok(f)
    }

    /// The x array in order, as `(unit, coordinate)`.
    pub fn x_entries(&self) -> impl ExactSizeIterator<Item = (Slot, i32)> + '_ {
        (0..self.axis_len(X)).map(move |i| {
            let (u, c, _) = self.axis_entry(X, i);
            (u, c)
        })
    }

    /// The y array in order, as `(unit, coordinate)`.
    pub fn y_entries(&self) -> impl ExactSizeIterator<Item = (Slot, i32)> + '_ {
        (0..self.axis_len(Y)).map(move |i| {
            let (u, c, _) = self.axis_entry(Y, i);
            (u, c)
        })
    }

    /// The positions of the unit's `L`, `R`, `T` and `B` entries, or `None` if it is not in the
    /// finder.
    pub fn edge_indices(&self, unit: Slot) -> Option<[u32; 4]> {
        match &self.storage {
            Storage::Narrow(c) => {
                let p = c.pos[unit.index()];
                (p[0] != u16::NOT_IN).then(|| p.map(Idx::as_u32))
            }
            Storage::Wide(c) => {
                let p = c.pos[unit.index()];
                (p[0] != u32::NOT_IN).then_some(p)
            }
        }
    }
}

fn import_into<E: Edge, I: Idx>(
    core: &mut Core<E, I>,
    unit_capacity: usize,
    x: &[(Slot, i32)],
    y: &[(Slot, i32)],
    indices: &[(Slot, [u32; 4])],
    claimed: &mut [Vec<Option<bool>>; 2],
) -> Result<(), ImportError> {
    for &(unit, ps) in indices {
        if unit.index() >= unit_capacity || core.pos[unit.index()][0] != I::NOT_IN {
            return Err(ImportError::BadUnit(unit));
        }
        for (edge, &at) in ps.iter().enumerate() {
            let (axis, source) = if edge < 2 { (X, x) } else { (Y, y) };
            let at = at as usize;
            let Some(&(owner, _)) = source.get(at) else {
                return Err(ImportError::IndexOutOfRange {
                    unit,
                    edge: edge as u8,
                });
            };
            if owner != unit {
                return Err(ImportError::WrongOwner {
                    unit,
                    edge: edge as u8,
                });
            }
            if claimed[axis][at].replace(edge % 2 == 1).is_some() {
                return Err(ImportError::EntryClaimedTwice {
                    axis: axis as u8,
                    at,
                });
            }
            core.pos[unit.index()][edge] = I::from_usize(at);
        }
    }
    for (axis, source) in [x, y].into_iter().enumerate() {
        core.axes[axis].extend(
            source
                .iter()
                .zip(&claimed[axis])
                .map(|(&(unit, coord), c)| E::new(coord, unit, c.unwrap_or(false), [0; 2], 0)),
        );
    }
    for axis in [X, Y] {
        core.bands[axis].rebuild(&core.axes[axis]);
    }
    for &(_, [l, r, t, b]) in indices {
        let xs = [x[l as usize].1, x[r as usize].1];
        let ys = [y[t as usize].1, y[b as usize].1];
        for at in [l, r] {
            core.axes[X][at as usize].set_across(ys);
        }
        for at in [t, b] {
            core.axes[Y][at as usize].set_across(xs);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finder::FinderBox;

    type Export = (Vec<(Slot, i32)>, Vec<(Slot, i32)>, Vec<(Slot, [u32; 4])>);

    fn s(i: usize) -> Slot {
        Slot::new(i)
    }

    fn sample() -> Finder {
        let mut f = Finder::new(8, 256, 160);
        for (i, (left, top, right, bottom)) in [(0, 0, 10, 10), (5, 5, 10, 20), (10, 0, 12, 5)]
            .into_iter()
            .enumerate()
        {
            f.insert(
                s(i),
                FinderBox {
                    left,
                    top,
                    right,
                    bottom,
                },
            );
        }
        f.shift(s(1), 5, -5);
        f
    }

    fn export(f: &Finder) -> Export {
        let idx = (0..8)
            .filter_map(|i| f.edge_indices(s(i)).map(|p| (s(i), p)))
            .collect();
        (f.x_entries().collect(), f.y_entries().collect(), idx)
    }

    #[test]
    fn round_trip_keeps_the_arrangement() {
        let f = sample();
        let (x, y, idx) = export(&f);
        let g = Finder::from_arrays(8, 256, 160, &x, &y, &idx).unwrap();
        assert_eq!(export(&g), (x, y, idx));
        for i in 0..8 {
            assert_eq!(f.stored_box(s(i)), g.stored_box(s(i)));
        }
    }

    #[test]
    fn rejects_bad_arrays() {
        let (x, y, idx) = export(&sample());
        let build = |x: &[_], y: &[_], i: &[_]| Finder::from_arrays(8, 256, 160, x, y, i).err();
        let mut unsorted = x.clone();
        unsorted.swap(0, 5);
        assert!(matches!(
            build(&unsorted, &y, &idx),
            Some(ImportError::NotSorted { axis: 0, .. })
        ));
        assert_eq!(
            build(&x[1..], &y, &idx),
            Some(ImportError::LengthMismatch { x: 5, y: 6 })
        );
        let mut bad = idx.clone();
        bad[0].1[0] = 99;
        assert!(matches!(
            build(&x, &y, &bad),
            Some(ImportError::IndexOutOfRange { .. })
        ));
        let mut bad = idx.clone();
        bad[0].1[2] = bad[1].1[2];
        assert!(matches!(
            build(&x, &y, &bad),
            Some(ImportError::WrongOwner { .. })
        ));
        assert!(matches!(
            build(&x, &y, &idx[..2]),
            Some(ImportError::CountMismatch { .. })
        ));
    }
}
