//! Last pass: every partially walkable tile becomes a split entry pairing the region its tile is
//! in with the neighbouring region of the other walkability that shares the most of its border.
//! Port of the split loop in OpenBW's `regions_create`.

use super::super::flags::CREEP_ID_BIT;
use super::super::flags::bit;
use super::super::walk::WalkGrid;
use super::build::Builder;
use super::graph::tile_neighbours;
use super::{MAX_REGIONS, SPLIT_BASE, Split};
use broodling_tiles::{Tileset, minitile};

pub(super) fn create(
    b: &mut Builder,
    tile_flags: &[u32],
    megatiles: &[u16],
    tileset: &Tileset,
    walk: &WalkGrid,
) -> Vec<Split> {
    let mut splits: Vec<Split> = Vec::new();
    for y in 0..b.height {
        for x in 0..b.width {
            let index = y * b.width + x;
            if tile_flags[index] & bit::PARTIALLY_WALKABLE == 0 {
                continue;
            }
            let neighbours = tile_neighbours(b, x, y);
            let id = b.tiles[index];
            let r_walkable = b.regions[usize::from(id)].is_walkable();
            let mut mask = 0u16;
            for (i, &m) in tileset
                .megatile_minitiles(megatiles[index] & !CREEP_ID_BIT)
                .iter()
                .enumerate()
            {
                if m & minitile::WALKABLE == 0 {
                    mask |= 1 << i;
                }
            }
            let (wx, wy) = (x * 4, y * 4);
            // Per side, how much of the tile's border is of the other walkability.
            let border: Vec<usize> = if r_walkable {
                vec![
                    4 - walk.walkable_row(wx, wy),
                    4 - walk.walkable_column(wx, wy),
                    4 - walk.walkable_column(wx + 3, wy),
                    4 - walk.walkable_row(wx, wy + 3),
                    usize::from(!walk.is_walkable(wx, wy)),
                    usize::from(!walk.is_walkable(wx + 3, wy)),
                    usize::from(!walk.is_walkable(wx, wy + 3)),
                    usize::from(!walk.is_walkable(wx + 3, wy + 3)),
                ]
            } else {
                vec![
                    walk.walkable_row(wx, wy),
                    walk.walkable_column(wx, wy),
                    walk.walkable_column(wx + 3, wy),
                    walk.walkable_row(wx, wy + 3),
                ]
            };
            // Whether the far side of a split neighbour has some of the other walkability.
            let split_side = |i: usize| -> bool {
                let (row_up, col_left) = (wy.wrapping_sub(1), wx.wrapping_sub(1));
                if r_walkable {
                    match i {
                        0 => walk.walkable_row(wx, row_up) != 4,
                        1 => walk.walkable_column(col_left, wy) != 4,
                        2 => walk.walkable_column(wx + 4, wy) != 4,
                        3 => walk.walkable_row(wx, wy + 4) != 4,
                        4 => !walk.is_walkable(col_left, row_up),
                        5 => !walk.is_walkable(wx + 4, row_up),
                        6 => !walk.is_walkable(col_left, wy + 4),
                        _ => !walk.is_walkable(wx + 4, wy + 4),
                    }
                } else {
                    match i {
                        0 => walk.walkable_row(wx, row_up) != 0,
                        1 => walk.walkable_column(col_left, wy) != 0,
                        2 => walk.walkable_column(wx + 4, wy) != 0,
                        _ => walk.walkable_row(wx, wy + 4) != 0,
                    }
                }
            };
            // The last side (scanning from the end) with the strictly highest count wins.
            let mut best: Option<(usize, u16)> = None;
            for i in (0..border.len()).rev() {
                let n = border[i];
                if n <= best.map_or(0, |b| b.0) {
                    continue;
                }
                let nid = neighbours[i];
                if nid == id {
                    continue;
                }
                let take = if nid < SPLIT_BASE {
                    usize::from(nid) < MAX_REGIONS
                        && b.regions[usize::from(nid)].is_walkable() != r_walkable
                } else {
                    split_side(i)
                };
                if take {
                    best = Some((n, nid));
                }
            }
            let other = best.map(|(_, nid)| match nid.checked_sub(SPLIT_BASE) {
                None => nid,
                Some(s) if r_walkable => splits[usize::from(s)].unwalkable,
                Some(s) => splits[usize::from(s)].walkable,
            });
            let other_walkable = other.map(|o| b.regions[usize::from(o)].is_walkable());
            match other {
                None => mask = if r_walkable { 0 } else { 0xffff },
                Some(o) if o == id => mask = if r_walkable { 0 } else { 0xffff },
                Some(_) if !r_walkable && other_walkable == Some(false) => mask = 0xffff,
                Some(_) => {}
            }
            let other = other.unwrap_or(id);
            b.tiles[index] = SPLIT_BASE + splits.len() as u16;
            splits.push(if r_walkable {
                Split {
                    mask,
                    walkable: id,
                    unwalkable: other,
                }
            } else {
                Split {
                    mask,
                    walkable: other,
                    unwalkable: id,
                }
            });
        }
    }
    splits
}
