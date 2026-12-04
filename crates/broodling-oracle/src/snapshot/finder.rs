//! The unit finder's two sorted arrays (unit-finder spec 2.1) as the game holds them.

use super::Pools;
use crate::error::DumpError;
use crate::pool::Pool;

/// The position search arrays in order, `(unit slot, coordinate)`, cut to the entry count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FinderArrays {
    pub x: Vec<(usize, i32)>,
    pub y: Vec<(usize, i32)>,
}

/// Read both arrays.
///
/// **A 32-bit dump's range names are swapped.** brooddump labels the range holding the x entries
/// (each unit's left and right edges, indices 0 and 1 of `position_search`)
/// `unit_position_search_y` and the range holding the y entries `unit_position_search_x` in a
/// 32-bit dump, and names them as they are in a 64-bit one: the layout's `finder_ranges` says
/// which is which, so nothing past this function sees the swap. Entries are
/// `(unit slot + 1: u32, coordinate: i32)`; `unit_position_search_entry_count` is the length of
/// each array.
pub(super) fn read(p: &Pools<'_>) -> Result<FinderArrays, DumpError> {
    let count = p
        .dump
        .u32_at(p.dump.only("unit_position_search_entry_count")?, 0)? as usize;
    let (x, y) = p.layout.finder_ranges;
    let xs = Pool::locate(p.dump, x, 8)?;
    let ys = Pool::locate(p.dump, y, 8)?;
    let one = |pool: &Pool<'_>, what: &str| {
        (0..count)
            .map(|i| {
                let r = pool.record(i)?;
                let id = r.u32(0) as usize;
                if id == 0 || id > p.units.capacity() {
                    return Err(DumpError::Pool {
                        pool: "units",
                        msg: format!("{what} entry {i} names unit id {id}"),
                    });
                }
                Ok((id - 1, r.i32(4)))
            })
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(FinderArrays {
        x: one(&xs, "x position search")?,
        y: one(&ys, "y position search")?,
    })
}
