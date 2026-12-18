//! Mineral-field and resource-depot searches (`gathering.md` 2.1, 2.3).

use crate::finder::{Origin, Rect};
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::terrain::flags::bit;
use crate::vision::Elevation;

/// The patch searches' radii.
const MINERAL_RADIUS: i16 = 384;
const FREE_MINERAL_RADIUS: i16 = 256;
/// `estimate_unit_path_distance`'s answers for a different group and a failed region search.
const OTHER_GROUP: i32 = 0x7fff;
const NO_ROUTE: i32 = 0x7ffe;

/// Per-worker values hoisted across candidates in [`Game::find_mineral_field_within`].
#[derive(Clone, Copy)]
struct MineralQuery {
    wpos: Point,
    owner: u8,
    origin_elev: Elevation,
    w_region: u16,
    w_group: u16,
    radius: i32,
    free_only: bool,
}

/// Candidate mineral field passing cheap type/area checks before map and path-distance filtering.
#[derive(Clone, Copy)]
struct MineralCand {
    slot: Slot,
    pos: Point,
    dist: i32,
}

impl Game {
    /// `unit_is_within_distance_of_unit(a, b, d)`: the gap between the collision
    /// boxes, each with right and bottom + 1. A turret measures from its base unit's box.
    pub(crate) fn units_within(&self, a: Slot, b: Slot, d: i32) -> bool {
        let a = if crate::collision::is_subunit_type(self.units[a].unit_id) {
            self.units[a].subunit
        } else {
            a
        };
        let (p, q) = (self.unit_box(a), self.unit_box(b));
        let gap = |l1: i32, r1: i32, l2: i32, r2: i32| (l2 - (r1 + 1)).max(l1 - (r2 + 1)).max(0);
        let dx = gap(p.left, p.right, q.left, q.right);
        let dy = gap(p.top, p.bottom, q.top, q.bottom);
        (approximate_distance(dx, dy) as u32) <= d as u32
    }

    /// `find_mineral_field_near_point` (`free_only` false, radius 384) and
    /// `find_mineral_field_without_active_gatherer_near_point` (radius 256), human callers.
    pub(crate) fn find_mineral_field(
        &mut self,
        worker: Slot,
        origin: Point,
        free_only: bool,
    ) -> Option<Slot> {
        let r = if free_only {
            FREE_MINERAL_RADIUS
        } else {
            MINERAL_RADIUS
        };
        self.find_mineral_field_within(worker, origin, free_only, r, false)
    }

    /// The computer AI's `find_mineral_field_without_active_gatherer_near_point`
    /// (`computer-ai-towns.md` 3.6): radius 512 when it avoids fields a computer worker already
    /// marked, else 256; the mark is tested only for a computer's worker.
    pub(crate) fn find_ai_mineral_field(
        &mut self,
        worker: Slot,
        origin: Point,
        avoid_ai_used: bool,
    ) -> Option<Slot> {
        let r = if avoid_ai_used {
            0x200
        } else {
            FREE_MINERAL_RADIUS
        };
        self.find_mineral_field_within(worker, origin, true, r, avoid_ai_used)
    }

    /// Whether `finder.nearest(origin, area, ...)` is guaranteed to visit `cand` before any
    /// cursor that could reach it is killed, assuming every other accepted candidate has distance
    /// at least `min_other_dist` (with `min_other_dist <= init_best`).
    #[inline]
    fn guaranteed_nearest_reached(
        &self,
        origin: Origin,
        area: Rect,
        cand: Slot,
        min_other_dist: i32,
        extent: [i32; 4],
    ) -> bool {
        let Some(cb) = self.finder.stored_box(cand) else {
            return false;
        };
        let o = [i32::from(origin.x), i32::from(origin.y)];
        let eff_lo = [
            i32::from(area.left).max(o[0] - min_other_dist),
            i32::from(area.top).max(o[1] - min_other_dist),
        ];
        let eff_hi = [
            i32::from(area.right).min(o[0] + min_other_dist),
            i32::from(area.bottom).min(o[1] + min_other_dist),
        ];
        let (fwd_after, back_before) = match origin.unit.and_then(|u| self.finder.stored_box(u)) {
            Some(ub) => ([ub.left, ub.top], [ub.right, ub.bottom]),
            None => ([o[0] - 1, o[1] - 1], [o[0], o[1]]),
        };
        let edges = [[cb.left, cb.right], [cb.top, cb.bottom]];
        for axis in 0..2 {
            let [lo_e, hi_e] = edges[axis];
            if (lo_e > fwd_after[axis] && lo_e + extent[axis] < eff_hi[axis])
                || (hi_e > fwd_after[axis] && hi_e + extent[axis] < eff_hi[axis])
                || (hi_e < back_before[axis] && hi_e - extent[axis + 2] >= eff_lo[axis])
                || (lo_e < back_before[axis] && lo_e - extent[axis + 2] >= eff_lo[axis])
            {
                return true;
            }
        }
        false
    }

    fn find_mineral_field_within(
        &mut self,
        worker: Slot,
        origin: Point,
        free_only: bool,
        r: i16,
        avoid_ai_used: bool,
    ) -> Option<Slot> {
        let fields: i32 = (0xb0..=0xb2)
            .map(|t| self.players.completed.by_type[t][11])
            .sum();
        if fields <= 0 {
            return None;
        }
        let area = Rect::new(
            origin.x.wrapping_sub(r),
            origin.y.wrapping_sub(r),
            origin.x.wrapping_add(r),
            origin.y.wrapping_add(r),
        );
        let o = Origin {
            x: origin.x,
            y: origin.y,
            unit: None,
        };
        let mut accepted = self.query.take();
        self.finder.area_query(area, &mut accepted);
        let avoid = avoid_ai_used
            && self.players.kinds[usize::from(self.units[worker].player)]
                == crate::setup::player_kind::COMPUTER;
        let (ox, oy) = (i32::from(origin.x), i32::from(origin.y));
        let (lo_x, lo_y) = (i32::from(area.left), i32::from(area.top));
        let (hi_x, hi_y) = (i32::from(area.right), i32::from(area.bottom));
        let init_best =
            approximate_distance((hi_x - ox).max(ox - lo_x), (hi_y - oy).max(oy - lo_y));

        const MAX_FAST: usize = 32;
        let mut cands = [MineralCand {
            slot: Slot::NONE,
            pos: Point::default(),
            dist: 0,
        }; MAX_FAST];
        let mut n = 0usize;
        let mut overflow = false;
        for &c in &accepted {
            let cu = &self.units[c];
            if !crate::command::is_mineral_field(cu.unit_id.0) {
                continue;
            }
            if free_only && cu.resource.has_awaiting_workers != 0 {
                continue;
            }
            if avoid && cu.ai_used_resource != 0 {
                continue;
            }
            let cpos = self.unit_pos(c);
            let (cx, cy) = (i32::from(cpos.x), i32::from(cpos.y));
            if cx < lo_x || cx >= hi_x || cy < lo_y || cy >= hi_y {
                continue;
            }
            let dist = approximate_distance(cx - ox, cy - oy);
            if dist >= init_best {
                continue;
            }
            if n == MAX_FAST {
                overflow = true;
                break;
            }
            cands[n] = MineralCand {
                slot: c,
                pos: cpos,
                dist,
            };
            n += 1;
        }
        let wpos = self.unit_pos(worker);
        let owner = self.units[worker].player;
        let query = |g: &Self, (w_region, w_group): (u16, u16)| MineralQuery {
            wpos,
            owner,
            origin_elev: g.elevation_at(origin),
            w_region,
            w_group,
            radius: i32::from(r),
            free_only,
        };
        let Some(worker_region) = self.world.terrain().map(|t| {
            let reg = t.regions();
            let wr = reg.region_at(wpos.x as u16, wpos.y as u16);
            (wr, reg.regions()[usize::from(wr)].group)
        }) else {
            self.query.give(accepted);
            // Without terrain the full filter accepts no field: its path estimate is out of
            // range. The reference reads neither region field of the query.
            #[cfg(debug_assertions)]
            self.assert_mineral_nearest(o, area, avoid, query(self, (0, 0)), None);
            return None;
        };
        if !overflow && n == 0 {
            self.query.give(accepted);
            // The nearest search starts at `init_best` and takes only a closer field inside the
            // square, so with no field passing those tests it finds none.
            #[cfg(debug_assertions)]
            self.assert_mineral_nearest(o, area, avoid, query(self, worker_region), None);
            return None;
        }
        let q = query(self, worker_region);
        if !overflow {
            self.query.give(accepted);
            for i in 1..n {
                let key = cands[i];
                let mut j = i;
                while j > 0 && cands[j - 1].dist > key.dist {
                    cands[j] = cands[j - 1];
                    j -= 1;
                }
                cands[j] = key;
            }
            debug_assert!(self.finder_extent_holds());
            let extent = self.finder.extent();
            let max_path = 2 * q.radius;
            let mut best_cand: Option<MineralCand> = None;
            let mut kept = [Slot::NONE; MAX_FAST];
            let mut n_kept = 0usize;
            for (idx, &cand) in cands[..n].iter().enumerate() {
                if n_kept == 1
                    && let Some(best) = best_cand
                    && cand.dist > best.dist
                    && self.guaranteed_nearest_reached(o, area, best.slot, cand.dist, extent)
                {
                    #[cfg(debug_assertions)]
                    self.assert_mineral_nearest(o, area, avoid, q, Some(best.slot));
                    return Some(best.slot);
                }
                let Some(c_region) = self.mineral_map_checks(cand.slot, cand.pos, q) else {
                    continue;
                };
                let ok = if c_region == q.w_region {
                    approximate_distance(
                        i32::from(q.wpos.x) - i32::from(cand.pos.x),
                        i32::from(q.wpos.y) - i32::from(cand.pos.y),
                    ) <= max_path
                } else {
                    self.estimate_path_distance_regions(cand.pos, q.wpos, c_region, q.w_region)
                        <= max_path
                };
                if ok {
                    if best_cand.is_none() {
                        best_cand = Some(cand);
                        if idx + 1 == n
                            && self
                                .guaranteed_nearest_reached(o, area, cand.slot, init_best, extent)
                        {
                            #[cfg(debug_assertions)]
                            self.assert_mineral_nearest(o, area, avoid, q, Some(cand.slot));
                            return Some(cand.slot);
                        }
                    }
                    kept[n_kept] = cand.slot;
                    n_kept += 1;
                }
            }
            if n_kept == 0 {
                #[cfg(debug_assertions)]
                self.assert_mineral_nearest(o, area, avoid, q, None);
                return None;
            }
            if let Some(best) = best_cand
                && n_kept == 1
                && self.guaranteed_nearest_reached(o, area, best.slot, init_best, extent)
            {
                #[cfg(debug_assertions)]
                self.assert_mineral_nearest(o, area, avoid, q, Some(best.slot));
                return Some(best.slot);
            }
            let best = self.nearest_among_slice(o, area, extent, &kept[..n_kept]);
            #[cfg(debug_assertions)]
            self.assert_mineral_nearest(o, area, avoid, q, best);
            return best;
        }
        self.find_mineral_field_overflow(o, area, avoid, q, accepted)
    }

    #[cfg(debug_assertions)]
    fn assert_mineral_nearest(
        &mut self,
        o: Origin,
        area: Rect,
        avoid: bool,
        q: MineralQuery,
        got: Option<Slot>,
    ) {
        let mut verify = self.query.take();
        self.finder.area_query(area, &mut verify);
        verify.retain(|&c| {
            let cu = &self.units[c];
            if !crate::command::is_mineral_field(cu.unit_id.0)
                || (q.free_only && cu.resource.has_awaiting_workers != 0)
                || (avoid && cu.ai_used_resource != 0)
            {
                return false;
            }
            let cpos = self.unit_pos(c);
            let explored = self
                .world
                .tile_at(i32::from(cpos.x), i32::from(cpos.y))
                .is_some_and(|i| self.world.tile_flag(i) & (1 << (8 + q.owner)) == 0);
            explored
                && q.origin_elev == self.elevation_at(cpos)
                && !self.border_fully_occupied(c)
                && self.estimate_path_distance(cpos, q.wpos) <= 2 * q.radius
        });
        let pos = |u: Slot| {
            let p = self.unit_pos(u);
            (p.x, p.y)
        };
        let expected = self.finder.nearest(o, area, pos, |c| verify.contains(&c));
        self.query.give(verify);
        debug_assert_eq!(got, expected);
    }

    #[cold]
    #[inline(never)]
    fn nearest_among_slice(
        &self,
        o: Origin,
        area: Rect,
        extent: [i32; 4],
        slice: &[Slot],
    ) -> Option<Slot> {
        let pos = |u: Slot| {
            let p = self.unit_pos(u);
            (p.x, p.y)
        };
        let accept = |c: Slot| slice.contains(&c);
        let best = self
            .finder
            .nearest_among(o, area, pos, slice.iter().copied(), extent, accept);
        debug_assert_eq!(best, self.finder.nearest(o, area, pos, accept));
        best
    }

    #[cold]
    #[inline(never)]
    fn find_mineral_field_overflow(
        &mut self,
        o: Origin,
        area: Rect,
        avoid: bool,
        q: MineralQuery,
        mut accepted: Vec<Slot>,
    ) -> Option<Slot> {
        accepted.retain(|&c| {
            (!avoid || self.units[c].ai_used_resource == 0) && self.mineral_filter(c, q)
        });
        if accepted.is_empty() {
            self.query.give(accepted);
            return None;
        }
        debug_assert!(self.finder_extent_holds());
        let extent = self.finder.extent();
        let best = self.nearest_among_slice(o, area, extent, &accepted);
        self.query.give(accepted);
        #[cfg(debug_assertions)]
        self.assert_mineral_nearest(o, area, avoid, q, best);
        best
    }

    /// Per-candidate map checks for [`Self::find_mineral_field_within`]: exploration, elevation,
    /// pathing region group, and unoccupied border. Shares one tile index and terrain lookup.
    #[inline]
    fn mineral_map_checks(&self, c: Slot, cpos: Point, q: MineralQuery) -> Option<u16> {
        let (cx, cy) = (i32::from(cpos.x), i32::from(cpos.y));
        let tile = self.world.tile_at(cx, cy)?;
        if self.world.tile_flag(tile) & (1 << (8 + q.owner)) != 0 {
            return None;
        }
        let t = self.world.terrain()?;
        if q.origin_elev != Elevation::at(t.tileset(), t.megatiles()[tile], cx, cy) {
            return None;
        }
        let reg = t.regions();
        let c_region = reg.region_at(cpos.x as u16, cpos.y as u16);
        if reg.regions()[usize::from(c_region)].group != q.w_group {
            return None;
        }
        if self.border_fully_occupied_at(c, cpos) {
            return None;
        }
        Some(c_region)
    }

    /// `mineral_field_point_filter`, with the free test of the second search.
    fn mineral_filter(&mut self, c: Slot, q: MineralQuery) -> bool {
        let cu = &self.units[c];
        if !crate::command::is_mineral_field(cu.unit_id.0) {
            return false;
        }
        if q.free_only && cu.resource.has_awaiting_workers != 0 {
            return false;
        }
        let cpos = self.unit_pos(c);
        let Some(t) = self.world.terrain() else {
            return false;
        };
        let reg = t.regions();
        let c_region = reg.region_at(cpos.x as u16, cpos.y as u16);
        if reg.regions()[usize::from(c_region)].group != q.w_group {
            return false;
        }
        let explored = self
            .world
            .tile_at(i32::from(cpos.x), i32::from(cpos.y))
            .is_some_and(|i| self.world.tile_flag(i) & (1 << (8 + q.owner)) == 0);
        if !explored || q.origin_elev != self.elevation_at(cpos) || self.border_fully_occupied(c) {
            return false;
        }
        self.estimate_path_distance_regions(cpos, q.wpos, c_region, q.w_region) <= 2 * q.radius
    }

    /// `unit_collision_border_samples_all_have_flag_27`. The sample counts are
    /// the collision width and height (`left + right + 1`, `top + bottom + 1`) over 32: two
    /// columns above and below a mineral field and one row at each side. The samples index the
    /// flat tile array without a column bound, as the game does.
    pub(super) fn border_fully_occupied(&self, unit: Slot) -> bool {
        self.border_fully_occupied_at(unit, self.unit_pos(unit))
    }

    #[inline]
    fn border_fully_occupied_at(&self, unit: Slot, pos: Point) -> bool {
        let [bl, bt, br, bb] =
            broodling_rules::generated::units::BOUNDS[self.units[unit].unit_id.index()];
        let (px, py) = (i32::from(pos.x), i32::from(pos.y));
        let (b_left, b_top, b_right, b_bottom) = (
            px - i32::from(bl),
            py - i32::from(bt),
            px + i32::from(br),
            py + i32::from(bb),
        );
        let (w, h) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        let (l, t, r, btm) = (b_left / 32, b_top / 32, b_right / 32, b_bottom / 32);
        // `unit_collision_width` / `_height`: the inclusive box's size.
        let nw = (b_right - b_left + 1) / 32;
        let nh = (b_bottom - b_top + 1) / 32;
        let occupied = |x: i32, y: i32| {
            usize::try_from(y * w + x)
                .ok()
                .and_then(|i| self.world.flags.get(i))
                .is_some_and(|f| f & bit::OCCUPIED != 0)
        };
        let above = (t - 1).max(0);
        let below = (btm + 1).min(h - 1);
        let left = (l - 1).max(0);
        let right = (r + 1).min(w - 1);
        (l..l + nw).all(|x| occupied(x, above) && occupied(x, below))
            && (t..t + nh).all(|y| occupied(left, y) && occupied(right, y))
    }

    /// `get_terrain_elevation_at_position`.
    pub(crate) fn elevation_at(&self, p: Point) -> Elevation {
        let Some(t) = self.world.terrain() else {
            return Elevation::Low;
        };
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        let m = self.world.tile_at(x, y).map_or(0, |i| t.megatiles()[i]);
        Elevation::at(t.tileset(), m, x, y)
    }

    /// `estimate_unit_path_distance`: the straight distance for a unit without
    /// the ground pathing flag, else the estimate from its position.
    pub(crate) fn estimate_unit_path_distance(&mut self, unit: Slot, to: Point) -> i32 {
        let from = self.unit_pos(unit);
        if self.units[unit].pathing_flags & 1 == 0 {
            return approximate_distance(
                i32::from(to.x) - i32::from(from.x),
                i32::from(to.y) - i32::from(from.y),
            );
        }
        self.estimate_path_distance(from, to)
    }

    /// `estimate_unit_path_distance(unit at from, to)` for a ground pather.
    fn estimate_path_distance(&mut self, from: Point, to: Point) -> i32 {
        let Some(t) = self.world.terrain() else {
            return OTHER_GROUP;
        };
        let regions = t.regions();
        let fr = regions.region_at(from.x as u16, from.y as u16);
        let tr = regions.region_at(to.x as u16, to.y as u16);
        self.estimate_path_distance_regions(from, to, fr, tr)
    }

    /// [`Self::estimate_path_distance`] when both endpoints' regions are already known.
    fn estimate_path_distance_regions(&mut self, from: Point, to: Point, fr: u16, tr: u16) -> i32 {
        let Some(t) = self.world.terrain_arc() else {
            return OTHER_GROUP;
        };
        let regions = t.regions();
        let group = |r: u16| regions.regions()[usize::from(r)].group;
        if group(fr) != group(tr) {
            return OTHER_GROUP;
        }
        let direct = approximate_distance(
            i32::from(to.x) - i32::from(from.x),
            i32::from(to.y) - i32::from(from.y),
        );
        if fr == tr {
            return direct;
        }
        let Some(searcher) = self.searcher.as_mut() else {
            return NO_ROUTE;
        };
        let Some(route) = searcher.regions.search_between(regions, fr, tr, from, to) else {
            return NO_ROUTE;
        };
        let path = route.as_slice();
        if path.len() <= 2 {
            return direct;
        }
        // Three regions or more: the sum of the steps between consecutive region centers, each
        // `get_pathing_region_center_point` (the stored center `>> 8`), in route
        // order (`estimate_unit_path_distance`).
        let center = |r: u16| {
            let c = regions.regions()[usize::from(r)].center;
            ((c[0] >> 8) as i32, (c[1] >> 8) as i32)
        };
        path.windows(2)
            .map(|w| {
                let (a, b) = (center(w[0]), center(w[1]));
                approximate_distance(b.0 - a.0, b.1 - a.1)
            })
            .sum()
    }

    /// `find_nearest_reachable_resource_depot_for_worker`.
    pub(crate) fn find_depot(&mut self, worker: Slot) -> Option<Slot> {
        let owner = self.units[worker].player;
        let p = usize::from(owner);
        let any: i32 = [0x83, 0x9a, 0x6a, 0x84, 0x85]
            .iter()
            .map(|&t| self.players.completed.by_type[t][p])
            .sum();
        if any <= 0 {
            return None;
        }
        let (w, h) = self.map_size_i32();
        let area = Rect::new(0, 0, w as i16, h as i16);
        let wpos = self.unit_pos(worker);
        let o = Origin {
            x: wpos.x,
            y: wpos.y,
            unit: Some(worker),
        };
        let (ox, oy) = (i32::from(wpos.x), i32::from(wpos.y));
        let init_best = approximate_distance((w - ox).max(ox), (h - oy).max(oy));
        let group = |q: Point| {
            self.world
                .terrain()
                .map(|t| t.regions().group_at(q.x as u16, q.y as u16))
        };
        let wg = group(wpos);
        // Scan the depot-type bitset directly and return immediately when the closest depot is
        // strictly unique and provably reached by at least one cursor, avoiding `nearest_among`'s
        // stack event buffer and sort.
        debug_assert!(self.units.type_index_agrees());
        debug_assert!(self.finder_extent_holds());
        let mut best_slot = Slot::NONE;
        let mut best_dist = init_best;
        let mut second_dist = init_best;
        for c in self.units.kind_slots(crate::unit::TypeKind::Depot) {
            if c == worker
                || self.units[c].player != owner
                || !self.is_active_town_hall(c)
                || self.finder.stored_box(c).is_none()
            {
                continue;
            }
            let cpos = self.unit_pos(c);
            let (cx, cy) = (i32::from(cpos.x), i32::from(cpos.y));
            if cx < 0 || cx >= w || cy < 0 || cy >= h || group(cpos) != wg {
                continue;
            }
            let d = approximate_distance(cx - ox, cy - oy);
            if d < best_dist {
                second_dist = best_dist;
                best_dist = d;
                best_slot = c;
            } else if d < second_dist {
                second_dist = d;
            }
        }
        if best_slot.is_none() {
            return None;
        }
        let extent = self.finder.extent();
        if best_dist < second_dist
            && self.guaranteed_nearest_reached(o, area, best_slot, second_dist, extent)
        {
            #[cfg(debug_assertions)]
            debug_assert_eq!(
                Some(best_slot),
                self.find_depot_slow(o, area, owner, wg, extent)
            );
            return Some(best_slot);
        }
        self.find_depot_slow(o, area, owner, wg, extent)
    }

    #[cold]
    #[inline(never)]
    fn find_depot_slow(
        &self,
        o: Origin,
        area: Rect,
        owner: u8,
        wg: Option<u16>,
        extent: [i32; 4],
    ) -> Option<Slot> {
        let pos = |u: Slot| {
            let q = self.unit_pos(u);
            (q.x, q.y)
        };
        let accept = |c: Slot| {
            self.units[c].player == owner
                && self.is_active_town_hall(c)
                && self.world.terrain().map(|t| {
                    let q = self.unit_pos(c);
                    t.regions().group_at(q.x as u16, q.y as u16)
                }) == wg
        };
        let found = self.finder.nearest_among(
            o,
            area,
            pos,
            self.units.kind_slots(crate::unit::TypeKind::Depot),
            extent,
            accept,
        );
        debug_assert_eq!(found, self.finder.nearest(o, area, pos, accept));
        found
    }
}

#[cfg(test)]
mod tests {
    use crate::list::Slot;
    use broodling_rules::UnitId;

    const SCV: u16 = 0x07;
    const MINERAL: u16 = 0xb0;

    /// A game holding a player 0 SCV at (600, 600) and `fields` mineral fields of player 11, each
    /// at `place(i)`, stepped `frames` frames so the SCV explores around it.
    fn fields_game(
        terrain: bool,
        fields: usize,
        place: impl Fn(usize) -> (i16, i16),
        frames: usize,
    ) -> (crate::game::Game, Slot) {
        let mut g = if terrain {
            crate::testkit::island_game()
        } else {
            crate::testkit::game()
        };
        g.ai = None;
        g.players.kinds[11] = crate::setup::player_kind::NEUTRAL;
        let scv = g.create_unit(UnitId(SCV), 600, 600, 0).expect("scv");
        g.complete_unit_without_placement(scv);
        for i in 0..fields {
            let (x, y) = place(i);
            let m = g.create_unit(UnitId(MINERAL), x, y, 11).expect("mineral");
            g.complete_unit_without_placement(m);
        }
        for _ in 0..frames {
            g.step_frame(&[]);
        }
        (g, scv)
    }

    /// The searches that return before sorting their candidates answer as the full search does
    /// (debug builds assert it on each return path).
    #[test]
    fn early_returns_answer_as_the_full_search() {
        let (mut g, scv) = fields_game(false, 1, |_| (640, 600), 0);
        assert_eq!(
            g.find_mineral_field(scv, crate::geom::Point::new(600, 600), false),
            None
        );
        let (mut g, scv) = fields_game(true, 1, |_| (1400, 600), 4);
        assert_eq!(
            g.find_mineral_field(scv, crate::geom::Point::new(600, 600), false),
            None
        );
    }

    /// More candidates than the sort holds take the overflow search, which answers as the full
    /// search does.
    #[test]
    fn many_fields_answer_as_the_full_search() {
        let (mut g, scv) = fields_game(true, 40, |i| (440 + 8 * i as i16, 520), 4);
        let got = g.find_mineral_field(scv, crate::geom::Point::new(600, 600), false);
        assert!(got.is_some(), "a field is found");
    }
}
