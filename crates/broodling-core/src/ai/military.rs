//! Military AI (`computer-ai-military.md` 1, 2): the shared pool of records, a region's
//! military list, the trained unit's record and the order every record's unit gets when it
//! joins a region, with its three draws.

use super::{Context, NONE, UnitAi};
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::{Point, approximate_distance, velocity, xy_direction};
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;

const MEDIC: u16 = 0x22;
const SIEGE_MODE: u16 = 0x1e;
const COMPUTER_AI: OrderId = OrderId(0x9c);
const TANK_MODE: OrderId = OrderId(0x63);
/// The orders a region's military moves with: AI Attack Move, AI Harass Move, Heal Move.
const AI_ATTACK_MOVE: u8 = 0x9d;
const AI_HARASS_MOVE: u8 = 0x9e;
const HEAL_MOVE: u8 = 0xb1;

/// `unit_is_ai_noncombat_spellcaster` (the bits 0x400003000000001 over `id - 9`):
/// Science Vessel, Queen, Defiler, High Templar. Not the Medic, who moves with the force.
pub(super) const fn noncombat_caster(id: u16) -> bool {
    matches!(id, 0x09 | 0x2d | 0x2e | 0x43)
}

impl Game {
    /// `unit_is_air`: status 0x4.
    pub(super) fn unit_is_air(&self, u: Slot) -> bool {
        self.units[u].status_flags & status::FLYING != 0
    }

    /// The player's region a unit stands in (`get_unit_ai_region`).
    pub(super) fn unit_ai_region(&self, u: Slot) -> (u8, u16) {
        (self.units[u].player, self.unit_region(u))
    }

    /// `add_military_ai(region, unit, force)`: a region in state 3 hands the unit
    /// to the region it stands in unless forced; the record is the pool's free head, put at
    /// the head of the region's list; then the unit is sent to the region's center.
    pub(super) fn add_military_ai(&mut self, (p, r): (u8, u16), u: Slot, force: bool) {
        let (p, r) = if self.ai().region(p, r).state == 3 && !force {
            self.unit_ai_region(u)
        } else {
            (p, r)
        };
        if usize::from(p) >= super::PLAYERS {
            return;
        }
        let air = self.unit_is_air(u);
        let ai = self.ai_mut();
        let mut head = ai.region(p, r).military;
        let Some(m) = ai.military.alloc_front(&mut head) else {
            return;
        };
        let rec = &mut ai.military.rec[usize::from(m)];
        rec.ai_type = 4;
        rec.parent = u;
        rec.region = (p, r);
        let reg = ai.region_mut(p, r);
        reg.military = head;
        if !air {
            reg.ground_unit_count = reg.ground_unit_count.wrapping_add(1);
        }
        self.units[u].held.ai = UnitAi::Military(m);
        let order = if self.units[u].unit_id.0 == MEDIC {
            HEAL_MOVE
        } else {
            AI_ATTACK_MOVE
        };
        let c = self.region_center(r);
        self.ai_issue_military_order(u, order, c);
        if matches!(self.ai().region(p, r).state, 1 | 2 | 8 | 9) {
            self.ai_region_update_slowest_military(p, r);
        }
    }

    /// `remove_military_ai_from_region(region, m)`: off the list and onto the
    /// free head; the record keeps its fields and the unit its pointer.
    pub(super) fn remove_military_ai_from_region(&mut self, m: u16) {
        let rec = self.ai().military.rec[usize::from(m)];
        let air = self.unit_is_air(rec.parent);
        let (p, r) = rec.region;
        let ai = self.ai_mut();
        let mut head = ai.region(p, r).military;
        ai.military.release(&mut head, m);
        let reg = ai.region_mut(p, r);
        reg.military = head;
        if !air {
            reg.ground_unit_count = reg.ground_unit_count.wrapping_sub(1);
        }
    }

    /// A record's unit moved to another region, as every mover inlines it: removed, the unit's
    /// pointer cleared, added forced. The free list being LIFO, it gets its slot back.
    pub(super) fn move_military(&mut self, m: u16, to: (u8, u16)) {
        let u = self.ai().military.rec[usize::from(m)].parent;
        self.remove_military_ai_from_region(m);
        self.units[u].held.ai = UnitAi::None;
        self.add_military_ai(to, u, true);
    }

    /// Every record of a region moved where `dest` says (`None` keeps it), head first; the walk
    /// takes each record's successor before moving it and stops at the end or once the list
    /// is empty.
    pub(super) fn move_region_military(
        &mut self,
        (p, r): (u8, u16),
        mut dest: impl FnMut(&mut Self, Slot) -> Option<(u8, u16)>,
    ) {
        let mut m = self.ai().region(p, r).military;
        while m != NONE {
            let next = self.ai().military.next[usize::from(m)];
            let u = self.ai().military.rec[usize::from(m)].parent;
            if let Some(to) = dest(self, u) {
                self.move_military(m, to);
            }
            if self.ai().region(p, r).military == NONE {
                break;
            }
            m = next;
        }
    }

    /// `ai_remove_unit_military` after the region pass: in a region in state 8 the
    /// unit's type is marked fulfilled in the attack force; else a unit killed outside its
    /// region, whose region is in state 3 to 7 and holds no worker or building of the player,
    /// puts that region in state 3. Then the record goes.
    pub(super) fn ai_remove_unit_military(&mut self, u: Slot, m: u16, killed: bool) {
        let (p, r) = self.ai().military.rec[usize::from(m)].region;
        let state = self.ai().region(p, r).state;
        if state == 8 {
            let id = self.units[u].unit_id.0;
            self.mark_ai_attack_force_unit_fulfilled(self.units[u].player, id);
        } else if killed
            && state > 2
            && state != 9
            && self.unit_region(u) != r
            && !self.has_worker_or_building(p, r)
        {
            self.change_ai_region_state(p, r, 3);
        }
        self.remove_military_ai_from_region(m);
    }

    /// `ai_region_update_slowest_military(region)`: under flag 0x20 only, the
    /// slowest ground unit of the list (the current one seeding it), else the slowest flyer.
    pub(super) fn ai_region_update_slowest_military(&mut self, p: u8, r: u16) {
        if !self.campaign(p) {
            return;
        }
        let mut best = [(i32::MAX, Slot::NONE); 2];
        let mut consider = |g: &Self, u: Slot| {
            if u.is_none() {
                return;
            }
            let k = usize::from(g.unit_is_air(u));
            let s = g.units[u].flingy.top_speed as i32;
            if best[k].1.is_none() || s < best[k].0 {
                best[k] = (s, u);
            }
        };
        consider(self, self.ai().region(p, r).slowest_military);
        let ai = self.ai();
        for m in ai.military.iter(ai.region(p, r).military) {
            consider(self, ai.military.rec[usize::from(m)].parent);
        }
        let slowest = if best[0].1.is_some() {
            best[0].1
        } else {
            best[1].1
        };
        self.ai_mut().region_mut(p, r).slowest_military = slowest;
    }

    /// `cache_ai_medic(unit)`: a computer's first Medic is remembered.
    pub(super) fn cache_ai_medic(&mut self, u: Slot) {
        let p = self.units[u].player;
        if self.units[u].unit_id.0 != MEDIC
            || usize::from(p) >= super::PLAYERS
            || !self.is_computer(p)
        {
            return;
        }
        let a = &mut self.ai_mut().players[usize::from(p)];
        if a.free_medic.is_none() {
            a.free_medic = u;
        }
    }

    /// `refresh_ai_medic_cache(unit)`: a removed cached Medic is replaced by the
    /// first Medic in its player's list, which may be itself.
    pub(super) fn refresh_ai_medic_cache(&mut self, u: Slot) {
        let p = self.units[u].player;
        if self.units[u].unit_id.0 != MEDIC || usize::from(p) >= super::PLAYERS {
            return;
        }
        if self.ai().players[usize::from(p)].free_medic != u {
            return;
        }
        let first = self
            .units
            .player_units(p)
            .find(|&x| self.units[x].unit_id.0 == MEDIC)
            .unwrap_or(Slot::NONE);
        self.ai_mut().players[usize::from(p)].free_medic = first;
    }

    /// `add_trained_nonworker_ai(trainer, unit)`: what the producer's queue slot
    /// was queued for decides: a military request's region gets the unit, an unfilled guard
    /// request's record takes it (a filled one turns the slot military), anything else gives
    /// it guard AI of its own.
    pub(super) fn add_trained_nonworker_ai(&mut self, trainer: Slot, u: Slot) {
        let id = self.units[u].unit_id.0;
        if matches!(id, 0x2c | 0x3e) {
            return;
        }
        if self.units[u].status_flags & status::HALLUCINATION != 0 {
            let at = self.unit_ai_region(u);
            self.add_military_ai(at, u, true);
            return;
        }
        if matches!(id, 0x3f | 0x44 | 0x54 | 0x67 | 0x0e) {
            return;
        }
        let b = match self.unit_ai(trainer) {
            UnitAi::None => return,
            UnitAi::Building(b) => b,
            _ => {
                self.ai_unbuilt("a trained unit's producer without building AI");
                return;
            }
        };
        let slot = if trainer == u {
            // A hatched unit: the egg's building AI is dropped first, and its record, freed
            // but not cleared, is read.
            self.drop_own_building_ai(u);
            0
        } else if self.units[trainer].unit_id.0 == id {
            0
        } else {
            usize::from(self.units[trainer].current_build_slot) % 5
        };
        let rec = self.ai().buildings.rec[usize::from(b)];
        let (mut kind, mut ctx) = (rec.queue_kind[slot], rec.queue_context[slot]);
        if kind == 2 {
            let Context::Guard(g) = ctx else {
                return self.ai_unbuilt("a guard request without a guard");
            };
            if self.ai().guards.rec[usize::from(g)].parent.is_none() {
                return self.attach_guard_ai_to_unit(g, u);
            }
            // Filled meanwhile: the slot becomes a military request for where the unit is.
            let (p, r) = self.unit_ai_region(u);
            (kind, ctx) = (1, Context::Region(p, r));
            let rec = &mut self.ai_mut().buildings.rec[usize::from(b)];
            rec.queue_kind[slot] = kind;
            rec.queue_context[slot] = ctx;
        }
        match (kind, ctx) {
            (1, Context::Region(p, r)) => self.add_military_ai((p, r), u, false),
            (1, _) => self.ai_unbuilt("a military request without a region"),
            _ => self.add_guard_ai_to_unit(u),
        }
    }

    /// `ai_issue_military_order(unit, order, x, y)`: a complete unit with its own
    /// military record, free to take an order, gets `order` at the point; a reachable point is
    /// jittered first with three draws (source 0x38). A sieged tank unsieges first and takes it
    /// queued (`scn-ai-tank-military`).
    pub(super) fn ai_issue_military_order(&mut self, u: Slot, order: u8, to: Point) {
        let UnitAi::Military(m) = self.unit_ai(u) else {
            return;
        };
        let rec = self.ai().military.rec[usize::from(m)];
        let (flags, current, id) = {
            let x = &self.units[u];
            (x.status_flags, x.order.0, x.unit_id.0)
        };
        if rec.parent != u
            || self.unit_is_building(u)
            || flags & status::COMPLETED == 0
            || matches!(current, 0x6a | 0x96)
        {
            return;
        }
        // A unit in a bunker tries to leave, and takes the order whether or not it could.
        if flags & status::IN_BUNKER != 0 {
            self.try_unload_unit(u);
        } else if matches!(current, 0x62 | 0x06) {
            return;
        }
        // A sieged tank: with an enemy it could hit where it stands, it retargets instead (its
        // AI's choice, else an automatic target); otherwise it unsieges and the order is queued
        // behind Tank Mode. The game then asks again for valid military AI, which this cannot
        // have changed.
        let mut queue_after = false;
        if id == SIEGE_MODE {
            if self.units[u].order == TANK_MODE {
                return;
            }
            if self.attackable_enemy_in_weapon_range_near(u) {
                if self.ai_update_attack_target(u, true) {
                    return;
                }
                if let Some(t) = self.pick_auto_target(u) {
                    self.clear_order_target(u);
                    self.attack_unit(u, t, false);
                }
                return;
            }
            self.issue_immediate_order_without_target(u, TANK_MODE);
            queue_after = true;
        }
        let (p, r) = rec.region;
        let mut order = order;
        if !noncombat_caster(id) && matches!(self.ai().region(p, r).state, 1 | 8 | 9) {
            order = if id == MEDIC {
                HEAL_MOVE
            } else {
                AI_HARASS_MOVE
            };
        }
        // In a transport the unit only goes back to Computer AI, unless it has a target (as
        // Pick Up's transport).
        let flags = self.units[u].status_flags;
        if flags & status::LOADED != 0 && flags & status::IN_BUNKER == 0 {
            let t = self.units[u].order_target.unit;
            if flags & status::BURROWED != 0 {
                // Unreachable: both loaders ask `unit_can_enter_transport`, which refuses one.
                self.ai_unbuilt("a burrowed loaded AI unit's military order");
            } else if t.is_none() {
                self.issue_immediate_order_without_target(u, COMPUTER_AI);
            }
            return;
        }
        let at = self.military_order_point(u, to);
        let target = Target {
            pos: at,
            unit: Slot::NONE,
        };
        if !queue_after {
            self.issue_immediate_order(u, OrderId(order), target, crate::orders::NO_FOW);
        } else if self.units[u].order_queue.is_empty() {
            self.prepare_issue_order(u, OrderId(order), target, crate::orders::NO_FOW, false);
            self.begin_next_queued_or_idle_order(u);
        }
    }

    /// The military order's point: for a destination region the unit's region reaches, a
    /// sideways step of up to 127 pixels at a right angle (draws 1 and 2), re-projected from
    /// the unit's region's center with the radius jittered by -64 to 63 (draw 3); kept if on
    /// the map and in the destination's ground group.
    fn military_order_point(&mut self, u: Slot, to: Point) -> Point {
        let (x, y) = (i32::from(to.x), i32::from(to.y));
        let dest = self.region_at_point(to);
        let src = self.unit_region(u);
        if !self.ai_regions_are_reachable(self.units[u].player, src, dest) {
            return to;
        }
        let c = self.region_center(src);
        let (cx, cy) = (i32::from(c.x), i32::from(c.y));
        let r1 = self.rng.draw();
        let side = ((!(u32::from(r1) << 4)) & 0x80 | 0x40) as u8;
        let d = xy_direction(x - cx, y - cy).wrapping_add(side);
        let r2 = i32::from(self.rng.draw() & 0x7f);
        let (vx, vy) = velocity(d, r2);
        let (ox, oy) = (x.wrapping_add(vx), y.wrapping_add(vy));
        let d2 = xy_direction(ox - cx, oy - cy);
        let dist = approximate_distance(ox - cx, oy - cy);
        let r3 = i32::from(self.rng.draw() & 0x7f);
        let s = (dist + r3 - 0x40).max(0);
        let (vx, vy) = velocity(d2, s);
        let (px, py) = (cx.wrapping_add(vx), cy.wrapping_add(vy));
        let (w, h) = self.map_size_i32();
        if !(0..w).contains(&px) || !(0..h).contains(&py) {
            return to;
        }
        let Some(t) = self.world.terrain() else {
            return to;
        };
        let regions = t.regions();
        if regions.group_at(px as u16, py as u16) != regions.regions()[usize::from(dest)].group {
            return to;
        }
        Point {
            x: px as i16,
            y: py as i16,
        }
    }
}
