//! Group movement (`commands.md` 4.1): one preparation over the whole selection, then a
//! destination per unit, so no unit's new order moves another's point.

use crate::game::{Game, Inexact};
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::path::Extents;
use crate::path::adjust::adjust_to_walkable;
use crate::path::step::type_fits;
use broodling_rules::generated::units;

/// The flags `prepare_command_selection_movement` sets.
mod flag {
    pub const OFFSET_X: u8 = 0x1;
    pub const OFFSET_Y: u8 = 0x2;
    pub const INSIDE: u8 = 0x4;
    pub const GROUND: u8 = 0x8;
}

/// The prepared group movement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct GroupMove {
    pub requested: Point,
    /// The requested point after the walkability adjustment (ground pathers aim at this).
    pub adjusted: Point,
    pub offset: Point,
    pub flags: u8,
}

/// A unit type's extents.
pub(crate) fn extents(id: broodling_rules::UnitId) -> Extents {
    let [l, t, r, b] = units::BOUNDS[id.index()];
    Extents::new(l, t, r, b)
}

/// The integer square root `trunc(sqrt(v))` the game computes in double precision.
fn isqrt(v: i64) -> i32 {
    if v <= 0 {
        return 0;
    }
    let mut r = (v as f64).sqrt() as i64;
    while r * r > v {
        r -= 1;
    }
    while (r + 1) * (r + 1) <= v {
        r += 1;
    }
    r as i32
}

impl Game {
    /// `prepare_command_selection_movement`.
    pub(crate) fn prepare_group_move(
        &mut self,
        selection: &[Slot],
        requested: Point,
        allow_adjust: bool,
    ) -> GroupMove {
        let mut g = GroupMove {
            requested,
            adjusted: requested,
            ..GroupMove::default()
        };
        let (mut sx, mut sy, mut area) = (0i64, 0i64, 0i64);
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (i32::MAX, i32::MAX, 0i32, 0i32);
        let mut ground = false;
        let mut k = 0u32;
        let mut first = Slot::NONE;
        for &u in selection {
            let s = self.units[u].flingy.sprite;
            if s.is_none() {
                continue;
            }
            if first.is_none() {
                first = u;
            }
            let p = self.sprites[s].pos;
            let (x, y) = (i32::from(p.x), i32::from(p.y));
            k += 1;
            sx += i64::from(x);
            sy += i64::from(y);
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            let e = extents(self.units[u].unit_id);
            area += i64::from(e.left + e.right + 1) * i64::from(e.top + e.bottom + 1);
            ground |= self.units[u].pathing_flags & 1 != 0;
        }
        if k == 0 {
            return g;
        }
        let size = isqrt(2 * area);
        let centre = Point::new((sx as u32 / k) as u16 as i16, (sy as u32 / k) as u16 as i16);
        let (w, h) = self.map_size_i32();
        if ground && allow_adjust {
            // `adjust_unit_position_to_walkable_pathing` from the unit's own
            // position with its extents, or `adjust_sized_position_to_walkable_pathing`
            // from the centre with a `size` box.
            let (fits, origin, bounds) = if k == 1 {
                let e = extents(self.units[first].unit_id);
                let at = self.sprites[self.units[first].flingy.sprite].pos;
                (self.terrain_fits(e, g.adjusted), at, e)
            } else {
                let half = (size / 2) as i16;
                let rest = (size - size / 2) as i16;
                let e = Extents::new(half, half, rest, rest);
                (self.sized_box_fits(g.adjusted, size, w, h), centre, e)
            };
            if !fits {
                match (self.world.terrain_arc(), self.searcher.as_deref_mut()) {
                    (Some(t), Some(s)) => {
                        g.adjusted =
                            adjust_to_walkable(&t, &mut s.regions, origin, g.adjusted, bounds);
                    }
                    _ => self.mark_inexact(Inexact::Unsupported("pathing on a game with no map")),
                }
            }
            g.adjusted = Point::new(
                g.adjusted.x.clamp(0, (w - 1) as i16),
                g.adjusted.y.clamp(0, (h - 1) as i16),
            );
        }
        if k >= 2 {
            let (rx, ry) = (i32::from(requested.x), i32::from(requested.y));
            if (min_x..=max_x).contains(&rx) && (min_y..=max_y).contains(&ry) {
                g.flags |= flag::INSIDE;
            } else {
                let limit = if ground {
                    g.flags |= flag::GROUND;
                    0xc0
                } else {
                    0x100
                };
                if max_x - min_x <= limit && max_y - min_y <= limit {
                    g.offset = Point::new(
                        requested.x.wrapping_sub(centre.x),
                        requested.y.wrapping_sub(centre.y),
                    );
                    g.flags |= flag::OFFSET_X | flag::OFFSET_Y;
                }
            }
        }
        g
    }

    /// `unit_type_can_fit_at_position` with the map's terrain.
    fn terrain_fits(&self, e: Extents, p: Point) -> bool {
        self.world.terrain().is_some_and(|t| type_fits(t, e, p))
    }

    /// The fit test of `adjust_sized_position_to_walkable_pathing`.
    fn sized_box_fits(&self, p: Point, size: i32, w: i32, h: i32) -> bool {
        let Some(t) = self.world.terrain() else {
            return false;
        };
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        let half = size / 2;
        if x - half < 0 || x - half + size >= w || y - half < 0 || y - half + size >= h {
            return false;
        }
        let near = ((size - 1) / 2) as i16;
        let far = (size - size / 2 - 1) as i16;
        t.is_walkable(p.x as u16, p.y as u16)
            && t.contours().box_is_clear(p.x, p.y, [near, near, far, far])
    }

    /// `compute_command_selection_unit_destination`.
    pub(crate) fn group_destination(&self, g: &GroupMove, unit: Slot) -> Point {
        let u = &self.units[unit];
        let ground = u.pathing_flags & 1 != 0;
        let r = if ground { g.adjusted } else { g.requested };
        let p = self.sprites[u.flingy.sprite].pos;
        let mut d = g.requested;
        if g.flags & flag::INSIDE != 0 {
            d.x = p.x.clamp(r.x.wrapping_sub(32), r.x.wrapping_add(32));
            d.y = p.y.clamp(r.y.wrapping_sub(32), r.y.wrapping_add(32));
        } else {
            if g.flags & flag::OFFSET_X != 0 {
                d.x = p.x.wrapping_add(g.offset.x);
            }
            if g.flags & flag::OFFSET_Y != 0 {
                d.y = p.y.wrapping_add(g.offset.y);
            }
        }
        let e = extents(u.unit_id);
        let (w, h) = self.map_size_i32();
        let (x, y) = (i32::from(d.x), i32::from(d.y));
        let x = if x < i32::from(e.left) {
            i32::from(e.left)
        } else if x >= w - i32::from(e.right) {
            w - i32::from(e.right) - 1
        } else {
            x
        };
        let y = if y < i32::from(e.top) {
            i32::from(e.top)
        } else if y >= h - i32::from(e.bottom) - 32 {
            h - i32::from(e.bottom) - 33
        } else {
            y
        };
        let d = Point::new(x as i16, y as i16);
        if !ground {
            return d;
        }
        let Some(t) = self.world.terrain() else {
            return d;
        };
        let regions = t.regions();
        let home = regions.region_at(r.x as u16, r.y as u16);
        let accepts = |q: Point| {
            if !type_fits(t, e, q) {
                return false;
            }
            let region = regions.region_at(q.x as u16, q.y as u16);
            region == home || regions.ground_neighbours(home).contains(&region)
        };
        if accepts(d) {
            return d;
        }
        let dist = match approximate_distance(i32::from(r.x) - x, i32::from(r.y) - y) {
            0 => 1,
            n => n,
        };
        let step = if dist >= 8 { dist / 4 } else { dist }.min(16);
        let mut s = step;
        while s <= dist {
            let probe = Point::new(
                (x + (i32::from(r.x) - x) * s / dist) as i16,
                (y + (i32::from(r.y) - y) * s / dist) as i16,
            );
            if accepts(probe) {
                return probe;
            }
            s += step;
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::isqrt;

    #[test]
    fn isqrt_truncates() {
        assert_eq!(isqrt(0), 0);
        assert_eq!(isqrt(8), 2);
        assert_eq!(isqrt(9), 3);
        // Four SCVs: 4 * 23 * 23 * 2.
        assert_eq!(isqrt(4 * 23 * 23 * 2), 65);
    }
}
