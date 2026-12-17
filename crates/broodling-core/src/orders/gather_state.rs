//! Gathering state (`gathering.md` 1.5, 2.1, 2.3, 2.4): claiming a resource and its waiting
//! list, the patch and depot searches, extraction and deposit.

use super::gather::gid;
use crate::finder::Origin;
use crate::finder::Rect;
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::sprite::{Placement, image_flags};
use crate::terrain::flags::bit;
use crate::timers::is_disabled;
use crate::vision::Elevation;
use broodling_rules::ImageId;
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;

/// The patch searches' radii.
const MINERAL_RADIUS: i16 = 384;
const FREE_MINERAL_RADIUS: i16 = 256;
/// `estimate_unit_path_distance`'s answers for a different group and a failed region search.
const OTHER_GROUP: i32 = 0x7fff;
const NO_ROUTE: i32 = 0x7ffe;

/// The amount animation of a mineral field (`map-init.md` 3.8 thresholds).
pub(crate) const fn mineral_animation(amount: u16) -> u8 {
    if amount >= 750 {
        0x14
    } else if amount >= 500 {
        0x0f
    } else if amount >= 250 {
        0x0e
    } else {
        0x0d
    }
}

/// What extraction takes from a resource holding `amount`: the amount left, the cargo, and
/// whether the resource is used up (a mineral field dies).
pub(crate) const fn extraction(amount: u16, mineral: bool) -> (u16, u8, bool) {
    if amount >= 8 {
        (amount - 8, 8, mineral && amount == 8)
    } else if mineral {
        (amount, amount as u8, true)
    } else {
        (0, 2, false)
    }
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
        // The filter is pure, so it is evaluated up front for every candidate the finder can
        // offer and looked up during the search (no allocation: the query scratch is reused).
        let mut accepted = self.query.take();
        self.finder.area_query(area, &mut accepted);
        let avoid = avoid_ai_used
            && self.players.kinds[usize::from(self.units[worker].player)]
                == crate::setup::player_kind::COMPUTER;
        accepted.retain(|&c| {
            (!avoid || self.units[c].ai_used_resource == 0)
                && self.mineral_filter(c, worker, origin, i32::from(r), free_only)
        });
        let pos = |u: Slot| {
            let p = self.unit_pos(u);
            (p.x, p.y)
        };
        let accept = |c: Slot| accepted.contains(&c);
        debug_assert!(self.finder_extent_holds());
        let extent = self.finder.extent();
        let best =
            self.finder
                .nearest_among(o, area, pos, accepted.iter().copied(), extent, accept);
        debug_assert_eq!(best, self.finder.nearest(o, area, pos, accept));
        self.query.give(accepted);
        best
    }

    /// `mineral_field_point_filter`, with the free test of the second search.
    fn mineral_filter(&mut self, c: Slot, w: Slot, origin: Point, r: i32, free_only: bool) -> bool {
        let cu = &self.units[c];
        if !crate::command::is_mineral_field(cu.unit_id.0) {
            return false;
        }
        if free_only && cu.resource.has_awaiting_workers != 0 {
            return false;
        }
        if self.border_fully_occupied(c) {
            return false;
        }
        let cpos = self.unit_pos(c);
        let Some(t) = self.world.terrain() else {
            return false;
        };
        let regions = t.regions();
        let wpos = self.unit_pos(w);
        if regions.group_at(wpos.x as u16, wpos.y as u16)
            != regions.group_at(cpos.x as u16, cpos.y as u16)
        {
            return false;
        }
        if self.elevation_at(origin) != self.elevation_at(cpos) {
            return false;
        }
        let owner = self.units[w].player;
        let explored = self
            .world
            .tile_at(i32::from(cpos.x), i32::from(cpos.y))
            .is_some_and(|i| self.world.flags[i] & (1 << (8 + owner)) == 0);
        if !explored {
            return false;
        }
        self.estimate_path_distance(cpos, wpos) <= 2 * r
    }

    /// `unit_collision_border_samples_all_have_flag_27`. The sample counts are
    /// the collision width and height (`left + right + 1`, `top + bottom + 1`) over 32: two
    /// columns above and below a mineral field and one row at each side. The samples index the
    /// flat tile array without a column bound, as the game does.
    fn border_fully_occupied(&self, unit: Slot) -> bool {
        let b = self.unit_box(unit);
        let (w, h) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        let (l, t, r, btm) = (b.left / 32, b.top / 32, b.right / 32, b.bottom / 32);
        // `unit_collision_width` / `_height`: the inclusive box's size.
        let nw = (b.right - b.left + 1) / 32;
        let nh = (b.bottom - b.top + 1) / 32;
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
        let Some(t) = self.world.terrain_arc() else {
            return OTHER_GROUP;
        };
        let regions = t.regions();
        let (fr, tr) = (
            regions.region_at(from.x as u16, from.y as u16),
            regions.region_at(to.x as u16, to.y as u16),
        );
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
        let Some(route) = searcher.regions.search(regions, from, to) else {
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
        let p = usize::from(self.units[worker].player);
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
        let pos = |u: Slot| {
            let q = self.unit_pos(u);
            (q.x, q.y)
        };
        let group = |q: Point| {
            self.world
                .terrain()
                .map(|t| t.regions().group_at(q.x as u16, q.y as u16))
        };
        let wg = group(wpos);
        let owner = self.units[worker].player;
        let accept = |c: Slot| {
            self.is_active_town_hall(c)
                && self.units[c].player == owner
                && group(self.unit_pos(c)) == wg
        };
        // An active town hall has a resource depot type, so the depot-type slots hold every
        // unit the filter can accept.
        debug_assert!(self.units.type_index_agrees());
        debug_assert!(self.finder_extent_holds());
        let extent = self.finder.extent();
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

    /// `resume_waiting_worker_gathering_if_resource_idle(W)`, as a disable ends: a
    /// worker waiting at a resource no one holds (its holder left while the waiter was disabled,
    /// which `release_resource` skips) leaves the queue, drops its queued 0x59 and takes it.
    pub(crate) fn resume_waiting_worker(&mut self, w: Slot) {
        let u = &self.units[w];
        let r = u.worker.harvest_target;
        if crate::timers::is_disabled(u)
            || r.is_none()
            || broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS
                [self.units[r].unit_id.index()]
                & special_ability::RESOURCE_CONTAINER
                == 0
            || u.worker.is_harvesting != 0
            || self.units[r].resource.has_awaiting_workers != 0
            || !matches!(u.order.0, 0x52 | 0x56)
            || u.order_state != 2
        {
            return;
        }
        self.unlink_waiter(r, w);
        self.remove_first_queued(w, broodling_rules::OrderId(0x59));
        self.try_begin_gathering(w, r);
    }

    /// `try_begin_resource_gathering(W, R)`.
    fn try_begin_gathering(&mut self, w: Slot, r: Slot) -> bool {
        if self.units[r].resource.has_awaiting_workers != 0 {
            return false;
        }
        self.units[r].resource.has_awaiting_workers = 1;
        let wu = &mut self.units[w];
        wu.worker.is_harvesting = 1;
        wu.worker.harvest_target = r;
        if wu.order == gid::WAIT_FOR_GAS {
            self.prepend_targeting_resource(w, gid::IN_GAS_BUILDING, r);
        } else {
            self.prepend_order(w, gid::MINING_INTERRUPTED, Target::default());
            self.prepend_targeting_resource(w, gid::MINING, r);
        }
        self.begin_next_queued_or_idle_order(w);
        true
    }

    fn prepend_targeting_resource(&mut self, w: Slot, o: broodling_rules::OrderId, r: Slot) {
        let pos = self.unit_pos(r);
        self.prepend_order(w, o, Target { pos, unit: r });
    }

    /// `begin_resource_gathering_or_wait(W, R)`.
    pub(crate) fn begin_gathering_or_wait(&mut self, w: Slot, r: Slot) {
        let u = &mut self.units[w];
        u.order_wait = 0;
        u.order_state = 2;
        if self.try_begin_gathering(w, r) {
            return;
        }
        if self.units[w].worker.harvest_target.is_none() {
            let head = self.units[r].resource.first_awaiting_worker;
            let wk = &mut self.units[w].worker;
            wk.harvest_target = r;
            wk.next_awaiting = head;
            wk.prev_awaiting = Slot::NONE;
            if head.is_some() {
                self.units[head].worker.prev_awaiting = w;
            }
            self.units[r].resource.first_awaiting_worker = w;
        }
        self.prepend_order(w, gid::WAITING_INTERRUPTED, Target::default());
    }

    /// Unlink a worker from a resource's waiting list (no membership test) and zero its three
    /// waiting fields.
    pub(crate) fn unlink_waiter(&mut self, r: Slot, w: Slot) {
        let (prev, next) = {
            let k = &self.units[w].worker;
            (k.prev_awaiting, k.next_awaiting)
        };
        if prev.is_some() {
            self.units[prev].worker.next_awaiting = next;
        } else {
            self.units[r].resource.first_awaiting_worker = next;
        }
        if next.is_some() {
            self.units[next].worker.prev_awaiting = prev;
        }
        let k = &mut self.units[w].worker;
        k.prev_awaiting = Slot::NONE;
        k.next_awaiting = Slot::NONE;
        k.harvest_target = Slot::NONE;
    }

    /// `release_resource_gathering_and_wake_waiter(W, R)`.
    pub(crate) fn release_resource(&mut self, w: Slot, r: Slot) {
        let k = &mut self.units[w].worker;
        k.is_harvesting = 0;
        k.harvest_target = Slot::NONE;
        if r.is_none() {
            return;
        }
        let res = &mut self.units[r].resource;
        res.has_awaiting_workers = res.has_awaiting_workers.wrapping_sub(1);
        let mut cur = res.first_awaiting_worker;
        let mut oldest = Slot::NONE;
        while cur.is_some() {
            let c = &self.units[cur];
            if !is_disabled(c) && matches!(c.order, gid::WAIT_FOR_GAS | gid::WAIT_FOR_MINERALS) {
                oldest = cur;
            }
            cur = c.worker.next_awaiting;
        }
        if oldest.is_none() {
            return;
        }
        self.unlink_waiter(r, oldest);
        self.remove_first_queued(oldest, gid::WAITING_INTERRUPTED);
        self.try_begin_gathering(oldest, r);
    }

    /// `extract_resource_into_worker_cargo(R, W)`.
    pub(crate) fn extract_resource(&mut self, r: Slot, w: Slot) {
        let id = self.units[r].unit_id.0;
        let mineral = crate::command::is_mineral_field(id);
        if !mineral && !matches!(id, 0x9d | 0x95 | 0x6e) {
            return;
        }
        let (left, n, used_up) = extraction(self.units[r].resource.amount, mineral);
        self.units[r].resource.amount = left;
        if used_up {
            self.kill_unit(r);
        } else if mineral {
            let anim = mineral_animation(left);
            if anim != self.units[r].resource.iscript_anim {
                self.units[r].resource.iscript_anim = anim;
                let a = match anim {
                    0x14 => Animation::WorkingToIdle,
                    0x0f => Animation::AlmostBuilt,
                    0x0e => Animation::SpecialState2,
                    _ => Animation::SpecialState1,
                };
                self.unit_set_animation(r, a, true);
            }
        }
        if n == 0 {
            return;
        }
        if self.units[w].worker.cargo_flags & 0x3 != 0 {
            self.remove_cargo_overlays(w);
            self.units[w].worker.cargo_flags = 0;
        }
        let base: u16 = match id {
            0x9d => 0x18f,
            0x95 => 0x191,
            0x6e => 0x193,
            _ => 0x18d,
        };
        let image = ImageId(if n >= 8 { base } else { base + 1 });
        self.set_cargo_if_empty(w, image, n, mineral);
    }

    /// `set_worker_resource_cargo_if_empty`: only for a worker carrying nothing:
    /// the cargo flag, the cargo image directly before the main image (Init inline, direction
    /// index 0, none of the iscript overlay fix-ups), its special offset, and the count, which
    /// is set even if the image was not created.
    fn set_cargo_if_empty(&mut self, w: Slot, image: ImageId, n: u8, mineral: bool) {
        if self.units[w].worker.cargo_flags != 0 {
            return;
        }
        self.units[w].worker.cargo_flags |= if mineral { 2 } else { 1 };
        let sprite = self.units[w].flingy.sprite;
        if let Some(created) = self.add_overlay_above_main_image(sprite, image)
            && self.images[created].flags & image_flags::SPECIAL_OFFSET == 0
        {
            self.images[created].flags |= image_flags::SPECIAL_OFFSET;
            self.update_special_offset(created);
        }
        self.units[w].worker.carried_resources = n;
    }

    /// `sprite_add_overlay_above_main_image` (`sprite_add_image_relative`): at
    /// offset (0, 0) directly before the main image, then direction index 0.
    pub(super) fn add_overlay_above_main_image(
        &mut self,
        sprite: Slot,
        image: ImageId,
    ) -> Option<Slot> {
        let main = self.sprites[sprite].main_image;
        let created = self.create_image(sprite, image, (0, 0), Placement::Before(main))?;
        if !self.images.is_live(created) {
            return None;
        }
        self.image_set_direction_index(created, 0);
        Some(created)
    }

    /// `remove_worker_cargo_overlays`: the first cargo shadow (0x195..=0x1A2),
    /// then the first cargo image (0x188..=0x194, else 0x3BE..=0x3BF), each freed.
    pub(super) fn remove_cargo_overlays(&mut self, w: Slot) {
        let sprite = self.units[w].flingy.sprite;
        if let Some(shadow) = self.first_image_in_range(sprite, 0x195, 0x1a2) {
            self.end_image(shadow);
        }
        if let Some(cargo) = self.carried_image(sprite) {
            self.end_image(cargo);
        }
    }

    /// `deposit_worker_resource_cargo(W)`.
    pub(crate) fn deposit_cargo(&mut self, w: Slot) {
        self.remove_cargo_overlays(w);
        let k = self.units[w].worker;
        let p = usize::from(self.units[w].player);
        let n = u32::from(k.carried_resources);
        if k.cargo_flags & 0x3 != 0 {
            self.event_delivered(w, k.cargo_flags & 0x2 == 0, k.carried_resources);
        }
        let pl = &mut self.players;
        if k.cargo_flags & 0x2 != 0 {
            pl.minerals[p] = pl.minerals[p].wrapping_add(n);
            pl.cumulative_minerals[p] = pl.cumulative_minerals[p].wrapping_add(n);
        } else if k.cargo_flags & 0x1 != 0 {
            pl.gas[p] = pl.gas[p].wrapping_add(n);
            pl.cumulative_gas[p] = pl.cumulative_gas[p].wrapping_add(n);
        }
        // `add_ai_available_resources`: the deposit joins this turn's AI budget,
        // whoever the player.
        if let Some(a) = self.ai.as_deref_mut().and_then(|a| a.players.get_mut(p)) {
            if k.cargo_flags & 0x2 != 0 {
                a.minerals_available = a.minerals_available.wrapping_add(n);
            } else if k.cargo_flags & 0x1 != 0 {
                a.gas_available = a.gas_available.wrapping_add(n);
            }
        }
        let k = &mut self.units[w].worker;
        k.cargo_flags = 0;
        k.carried_resources = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extraction_takes_eight_then_the_rest() {
        assert_eq!(extraction(1500, true), (1492, 8, false));
        assert_eq!(
            extraction(8, true),
            (0, 8, true),
            "the last 8 kill the field"
        );
        assert_eq!(extraction(5, true), (5, 5, true));
        assert_eq!(extraction(0, true), (0, 0, true));
        assert_eq!(
            extraction(5, false),
            (0, 2, false),
            "a depleted geyser gives 2"
        );
    }

    #[test]
    fn mineral_animation_thresholds() {
        assert_eq!(mineral_animation(1500), 0x14);
        assert_eq!(mineral_animation(750), 0x14);
        assert_eq!(mineral_animation(749), 0x0f);
        assert_eq!(mineral_animation(250), 0x0e);
        assert_eq!(mineral_animation(16), 0x0d);
    }

    fn worker(g: &mut Game) -> Slot {
        let w = g
            .create_unit(broodling_rules::UnitId(7), 600, 600, 0)
            .expect("created");
        g.units[w].order = gid::WAIT_FOR_MINERALS;
        w
    }

    #[test]
    fn waiters_queue_newest_first_and_wake_oldest_first() {
        let mut g = crate::testkit::game();
        let field = g
            .create_unit(broodling_rules::UnitId(0xb0), 500, 500, 11)
            .expect("created");
        let (a, b, c) = (worker(&mut g), worker(&mut g), worker(&mut g));
        for w in [a, b, c] {
            g.begin_gathering_or_wait(w, field);
        }
        let queue = |g: &Game, w: Slot| g.order_queue(w).map(|o| o.order.0).collect::<Vec<_>>();
        assert_eq!(g.units[a].order, gid::MINING, "the first claims");
        assert_eq!(queue(&g, a), vec![0x58]);
        assert_eq!(g.units[a].order_wait, 0);
        assert_eq!(
            g.units[field].resource.first_awaiting_worker, c,
            "newest first"
        );
        assert_eq!(g.units[c].worker.next_awaiting, b);
        assert_eq!((g.units[b].order_state, queue(&g, b)), (2, vec![0x59]));
        g.release_resource(a, field);
        assert_eq!(g.units[b].order, gid::MINING, "the oldest waiter is woken");
        assert_eq!(g.units[b].worker.harvest_target, field);
        assert_eq!(g.units[field].resource.first_awaiting_worker, c);
        assert_eq!(g.units[c].worker.next_awaiting, Slot::NONE);
        assert_eq!(g.units[field].resource.has_awaiting_workers, 1);
    }

    #[test]
    fn a_field_is_boxed_in_only_when_both_tiles_above_and_below_are_occupied() {
        let mut g = crate::testkit::game();
        // 64 by 32 at (96, 304), box 64..=127 x 288..=319: two tiles wide and one high, so
        // the samples are columns 2 and 3 of rows 8 and 10, and row 9 of columns 1 and 4. The
        // counts are the inclusive sizes over 32 (`unit_collision_width`), not `(R - L) / 32`.
        let field = g
            .create_unit(broodling_rules::UnitId(0xb0), 96, 304, 11)
            .expect("created");
        let w = usize::from(g.world.width());
        let b = g.unit_box(field);
        assert_eq!((b.left, b.top, b.right, b.bottom), (64, 288, 127, 319));
        let samples = [(2, 8), (3, 8), (2, 10), (3, 10), (1, 9), (4, 9)];
        for (i, &(x, y)) in samples.iter().enumerate() {
            assert!(!g.border_fully_occupied(field), "{i} of 6 occupied");
            g.world.flags[y * w + x] |= bit::OCCUPIED;
        }
        assert!(g.border_fully_occupied(field));
    }

    #[test]
    fn deposit_adds_the_cargo_to_both_counters() {
        let mut g = crate::testkit::game();
        let w = worker(&mut g);
        g.units[w].worker.cargo_flags = 2;
        g.units[w].worker.carried_resources = 8;
        g.deposit_cargo(w);
        assert_eq!(
            (g.players.minerals[0], g.players.cumulative_minerals[0]),
            (8, 8)
        );
        assert_eq!(g.units[w].worker.cargo_flags, 0);
        assert_eq!(g.units[w].worker.carried_resources, 0);
    }

    #[test]
    fn a_field_is_surrounded_only_with_its_sides_occupied_too() {
        // A field at (96, 304) with fields on the tiles above and below is still found by the
        // free-field search.
        let mut g = crate::testkit::game();
        let field = g
            .create_unit(broodling_rules::UnitId(0xb0), 96, 304, 11)
            .expect("created");
        let w = usize::from(g.world.width());
        g.world.flags.iter_mut().for_each(|f| *f &= !bit::OCCUPIED);
        let mut occupy = |x: usize, y: usize| g.world.flags[y * w + x] |= bit::OCCUPIED;
        for x in 2..=3 {
            occupy(x, 8);
            occupy(x, 10);
        }
        assert!(!g.border_fully_occupied(field));
        g.world.flags[9 * w + 1] |= bit::OCCUPIED;
        g.world.flags[9 * w + 4] |= bit::OCCUPIED;
        assert!(g.border_fully_occupied(field));
    }
}
