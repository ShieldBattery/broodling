//! Second pass: neighbour lists, groups, merging small regions into a neighbour and compacting
//! the ids. Port of OpenBW's `refresh_regions` and the merge loop of `regions_create`.

use super::super::walk::WalkGrid;
use super::build::Builder;
use super::{BOTTOM_GROUP, MAX_REGIONS};

/// Marks "no tile" for a neighbour off the map edge, and the class of a region merged away.
const NONE: u16 = 0x1fff;

/// The region entries of the eight neighbours of a tile: up, left, right, down, up-left,
/// up-right, down-left, down-right. Off the map is [`NONE`].
pub(super) fn tile_neighbours(b: &Builder, x: usize, y: usize) -> [u16; 8] {
    let (w, h) = (b.width, b.height);
    let at = |ok: bool, dx: isize, dy: isize| {
        if ok {
            b.tiles[(y as isize + dy) as usize * w + (x as isize + dx) as usize]
        } else {
            NONE
        }
    };
    let (up, left, right, down) = (y > 0, x > 0, x + 1 < w, y + 1 < h);
    [
        at(up, 0, -1),
        at(left, -1, 0),
        at(right, 1, 0),
        at(down, 0, 1),
        at(up && left, -1, -1),
        at(up && right, 1, -1),
        at(down && left, -1, 1),
        at(down && right, 1, 1),
    ]
}

/// Whether two walkable regions meeting diagonally at tile `(x, y)`'s corner `i` (4 up-left, 5
/// up-right, 6 down-left, 7 down-right) are neighbours: a unit-sized gap must lead through.
fn diagonal_passable(walk: &WalkGrid, x: usize, y: usize, i: usize) -> bool {
    let (wx, wy) = (x * 4, y * 4);
    let ok = |x, y| walk.walkable_2x2(x, y);
    match i {
        4 => ok(wx - 2, wy - 2) && ok(wx, wy) && (ok(wx - 2, wy) || ok(wx, wy - 2)),
        5 => ok(wx + 4, wy - 2) && ok(wx + 2, wy) && (ok(wx + 2, wy - 2) || ok(wx + 4, wy)),
        6 => ok(wx, wy + 2) && ok(wx - 2, wy + 4) && (ok(wx - 2, wy + 2) || ok(wx, wy + 4)),
        _ => ok(wx + 2, wy + 2) && ok(wx + 4, wy + 4) && (ok(wx + 4, wy + 2) || ok(wx + 2, wy + 4)),
    }
}

/// Recount tiles and bounds, rebuild every neighbour list, reset centres and regroup.
fn refresh(b: &mut Builder, walk: &WalkGrid) {
    for r in &mut b.regions {
        r.area = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        r.tile_count = 0;
    }
    for y in 0..b.height {
        for x in 0..b.width {
            let id = usize::from(b.tiles[y * b.width + x]);
            if id < MAX_REGIONS {
                let r = &mut b.regions[id];
                r.tile_count += 1;
                let (px, py) = (x as i32 * 32, y as i32 * 32);
                r.area[0] = r.area[0].min(px);
                r.area[1] = r.area[1].min(py);
                r.area[2] = r.area[2].max(px + 32);
                r.area[3] = r.area[3].max(py + 32);
            }
        }
    }
    for r in &mut b.regions {
        if r.tile_count == 0 {
            r.class = NONE;
        }
    }

    for id in 0..b.regions.len() {
        if b.regions[id].tile_count == 0 {
            continue;
        }
        let mut walkable = std::mem::take(&mut b.regions[id].walkable);
        let mut unwalkable = std::mem::take(&mut b.regions[id].unwalkable);
        walkable.clear();
        unwalkable.clear();
        let r_walkable = b.regions[id].is_walkable();
        let [x0, y0, x1, y1] = b.regions[id].area.map(|v| (v / 32) as usize);
        for y in y0..y1 {
            for x in x0..x1 {
                if usize::from(b.tiles[y * b.width + x]) != id {
                    continue;
                }
                for (i, &n) in tile_neighbours(b, x, y).iter().enumerate() {
                    if n == NONE || usize::from(n) == id {
                        continue;
                    }
                    let n_walkable = b.regions[usize::from(n)].is_walkable();
                    let add =
                        i < 4 || !r_walkable || !n_walkable || diagonal_passable(walk, x, y, i);
                    let list = if n_walkable {
                        &mut walkable
                    } else {
                        &mut unwalkable
                    };
                    if add && !list.contains(&n) {
                        list.push(n);
                    }
                }
            }
        }
        // Region 0 goes last, the others keeping their order (the game partitions one list into
        // walkable, unwalkable, then region 0; OpenBW swaps region 0 with the last entry, which
        // reorders the rest).
        if let Some(p) = unwalkable.iter().position(|&n| n == 0) {
            unwalkable.remove(p);
            unwalkable.push(0);
        }
        b.regions[id].walkable = walkable;
        b.regions[id].unwalkable = unwalkable;
    }

    for r in &mut b.regions {
        if r.group < BOTTOM_GROUP {
            r.group = 0;
        }
    }
    let mut stack = Vec::new();
    let mut next_group = 1;
    for id in 0..b.regions.len() {
        if b.regions[id].group != 0 || b.regions[id].tile_count == 0 {
            continue;
        }
        let group = next_group;
        next_group += 1;
        b.regions[id].group = group;
        stack.push(id);
        while let Some(c) = stack.pop() {
            let cr = &b.regions[c];
            let list = if cr.is_walkable() {
                cr.walkable.clone()
            } else {
                cr.unwalkable.clone()
            };
            for n in list {
                let nr = &mut b.regions[usize::from(n)];
                if nr.group == 0 {
                    nr.group = group;
                    stack.push(usize::from(n));
                }
            }
        }
    }
}

/// Merge regions smaller than `n` tiles into their smallest same-class neighbour, raising `n`
/// until fewer than 2500 regions are left. Neighbour lists are not refreshed in between, so a
/// region only sees the neighbours it had before the merging started.
fn merge_small(b: &mut Builder) {
    let mut n = 6;
    loop {
        for id in (0..b.regions.len()).rev() {
            let r = &b.regions[id];
            if r.tile_count == 0 || r.tile_count >= n || r.group >= BOTTOM_GROUP {
                continue;
            }
            let mut smallest: Option<usize> = None;
            for &nid in r.walkable.iter().chain(&r.unwalkable) {
                let nr = &b.regions[usize::from(nid)];
                if nr.tile_count == 0 || nr.group >= BOTTOM_GROUP || nr.class != r.class {
                    continue;
                }
                if smallest.is_none_or(|s| nr.tile_count < b.regions[s].tile_count) {
                    smallest = Some(usize::from(nid));
                }
            }
            let Some(into) = smallest else {
                continue;
            };
            let area = b.regions[id].area;
            let [x0, y0, x1, y1] = area.map(|v| (v / 32) as usize);
            for y in y0..y1 {
                for x in x0..x1 {
                    let t = &mut b.tiles[y * b.width + x];
                    if usize::from(*t) == id {
                        *t = into as u16;
                    }
                }
            }
            let count = std::mem::take(&mut b.regions[id].tile_count);
            b.regions[id].class = NONE;
            let m = &mut b.regions[into];
            m.tile_count += count;
            m.area[0] = m.area[0].min(area[0]);
            m.area[1] = m.area[1].min(area[1]);
            m.area[2] = m.area[2].max(area[2]);
            m.area[3] = m.area[3].max(area[3]);
        }
        let live = b.regions.iter().filter(|r| r.tile_count != 0).count();
        if live < 2500 {
            return;
        }
        n += 2;
    }
}

/// Drop the emptied regions, keeping the order of the rest.
fn compact(b: &mut Builder) {
    let mut remap = vec![0u16; b.regions.len()];
    let mut next = 0u16;
    for (old, r) in b.regions.iter().enumerate() {
        if r.tile_count != 0 {
            remap[old] = next;
            next += 1;
        }
    }
    b.regions.retain(|r| r.tile_count != 0);
    for r in &mut b.regions {
        r.walkable.clear();
        r.unwalkable.clear();
    }
    for t in &mut b.tiles {
        *t = remap[usize::from(*t)];
    }
}

/// Everything between the first decomposition and the split tiles.
pub(super) fn finish(mut b: Builder, walk: &WalkGrid) -> Builder {
    refresh(&mut b, walk);
    merge_small(&mut b);
    compact(&mut b);
    refresh(&mut b, walk);
    b
}
