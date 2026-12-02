//! Choke regions (`computer-ai.md` 5.4): `get_choke_point_regions` finds the
//! regions a route from a town to an enemy must pass, by taking the highest-priority region off
//! the route, removing it from its neighbours' lists and searching again.
//!
//! The game edits the region graph in place and restores it before returning, so the edit is
//! seen only by the searches of one call. Here the map's graph stays shared and immutable; the
//! edited lists live in an overlay ([`ChokeEdits`]) that the searches read through
//! [`ChokeGraph`], sized once when the AI starts so that a search allocates nothing.

use crate::geom::Point;
use crate::path::region_search::{Graph, RegionSearch};
use crate::terrain::Regions;
use crate::terrain::regions::Region;

/// One edited list: the region, where its list sits in the overlay, and its two counts.
#[derive(Clone, Copy, Debug)]
struct Edit {
    region: u16,
    start: u32,
    all: u8,
    ground: u8,
}

/// The neighbour lists one choke query has edited, newest last. A copy keeps the reserves.
#[derive(Debug, Default)]
pub struct ChokeEdits {
    edits: Vec<Edit>,
    lists: Vec<u16>,
}

impl Clone for ChokeEdits {
    fn clone(&self) -> Self {
        Self {
            edits: crate::recopy::clone_keeping_capacity(&self.edits),
            lists: crate::recopy::clone_keeping_capacity(&self.lists),
        }
    }
}

impl ChokeEdits {
    /// Room for three removals on `regions`, whatever regions they hit.
    pub fn reserve_for(&mut self, regions: &Regions) {
        let n = regions.regions().len() as u16;
        let worst = (0..n)
            .map(|x| {
                regions
                    .neighbours(x)
                    .iter()
                    .map(|&m| regions.neighbours(m).len())
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0);
        let max_list = (0..n)
            .map(|x| regions.neighbours(x).len())
            .max()
            .unwrap_or(0);
        self.edits.reserve(3 * max_list);
        self.lists.reserve(3 * worst);
    }

    fn clear(&mut self) {
        self.edits.clear();
        self.lists.clear();
    }
}

/// The map's graph seen through a query's edits.
pub struct ChokeGraph<'a> {
    pub base: &'a Regions,
    edits: &'a ChokeEdits,
}

impl ChokeGraph<'_> {
    fn edit(&self, region: u16) -> Option<&Edit> {
        self.edits.edits.iter().rev().find(|e| e.region == region)
    }
}

impl Graph for ChokeGraph<'_> {
    fn regions(&self) -> &[Region] {
        self.base.regions()
    }

    fn neighbours(&self, region: u16) -> &[u16] {
        match self.edit(region) {
            Some(e) => &self.edits.lists[e.start as usize..e.start as usize + usize::from(e.all)],
            None => self.base.neighbours(region),
        }
    }

    fn ground_neighbours(&self, region: u16) -> &[u16] {
        match self.edit(region) {
            Some(e) => {
                let l = self.neighbours(region);
                &l[..usize::from(e.ground).min(l.len())]
            }
            None => self.base.ground_neighbours(region),
        }
    }
}

/// `temporarily_remove_choke_region(x)`: for each region in `x`'s current list,
/// in order, `x` is deleted from that region's list (the later ids shift left) and both its
/// counts drop by one, the walkable count even when `x` sat past it.
fn remove(base: &Regions, edits: &mut ChokeEdits, x: u16) {
    let mut own = [0u16; 256];
    let n = {
        let g = ChokeGraph { base, edits };
        let l = g.neighbours(x);
        own[..l.len()].copy_from_slice(l);
        l.len()
    };
    for &m in &own[..n] {
        let (mut list, len, ground) = {
            let g = ChokeGraph { base, edits };
            let l = g.neighbours(m);
            let mut buf = [0u16; 256];
            buf[..l.len()].copy_from_slice(l);
            let ground = g
                .edit(m)
                .map_or_else(|| base.ground_neighbours(m).len() as u8, |e| e.ground);
            (buf, l.len(), ground)
        };
        let mut len = len;
        if let Some(i) = list[..len].iter().position(|&r| r == x) {
            list.copy_within(i + 1..len, i);
            len -= 1;
        }
        let start = edits.lists.len() as u32;
        edits.lists.extend_from_slice(&list[..len]);
        edits.edits.push(Edit {
            region: m,
            start,
            all: len as u8,
            ground: ground.wrapping_sub(1),
        });
    }
}

/// What a choke query found.
pub struct Chokes {
    pub regions: [u16; 4],
    pub count: usize,
}

/// A region's centre in pixels.
fn centre(base: &Regions, r: u16) -> Point {
    let c = base.regions()[usize::from(r)].center;
    Point {
        x: ((c[0] as i32) >> 8) as i16,
        y: ((c[1] as i32) >> 8) as i16,
    }
}

/// `select_choke_region_on_path`: status 0 with the highest-priority region of
/// the route at indices `min..=min(count - 2, max_index)` (ties to the later), 2 without a
/// route, 3 without a prioritised region, 4 for a route too short; and the route's length.
fn select(
    search: &mut RegionSearch,
    g: &ChokeGraph<'_>,
    (s, e): (u16, u16),
    max_index: usize,
    min: usize,
) -> (u8, u16, usize) {
    let route = search.search_between(g, s, e, centre(g.base, s), centre(g.base, e));
    let Some(route) = route.filter(|r| !r.incomplete) else {
        return (2, 0, 0);
    };
    let c = usize::from(route.count);
    let hi = c.wrapping_sub(2).min(max_index);
    if c < min || hi < min {
        return (4, 0, c);
    }
    let (mut best, mut out) = (0u8, 0u16);
    for &r in &route.as_slice()[min..=hi] {
        let p = g.base.regions()[usize::from(r)].priority;
        if p != 0 && p >= best {
            best = p;
            out = r;
        }
    }
    (if best != 0 { 0 } else { 3 }, out, c)
}

/// `get_choke_point_regions(s, e, max_index, out, &status, min_index)`: up to three regions
/// every route from `s` to `e` passes, at route indices `min_index..`.
pub fn choke_points(
    search: &mut RegionSearch,
    base: &Regions,
    edits: &mut ChokeEdits,
    (s, e): (u16, u16),
    max_index: usize,
    min_index: usize,
) -> Chokes {
    let min = min_index.max(2);
    let mut out = Chokes {
        regions: [0; 4],
        count: 0,
    };
    let group = |r: u16| base.regions()[usize::from(r)].group;
    if s == e || max_index < min || group(s) != group(e) {
        return out;
    }
    edits.clear();
    let graph = ChokeGraph { base, edits };
    let (status, first, n0) = select(search, &graph, (s, e), max_index, min);
    if status != 0 {
        return out;
    }
    out.regions[0] = first;
    let mut k = 1;
    let (mut last, mut now) = (0, n0);
    while k <= 3 {
        remove(base, edits, out.regions[k - 1]);
        let graph = ChokeGraph { base, edits };
        let (st, r, c) = select(search, &graph, (s, e), max_index, min);
        last = st;
        now = c;
        if st != 0 {
            break;
        }
        out.regions[k] = r;
        k += 1;
    }
    out.count = match last {
        // Still a route through a choke after three removals.
        0 if n0 + 10 >= now => 0,
        0 => 3,
        3 => 0,
        _ => k,
    };
    edits.clear();
    out
}
