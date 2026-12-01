//! `adjust_position_to_walkable_pathing`: how a group move's requested point is
//! brought onto walkable ground reachable from the units (`commands.md` 4.1 step 3).
//!
//! No RNG draw. The region search is the long path (1.4) used only for its last region
//! (`find_last_reachable_pathing_region`).

use super::waypoints::{into_region, nudge, primary_region};
use super::{Extents, RegionSearch};
use crate::geom::Point;
use crate::terrain::Terrain;

/// The tile-primary region at a pixel (`get_tile_primary_pathing_region`).
fn primary_at(terrain: &Terrain, p: Point) -> u16 {
    primary_region(
        terrain.regions(),
        usize::from(p.x as u16 / 32),
        usize::from(p.y as u16 / 32),
    )
}

/// `find_last_reachable_pathing_region(NULL, origin, end)`: the end point's region if it is the
/// origin's; else the last region of the long path from the origin to the end, or the end
/// point's region if the search returns nothing.
fn last_reachable_region(
    terrain: &Terrain,
    search: &mut RegionSearch,
    origin: Point,
    end: Point,
) -> u16 {
    let regions = terrain.regions();
    let e = regions.region_at(end.x as u16, end.y as u16);
    match search.search(regions, origin, end) {
        Some(route) if route.count > 0 => route.regions[usize::from(route.count) - 1],
        _ => e,
    }
}

/// `adjust_position_to_walkable_pathing(origin, &pos, bounds)`: the point's region is the
/// tile-primary region of its tile if it is walkable and in the origin's group, else the last
/// region reachable from the origin; the point is snapped into that region (1.7.1, always, so a
/// point already fine lands on its tile's centre), then nudged off unwalkable tiles with the box
/// `bounds` (1.7.2). A failed nudge leaves the snapped point minus (40, 40), where the spiral
/// ended.
pub fn adjust_to_walkable(
    terrain: &Terrain,
    search: &mut RegionSearch,
    origin: Point,
    pos: Point,
    bounds: Extents,
) -> Point {
    let regions = terrain.regions();
    let walkable = terrain.is_walkable(pos.x as u16, pos.y as u16);
    let group = |r: u16| regions.regions()[usize::from(r)].group;
    let mut region = None;
    if walkable {
        let r = primary_at(terrain, pos);
        if group(r) == group(primary_at(terrain, origin)) {
            region = Some(r);
        }
    }
    let region = region.unwrap_or_else(|| last_reachable_region(terrain, search, origin, pos));
    let snapped = into_region(terrain, region, pos);
    nudge(terrain, bounds, snapped).unwrap_or(Point::new(
        snapped.x.wrapping_sub(40),
        snapped.y.wrapping_sub(40),
    ))
}
