//! A unit with AI fetching a transport (`computer-ai-towns.md` 3.8, `computer-ai-abilities.md`
//! 4): the move hook `ai_prepare_moving_to` that asks for one, Pick Up (0x60) that meets and
//! boards it, and the AI branches of the transport's Move Unload (0x70) and Unload (0x6F).

use super::UnitAi;
use crate::finder::{Origin, Rect};
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::unit::status;
use crate::unit::strength::{hp_displayed, max_hp_displayed};
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

const ENTER_TRANSPORT: OrderId = OrderId(0x5c);
const PICK_UP: OrderId = OrderId(0x60);
const PICK_UP_TRANSPORT: OrderId = OrderId(0x5e);
const UNLOAD: OrderId = OrderId(0x6f);
const MOVE_UNLOAD: OrderId = OrderId(0x70);
const MOVE: OrderId = OrderId(0x06);
const NOTHING: OrderId = OrderId(0x17);
const SCV: u16 = 0x07;
const REAVER: u16 = 0x53;
const BUNKER: u16 = 0x7d;
/// The order an SCV repairs with.
const REPAIR: u8 = 0x22;
/// The neutral player, whose Pick Up only goes idle.
const NEUTRAL: u8 = 11;

impl Game {
    /// `ai_prepare_moving_to(unit, target)`, from both move-target setters for a
    /// unit with AI: true refuses the move. A ground unit moving within its ground group,
    /// unless its military region defends or attacks (state 1 or 2), asks the AI's
    /// reachability flood, whose cache is synced state; a target out of reach, or a Reaver's
    /// 0x3C0 away or more, or one in another group, looks for a transport. With one the
    /// current order goes back in front of the queue behind Pick Up (0x60) to the target, which
    /// the unit takes at once.
    pub(crate) fn ai_refuses_move(&mut self, u: Slot, to: Point) -> bool {
        let r = &self.units[u];
        if r.order == PICK_UP {
            return true;
        }
        if r.status_flags & status::FLYING != 0
            || crate::collision::is_subunit_type(r.unit_id)
            || r.flingy.position == to
            || r.status_flags & status::CAN_MOVE == 0
        {
            return false;
        }
        // An SCV repairing a flyer.
        let t = r.order_target.unit;
        if r.unit_id.0 == SCV && r.order.0 == REPAIR && t.is_some() && self.unit_is_air(t) {
            return false;
        }
        let p = r.player;
        let src = self.unit_region(u);
        let dst = self.region_at_point(to);
        let Some(terrain) = self.world.terrain() else {
            return false;
        };
        let regions = terrain.regions();
        if regions.regions()[usize::from(dst)].class == crate::terrain::regions::class::UNWALKABLE {
            return false;
        }
        let same_group =
            regions.regions()[usize::from(src)].group == regions.regions()[usize::from(dst)].group;
        if same_group {
            // `unit_is_in_ai_attack_region(unit, 1)`.
            if let UnitAi::Military(m) = self.unit_ai(u) {
                let (rp, rr) = self.ai().military.rec[usize::from(m)].region;
                if matches!(self.ai().region(rp, rr).state, 1 | 2) {
                    return false;
                }
            }
            if self.ai_regions_are_reachable(p, src, dst) {
                let x = &self.units[u];
                let d = approximate_distance(
                    i32::from(to.x) - i32::from(x.flingy.position.x),
                    i32::from(to.y) - i32::from(x.flingy.position.y),
                );
                if x.unit_id.0 != REAVER || d < 0x3c0 {
                    return false;
                }
            }
        }
        if !self.find_available_transport(u).0 {
            return false;
        }
        // The order goes back with its target but not its fog type.
        let x = &self.units[u];
        let (order, target) = (x.order, x.order_target);
        if x.order_queue.head().is_none() {
            self.prepare_issue_order(u, order, target, NO_FOW, false);
        } else {
            self.prepend_order(u, order, target);
        }
        let pick_up = Target {
            pos: to,
            unit: Slot::NONE,
        };
        self.prepend_order(u, PICK_UP, pick_up);
        let sub = self.units[u].subunit;
        if sub.is_some()
            && units::SPECIAL_ABILITY_FLAGS[self.units[sub].unit_id.index()]
                & special_ability::SUBUNIT
                != 0
        {
            self.issue_immediate_order_without_target(sub, NOTHING);
        }
        self.begin_next_clearing(u);
        self.flag_auto_attack(u);
        true
    }

    /// `clear_ai_town_repair_worker(unit)`, from `load_unit_into_transport`: an
    /// SCV with AI boarding stops being its town's repair SCV. Only a worker's or a building's
    /// record holds a town; any other kind is marked.
    pub(crate) fn ai_clear_town_repair_scv(&mut self, u: Slot) {
        if self.units[u].unit_id.0 != SCV {
            return;
        }
        let t = match self.unit_ai(u) {
            UnitAi::None => return,
            UnitAi::Worker(w) => self.ai().workers.rec[usize::from(w)].town,
            UnitAi::Building(b) => self.ai().buildings.rec[usize::from(b)].town,
            UnitAi::Military(_) | UnitAi::Guard(_) => {
                return self.ai_unbuilt("an SCV with military or guard AI boarding");
            }
        };
        let town = &mut self.ai_mut().towns.rec[usize::from(t)];
        if town.building_scv == u {
            town.building_scv = Slot::NONE;
        }
    }

    /// `find_available_transport_for_unit(unit, &out)` over the player's units in
    /// list order: a completed, movable transport (`unit_can_transport_units`) that targets the
    /// unit is taken at once. Otherwise one with three quarters of its displayed hit points or
    /// more, or full shields, makes the result true; of those the unit can enter, not loading
    /// (0x5E) or unloading (0x6F), and not carrying elsewhere (0x70 to another region than the
    /// unit's order target), the nearest is out. The distance takes the unit's exact position
    /// (1/256 pixels) against the transport's pixel position, as the game does.
    pub(super) fn find_available_transport(&mut self, u: Slot) -> (bool, Slot) {
        let mine = self.region_at_point(self.units[u].order_target.pos);
        let x = &self.units[u];
        let (p, exact) = (x.player, x.flingy.exact_position);
        let Some(terrain) = self.world.terrain_arc() else {
            return (false, Slot::NONE);
        };
        let mut past_table = false;
        let mut region_of = |q: Point| {
            let r = super::regions::table_region(&terrain, i32::from(q.x), i32::from(q.y));
            past_table |= r.is_none();
            r.unwrap_or(0)
        };
        let (mut found, mut best, mut dist) = (false, Slot::NONE, 99_999_999u32);
        for t in self.units.player_units(p) {
            let r = &self.units[t];
            if !self.can_transport_units(t)
                || r.status_flags & status::COMPLETED == 0
                || r.status_flags & status::CAN_MOVE == 0
            {
                continue;
            }
            if r.order_target.unit == u {
                best = t;
                found = true;
                break;
            }
            let i = r.unit_id.index();
            let three_quarters = max_hp_displayed(self, r) as i32 * 3 / 4;
            let healthy = hp_displayed(r) as i32 >= three_quarters
                || (units::SHIELD_ENABLED[i] != 0
                    && r.shields >> 8 == i32::from(self.unit_shields(i)));
            if !healthy {
                continue;
            }
            found = true;
            if !self.can_enter_transport(u, t)
                || matches!(r.order, PICK_UP_TRANSPORT | UNLOAD)
                || (r.order == MOVE_UNLOAD && region_of(r.order_target.pos) != mine)
            {
                continue;
            }
            let at = self.unit_pos(t);
            let d = approximate_distance(
                i32::from(at.x).wrapping_sub(exact.0),
                i32::from(at.y).wrapping_sub(exact.1),
            ) as u32;
            if d < dist {
                (best, dist) = (t, d);
            }
        }
        if past_table {
            self.mark_past_region_table();
        }
        (found, best)
    }

    /// `ai_unit_can_reach_position(unit, x, y)`: the reachability flood from the
    /// unit's region to the point's.
    fn ai_unit_can_reach(&mut self, u: Slot, to: Point) -> bool {
        let (p, from) = (self.units[u].player, self.unit_region(u));
        let dst = self.region_at_point(to);
        self.ai_regions_are_reachable(p, from, dst)
    }

    /// 0x60 Pick Up (`order_load_unit_ai`), gated, also while hidden: the unit
    /// waits loaded; otherwise it retargets as a waiting unit does, keeps or finds its
    /// transport, which is sent to fetch it (0x5E) while the unit walks to it if it can, and
    /// once within 1 boards it. The transport then carries it to the order's point (0x70), a
    /// transport with AI queueing a Move back to where it stood.
    pub(crate) fn order_load_unit_ai(&mut self, u: Slot) {
        let loaded = self.units[u].status_flags & status::LOADED != 0;
        if self.units[u].player == NEUTRAL {
            // A passenger waiting in Pick Up keeps it when its transport is given to player
            // 11 (a loaded unit takes no idle order) (scenario `ai-neutral-pickup`).
            let idle = if loaded {
                NOTHING
            } else {
                OrderId(units::RETURN_TO_IDLE[self.units[u].unit_id.index()])
            };
            return self.issue_immediate_order_without_target(u, idle);
        }
        if loaded || self.ai_update_attack_target(u, false) {
            return;
        }
        let mut t = self.units[u].order_target.unit;
        if t.is_some() {
            if !self.can_transport_units(t) || self.units[t].order_target.unit != u {
                self.units[u].order_target.unit = Slot::NONE;
                return;
            }
        } else {
            let (found, best) = self.find_available_transport(u);
            self.units[u].order_target.unit = best;
            self.units.note_ref(best);
            if !found {
                return self.begin_next_queued_or_idle_order(u);
            }
            if best.is_none() {
                return;
            }
            t = best;
        }
        if !self.can_enter_transport(u, t) {
            self.units[u].order_target.unit = Slot::NONE;
            return;
        }
        if self.units_within(u, t, 1) {
            self.load_unit_into_transport(u, t);
            let to = Target {
                pos: self.units[u].order_target.pos,
                unit: Slot::NONE,
            };
            self.issue_immediate_order(t, MOVE_UNLOAD, to, NO_FOW);
            if self.unit_ai(t) != UnitAi::None {
                let back = Target {
                    pos: self.unit_pos(t),
                    unit: Slot::NONE,
                };
                self.prepare_issue_order(t, MOVE, back, NO_FOW, false);
            }
            return;
        }
        self.prepend_targeting(t, PICK_UP_TRANSPORT, u);
        self.do_next_queued_order(t);
        let at = self.unit_pos(t);
        if self.ai_unit_can_reach(u, at) {
            self.set_facing_target(u, at);
            // A tail call; in 0x60 the move hook is not asked.
            self.update_move_target_unit_if_ready(u, t);
        }
    }

    /// Move Unload's branch for a transport with AI (`order_move_unload`, after the
    /// move): on the point's elevation, within 0xCA0 of it and with the point reachable, a
    /// transport carrying no worker unloads early, unless a Reaver is aboard beyond 0x200 or a
    /// passenger has no place (`find_transport_unload_position`, which moves each passenger it
    /// tries onto the transport). True when Unload (0x6F) was prepended and started.
    pub(crate) fn ai_move_unload_early(&mut self, t: Slot) -> bool {
        if self.unit_ai(t) == UnitAi::None {
            return false;
        }
        let to = self.units[t].order_target.pos;
        let at = self.unit_pos(t);
        let in_range = |g: &Self, r: i32| {
            crate::orders::position_in_range(g.units[t].flingy.exact_position, to, r)
        };
        if self.elevation_at(at) != self.elevation_at(to)
            || !in_range(self, 0xca0)
            || !self.ai_unit_can_reach(t, to)
        {
            return false;
        }
        if (0..8).any(|i| {
            let q = self.passenger(t, i);
            q.is_some() && self.unit_is_worker(q)
        }) {
            return false;
        }
        let near = in_range(self, 0x200);
        for i in 0..8 {
            let q = self.passenger(t, i);
            if q.is_none() {
                continue;
            }
            if self.units[q].unit_id.0 == REAVER && !near {
                return false;
            }
            self.move_unit(q, at);
            if self.find_placement_near_point(q, at, false).is_none() {
                return false;
            }
        }
        self.prepend_order(t, UNLOAD, Target::default());
        self.do_next_queued_order(t);
        true
    }

    /// The area opcodes walk `find_unit_borders_rect` over the script's area (its corners cut
    /// to 16 bits) for the owner's units, in finder order, each taking its order at once:
    /// `enter_bunker` (`order_owned_units_in_rect_into_bunker`) Enter Transport
    /// (0x5C) into the nearest Bunker of its player on the map, when the player has a completed
    /// one and the unit can enter it; `enter_transport`
    /// (`order_ai_units_in_rect_to_enter_transports`) into the nearest transport
    /// of its player it can enter (`transport_can_load_ai_unit`); `exit_transport`
    /// (`order_ai_transports_in_rect_to_unload`) a transport Move Unload (0x70) at
    /// itself. An area with no such unit, as plain Run AI Script's empty one, does nothing.
    pub(super) fn ai_script_area_orders(&mut self, s: u16, op: u8) {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let [l, t, r, b] = rec.area.map(|v| v as i16);
        let mut found = self.query.take();
        self.finder.border_query(Rect::new(l, t, r, b), &mut found);
        for &u in found.iter() {
            if u32::from(self.units[u].player) != rec.player {
                continue;
            }
            let p = self.units[u].player;
            match op {
                0x29 => {
                    let has = self.players.completed.by_type[usize::from(BUNKER)][usize::from(p)];
                    let b = if has == 0 {
                        Slot::NONE
                    } else {
                        self.ai_nearest_on_map(u, |g, c| {
                            g.units[c].unit_id.0 == BUNKER && g.units[c].player == p
                        })
                    };
                    if b.is_some() && self.can_enter_transport(u, b) {
                        self.issue_immediate_order_targeting(u, ENTER_TRANSPORT, b);
                    }
                }
                0x55 => {
                    let t = self.ai_nearest_on_map(u, |g, c| {
                        g.can_transport_units(c)
                            && g.units[c].player == p
                            && g.can_enter_transport(u, c)
                    });
                    if t.is_some() {
                        self.issue_immediate_order_targeting(u, ENTER_TRANSPORT, t);
                    }
                }
                _ => {
                    if self.can_transport_units(u) {
                        self.issue_immediate_order_targeting(u, MOVE_UNLOAD, u);
                    }
                }
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// `find_nearest_unit_in_area(unit, &map_search_bounds_pixels, filter, unit)`: the
    /// finder's nearest search from the unit over the whole map.
    fn ai_nearest_on_map(&self, u: Slot, filter: impl Fn(&Self, Slot) -> bool) -> Slot {
        let (w, h) = self.map_size_i32();
        let at = self.unit_pos(u);
        let origin = Origin {
            x: at.x,
            y: at.y,
            unit: Some(u),
        };
        let pos = |c: Slot| {
            let q = self.unit_pos(c);
            (q.x, q.y)
        };
        let area = Rect::new(0, 0, w as i16, h as i16);
        self.finder
            .nearest(origin, area, pos, |c| filter(self, c))
            .unwrap_or(Slot::NONE)
    }

    /// `redirect_ai_transport_after_failed_unload(transport)`, from Unload for a
    /// transport with AI that is not a landed building: of its region's ground neighbors, the
    /// last in AI state 4, 5, 8 or 9, else the last in state 0, else the last of any other,
    /// else its own region; an unwalkable one sends it to the nearest town region instead,
    /// any other to its center by Move Unload.
    pub(crate) fn redirect_ai_transport_after_failed_unload(&mut self, t: Slot) {
        let p = self.units[t].player;
        let own = self.unit_region(t);
        let Some(terrain) = self.world.terrain_arc() else {
            return;
        };
        let regions = terrain.regions();
        let (mut held, mut empty, mut other) = (None, None, None);
        for &n in regions.ground_neighbors(own) {
            match self.ai().region(p, n).state {
                0 => empty = Some(n),
                4 | 5 | 8 | 9 => held = Some(n),
                _ => other = Some(n),
            }
        }
        let r = held.or(empty).or(other).unwrap_or(own);
        if regions.regions()[usize::from(r)].class == crate::terrain::regions::class::UNWALKABLE {
            self.ai_try_retreat_to_nearest_town_region(t);
            return;
        }
        let to = Target {
            pos: self.region_center(r),
            unit: Slot::NONE,
        };
        self.issue_immediate_order(t, MOVE_UNLOAD, to, NO_FOW);
    }
}
