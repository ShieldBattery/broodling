//! Where a unit appears (placement.md 1): terrain fit, blockers, the near-point ring search, the
//! larva position and the start-location footprint. Nothing here draws.
//!
//! The ring search is written as a pure walk over candidate points ([`ring_search`]) that asks a
//! probe about each point, so its visiting and jumping order is testable without a game.

#[cfg(test)]
mod tests;

use crate::collision::extents;
use crate::finder::{FinderBox, Rect};
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::terrain::flags::bit;
use crate::unit::status;
use broodling_rules::UnitId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// What a probe says about one candidate centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Probe {
    /// The unit goes here.
    Take,
    /// Not here; step 8 along the side.
    Next,
    /// A unit with this collision box blocks; jump past it.
    Blocked(FinderBox),
}

/// A box `[left, top, right, bottom]` around a point from a type's extents, in 32 bits.
fn box_at(ext: [i16; 4], x: i32, y: i32) -> FinderBox {
    let [l, t, r, b] = ext.map(i32::from);
    FinderBox {
        left: x - l,
        top: y - t,
        right: x + r,
        bottom: y + b,
    }
}

/// The playable box test (1.2): inside the map, with the bottom 32 pixels excluded.
pub(crate) fn box_playable(b: FinderBox, map_w: i32, map_h: i32) -> bool {
    b.left >= 0 && b.right < map_w && b.top >= 0 && b.bottom < map_h - 32
}

/// Default near-point bounds around the origin, clamped in place (1.4 step 1).
pub(crate) fn clamp_bounds(r: Rect, map_w: i32, map_h: i32) -> Rect {
    let mut r = r;
    if r.top < 0 {
        r.top = 0;
    }
    if i32::from(r.bottom) >= map_h - 32 {
        r.bottom = (map_h - 33) as i16;
    }
    if r.left < 0 {
        r.left = 0;
    }
    if i32::from(r.right) >= map_w {
        r.right = (map_w - 1) as i16;
    }
    r
}

/// The ring search (1.5): rings of half-size `(rx, ry)` growing by 16 until a ring lies outside
/// the bounds on all four sides. `ext` are the placed unit's extents.
pub(crate) fn ring_search(
    origin: (i16, i16),
    start: (i16, i16),
    ext: [i16; 4],
    bounds: Rect,
    probe: &mut impl FnMut(i16, i16) -> Probe,
) -> Option<Point> {
    let (x, y) = origin;
    let (mut rx, mut ry) = start;
    loop {
        let outside = x.wrapping_sub(rx) < bounds.left
            && x.wrapping_add(rx) > bounds.right
            && y.wrapping_sub(ry) < bounds.top
            && y.wrapping_add(ry) > bounds.bottom;
        if outside {
            return None;
        }
        let corner = (x.wrapping_sub(rx), y.wrapping_sub(ry));
        let size = (rx.wrapping_mul(2), ry.wrapping_mul(2));
        if let Some(p) = perimeter_search(corner, size, ext, bounds, probe) {
            return Some(p);
        }
        rx = rx.wrapping_add(16);
        ry = ry.wrapping_add(16);
    }
}

/// One ring's perimeter (1.6): bottom left to right, right bottom to top, top right to left,
/// left top to bottom, each candidate a unit centre.
fn perimeter_search(
    (px, py): (i16, i16),
    (w, h): (i16, i16),
    ext: [i16; 4],
    bounds: Rect,
    probe: &mut impl FnMut(i16, i16) -> Probe,
) -> Option<Point> {
    let cw = ext[0].wrapping_add(ext[2]).wrapping_add(1);
    let lx = (px & !7).max(bounds.left);
    let rx = (px.wrapping_add(w).wrapping_add(7) & !7).min(bounds.right);
    let ty = (py & !7).max(bounds.top);
    let by = (py.wrapping_add(h).wrapping_add(7) & !7).min(bounds.bottom);
    let bx = if w > cw.wrapping_mul(2) {
        lx.wrapping_add(cw.wrapping_add(7) & !7)
    } else {
        lx
    };
    let at = |x: i16, y: i16| box_at(ext, x.into(), y.into());
    // Bottom: y = by, x rightwards.
    let mut x = bx;
    while x <= rx {
        match probe(x, by) {
            Probe::Take => return Some(Point::new(x, by)),
            Probe::Next => x = x.wrapping_add(8),
            Probe::Blocked(bb) => {
                let b = at(x, by);
                let s = jump(
                    bb.right - b.left + 1,
                    x.wrapping_add((bb.right - b.left + 1) as i16),
                );
                x = x.wrapping_add(s);
            }
        }
    }
    // Right: x = rx, y upwards.
    let mut y = by;
    while y >= ty {
        match probe(rx, y) {
            Probe::Take => return Some(Point::new(rx, y)),
            Probe::Next => y = y.wrapping_sub(8),
            Probe::Blocked(bb) => {
                let b = at(rx, y);
                let s = jump(
                    b.bottom - bb.top + 1,
                    y.wrapping_sub((b.bottom - bb.top + 1) as i16),
                );
                y = y.wrapping_sub(s);
            }
        }
    }
    // Top: y = ty, x leftwards.
    let mut x = rx;
    while x >= lx {
        match probe(x, ty) {
            Probe::Take => return Some(Point::new(x, ty)),
            Probe::Next => x = x.wrapping_sub(8),
            Probe::Blocked(bb) => {
                let b = at(x, ty);
                let s = jump(
                    b.right - bb.left + 1,
                    x.wrapping_sub((b.right - bb.left + 1) as i16),
                );
                x = x.wrapping_sub(s);
            }
        }
    }
    // Left: x = lx, y downwards.
    let mut y = ty;
    while y <= by {
        match probe(lx, y) {
            Probe::Take => return Some(Point::new(lx, y)),
            Probe::Next => y = y.wrapping_add(8),
            Probe::Blocked(bb) => {
                let b = at(lx, y);
                let s = jump(
                    bb.bottom - b.top + 1,
                    y.wrapping_add((bb.bottom - b.top + 1) as i16),
                );
                y = y.wrapping_add(s);
            }
        }
    }
    None
}

/// A jump past a blocker (1.6 step 2): the clearing step s, plus 8 - (landing & 7) when the
/// landing coordinate is not a multiple of 8. The same correction is applied on every side, so
/// a jump in the negative direction does not land on a multiple of 8: an Anthem drone at
/// (3872, 3842) shows it (the right side's step from y 3872 is 23 + 7).
fn jump(s: i32, landing: i16) -> i16 {
    let m = landing & 7;
    let s = s as i16;
    if m != 0 { s.wrapping_add(8 - m) } else { s }
}

/// The start-location footprint (1.9): the cleared rectangle and the building's position for a
/// main building of placement size `(pw, ph)` at start location `(sx, sy)`.
pub(crate) fn start_footprint(pw: i16, ph: i16, sx: i16, sy: i16) -> (Rect, Point) {
    let (hw, hh) = (pw / 2, ph / 2);
    let left = (sx.wrapping_sub(hw) as u16 & 0xffe0) as i16;
    let top = (sy.wrapping_sub(hh) as u16 & 0xffe0) as i16;
    let rect = Rect::new(
        left,
        top,
        left.wrapping_add(2 * hw - 1),
        top.wrapping_add(2 * hh - 1),
    );
    (
        rect,
        Point::new(left.wrapping_add(hw), top.wrapping_add(hh)),
    )
}

/// The Zerg starting Overlord's position (`unit-creation.md` 5.2): the start location moved by
/// the Hatchery's full extents plus 1 toward the map centre on each axis.
pub(crate) fn overlord_position(start: Point, map_w: i32, map_h: i32) -> Point {
    let [l, t, r, b] = extents(HATCHERY).map(i32::from);
    let (ax, ay) = (l + r + 1, t + b + 1);
    let (sx, sy) = (i32::from(start.x), i32::from(start.y));
    let x = if sx >= map_w / 2 { sx - ax } else { sx + ax };
    let y = if sy >= map_h / 2 { sy - ay } else { sy + ay };
    Point::new(x as i16, y as i16)
}

const HATCHERY: UnitId = UnitId(0x83);
const LARVA: UnitId = UnitId(0x23);
/// Status bit: no collision with units.
const NO_COLLIDE: u32 = 0x20_0000;

/// Production buildings and the air units they make, which they block (1.3).
fn production_blocks(building: u16, placed: u16) -> bool {
    match building {
        0x72 => matches!(placed, 0x08 | 0x09 | 0x0b | 0x0c | 0x3a),
        0x9b => matches!(placed, 0x45 | 0x54),
        0xa7 => matches!(placed, 0x3c | 0x46 | 0x47 | 0x48),
        _ => false,
    }
}

impl Game {
    /// `unit_blocks_placement_candidate` (1.3): whether `candidate`, on the map, blocks `placed`.
    fn blocks_placement(&self, candidate: Slot, placed: Slot) -> bool {
        let c = &self.units[candidate];
        let p = &self.units[placed];
        if c.flingy.sprite.is_none()
            || (c.order == crate::orders::id::DIE && c.order_state == 1)
            || (c.status_flags | p.status_flags) & NO_COLLIDE != 0
        {
            return false;
        }
        if units::SPECIAL_ABILITY_FLAGS[p.unit_id.index()] & special_ability::SINGLE_ENTITY != 0 {
            return c.status_flags & status::GROUNDED_BUILDING != 0
                || units::SPECIAL_ABILITY_FLAGS[c.unit_id.index()]
                    & special_ability::SINGLE_ENTITY
                    != 0;
        }
        if production_blocks(c.unit_id.0, p.unit_id.0) {
            return true;
        }
        (c.status_flags & status::FLYING != 0) == (p.status_flags & status::FLYING != 0)
    }

    /// The first unit in area-query order that blocks `unit` with its box at `(x, y)`, as its
    /// slot and collision box.
    fn placement_blocker(&mut self, unit: Slot, x: i16, y: i16) -> Option<(Slot, FinderBox)> {
        let b = box_at(extents(self.units[unit].unit_id), x.into(), y.into());
        let rect = Rect::new(b.left as i16, b.top as i16, b.right as i16, b.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        let blocker = found
            .iter()
            .copied()
            .find(|&c| self.blocks_placement(c, unit));
        found.clear();
        self.query.give(found);
        blocker.map(|c| (c, self.unit_box(c)))
    }

    /// `unit_type_can_fit_at_position` (1.1).
    pub(crate) fn unit_type_fits_at(&mut self, unit_type: UnitId, x: i16, y: i16) -> bool {
        let [l, t, r, b] = extents(unit_type);
        let (mw, mh) = self.map_size_i32();
        let (xi, yi) = (i32::from(x), i32::from(y));
        if x < l || xi + i32::from(r) >= mw || y < t || yi + i32::from(b) >= mh {
            return false;
        }
        let Some(walkable) = self.world.point_walkable(xi, yi) else {
            self.mark_inexact(Inexact::Unsupported("terrain fit on a game with no map"));
            return true;
        };
        let clear = self
            .world
            .terrain()
            .is_none_or(|terrain| terrain.contours().box_is_clear(x, y, [l, t, r, b]));
        walkable && clear
    }

    /// The map size in pixels as `i32`.
    pub(crate) fn map_size_i32(&self) -> (i32, i32) {
        (i32::from(self.map_size.0), i32::from(self.map_size.1))
    }

    /// `find_unit_placement_near_point` (1.4) with the default bounds around `origin`. `None`
    /// means the unit cannot be placed.
    pub(crate) fn find_placement_near_point(
        &mut self,
        unit: Slot,
        origin: Point,
        fallback: bool,
    ) -> Option<Point> {
        self.find_placement_near_point_in(unit, origin, None, fallback)
    }

    /// `find_unit_placement_near_point` (1.4) with the caller's bounds, if any.
    pub(crate) fn find_placement_near_point_in(
        &mut self,
        unit: Slot,
        origin: Point,
        bounds: Option<Rect>,
        fallback: bool,
    ) -> Option<Point> {
        let (mw, mh) = self.map_size_i32();
        let (x, y) = (origin.x, origin.y);
        let bounds = clamp_bounds(
            bounds.unwrap_or(Rect::new(
                x.wrapping_sub(128),
                y.wrapping_sub(128),
                x.wrapping_add(127),
                y.wrapping_add(127),
            )),
            mw,
            mh,
        );
        let id = self.units[unit].unit_id;
        let ext = extents(id);
        let start = if let Some((b, _)) = self.placement_blocker(unit, x, y) {
            let [_, _, br, bb] = extents(self.units[b].unit_id);
            let rx = br.wrapping_add(ext[0]).wrapping_add(2);
            let ry = bb.wrapping_add(ext[1]).wrapping_add(2);
            (rx.max(8), ry.max(8))
        } else if !box_playable(box_at(ext, x.into(), y.into()), mw, mh) {
            (8, 8)
        } else if self.units[unit].status_flags & status::FLYING != 0
            || self.unit_type_fits_at(id, x, y)
        {
            return Some(origin);
        } else if fallback {
            (8, 8)
        } else {
            return None;
        };
        let mut probe = |cx: i16, cy: i16| self.probe_placement(unit, cx, cy);
        ring_search((x, y), start, ext, bounds, &mut probe)
    }

    /// One candidate of the perimeter (1.6 steps 1 to 5).
    fn probe_placement(&mut self, unit: Slot, x: i16, y: i16) -> Probe {
        let (mw, mh) = self.map_size_i32();
        let id = self.units[unit].unit_id;
        if !box_playable(box_at(extents(id), x.into(), y.into()), mw, mh) {
            return Probe::Next;
        }
        if let Some((_, bb)) = self.placement_blocker(unit, x, y) {
            return Probe::Blocked(bb);
        }
        if self.units[unit].pathing_flags & 1 != 0 {
            let Some(terrain) = self.world.terrain() else {
                self.mark_inexact(Inexact::Unsupported("region test on a game with no map"));
                return Probe::Take;
            };
            let here = self.sprites[self.units[unit].flingy.sprite].pos;
            let regions = terrain.regions();
            if regions.group_at(here.x as u16, here.y as u16)
                != regions.group_at(x as u16, y as u16)
            {
                return Probe::Next;
            }
        }
        if self.units[unit].status_flags & status::FLYING != 0 || self.unit_type_fits_at(id, x, y) {
            Probe::Take
        } else {
            Probe::Next
        }
    }

    /// `larva_spawn_position_is_walkable` (1.7) for point `p` and outward offset `o`.
    fn larva_point_ok(&self, p: (i32, i32), o: (i32, i32)) -> bool {
        let [l, t, r, b] = extents(LARVA).map(i32::from);
        let (mw, mh) = self.map_size_i32();
        let unclamped =
            |(x, y): (i32, i32)| x == x.clamp(l, mw - r - 1) && y == y.clamp(t, mh - b - 33);
        let flags = |(x, y): (i32, i32)| self.world.tile_at(x, y).map(|i| self.world.flags[i]);
        let q = (p.0 + o.0, p.1 + o.1);
        unclamped(p)
            && flags(p).is_some_and(|f| f & bit::CREEP != 0)
            && unclamped(q)
            && flags(q)
                .is_some_and(|f| f & (bit::WALKABLE | bit::CREEP) != 0 && f & bit::OCCUPIED == 0)
    }

    /// `find_larva_spawn_position` (1.7): ignores units; the side with the lowest weight.
    pub(crate) fn larva_spawn_position(&self, hatchery: Slot) -> Option<Point> {
        let h = &self.units[hatchery];
        let pos = self.sprites[h.flingy.sprite].pos;
        let (x, y) = (i32::from(pos.x), i32::from(pos.y));
        let bx = self.unit_box(hatchery);
        let ext = extents(h.unit_id).map(i32::from);
        let (hw, hh) = ((ext[0] + ext[2] + 1) / 2, (ext[1] + ext[3] + 1) / 2);
        let [wl, wt, wr, wb] = h.larva_weights.map(i32::from);
        let mut best = 101;
        let mut found = None;
        let sides = [
            (wb, (x, bx.bottom + 10), (0, 22)),
            (wl, (bx.left - 10, y), (-22, 0)),
            (wr, (bx.right + 10, y), (22, 0)),
            (wt, (x, bx.top - 10), (0, -22)),
        ];
        for (weight, p, o) in sides {
            if weight < best && self.larva_point_ok(p, o) {
                best = weight;
                found = Some(p);
            }
        }
        if found.is_none() {
            let pairs = [
                (
                    wb,
                    [(x - hw, bx.bottom + 10), (x + hw, bx.bottom + 10)],
                    (0, 22),
                ),
                (
                    wl,
                    [(bx.left - 10, y - hh), (bx.left - 10, y + hh)],
                    (-22, 0),
                ),
                (
                    wr,
                    [(bx.right + 10, y - hh), (bx.right + 10, y + hh)],
                    (22, 0),
                ),
                (wt, [(x - hw, bx.top - 10), (x + hw, bx.top - 10)], (0, -22)),
            ];
            for (i, (weight, points, o)) in pairs.into_iter().enumerate() {
                // The bottom side has no weight test.
                if i != 0 && weight >= best {
                    continue;
                }
                if let Some(&p) = points.iter().find(|&&p| self.larva_point_ok(p, o)) {
                    best = weight;
                    found = Some(p);
                }
            }
        }
        found.map(|(px, py)| Point::new(px as i16, py as i16))
    }
}
