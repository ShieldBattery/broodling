//! Guard AI (`computer-ai-guards.md`): the records that keep a unit at a place, how a spending turn
//! asks for the missing ones, the scripts and buildings that add them, and how a trained unit
//! fills one.
//!
//! A unit's guard pointer is a slot, as the game's is a pointer: a record freed while a unit
//! or a queue slot still names it is written through afterwards, whatever the slot now holds.

use super::regions::table_region;
use super::{Context, GuardAi, NONE, UnitAi};
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;

const SIEGE_MODE: u16 = 0x1e;
const SIEGE_TANK: u16 = 0x05;
const ZERGLING: u16 = 0x25;
const SCOURGE: u16 = 0x2f;
const COMPUTER_AI: OrderId = OrderId(0x9c);
/// The finder's starting distance.
const FAR: u32 = 0x98_967f;

/// A tank's siege form stands for its tank form.
const fn tank_form(id: u16) -> u16 {
    if id == SIEGE_MODE { SIEGE_TANK } else { id }
}

impl Game {
    /// The Order trigger's tail (`trigger_order_unit_callback`): a guard ordered to
    /// Move or Attack Move makes the destination its home.
    pub(crate) fn trigger_order_guard_home(&mut self, u: Slot, order: OrderId, to: Point) {
        if let (UnitAi::Guard(g), 0x06 | 0x0e) = (self.unit_ai(u), order.0) {
            self.ai_mut().guards.rec[usize::from(g)].home = to;
        }
    }

    /// A guard record off its player's list and onto the free head, nothing else touched.
    fn free_guard(&mut self, p: usize, g: u16) {
        let ai = self.ai_mut();
        let mut head = ai.guard_lists[p];
        ai.guards.release(&mut head, g);
        ai.guard_lists[p] = head;
    }

    /// The allocation `add_guard_ai_request` and
    /// `create_guard_ai_at_town_position` share: the free head heads the
    /// player's list, unassigned, with no deaths; its last update is what the slot last held.
    pub(super) fn add_guard_ai_request(&mut self, p: usize, id: u16, at: Point) {
        if p >= super::PLAYERS {
            return;
        }
        let ai = self.ai_mut();
        let mut head = ai.guard_lists[p];
        let Some(g) = ai.guards.alloc_front(&mut head) else {
            return;
        };
        ai.guard_lists[p] = head;
        let r = &mut ai.guards.rec[usize::from(g)];
        r.ai_type = 1;
        r.times_died = 0;
        r.parent = Slot::NONE;
        r.unit_id = id;
        r.home = at;
        r.other_home = at;
    }

    /// `step_guard_ai(p)`, each spending turn: under flag 0x20 a guard that died
    /// three times goes; a hallucination's record goes, its unit still naming it; an
    /// unassigned guard whose place is safe, once due, takes a spare Zergling or Scourge or is
    /// requested.
    pub(super) fn step_guard_ai(&mut self, p: usize) {
        let campaign = self.campaign(p as u8);
        let mut g = self.ai().guard_lists[p];
        while g != NONE {
            let next = self.ai().guards.next[usize::from(g)];
            let rec = self.ai().guards.rec[usize::from(g)];
            if campaign && rec.times_died >= 3 {
                self.free_guard(p, g);
            } else if rec.parent.is_some() {
                if self.units[rec.parent].status_flags & status::HALLUCINATION != 0 {
                    self.free_guard(p, g);
                }
            } else {
                self.step_unassigned_guard(p, g, rec);
            }
            g = next;
            if self.ai().guard_lists[p] == NONE {
                break;
            }
        }
    }

    fn step_unassigned_guard(&mut self, p: usize, g: u16, rec: GuardAi) {
        let now = self.triggers.elapsed_seconds;
        let prev = rec.previous_update;
        if prev != 0 {
            let t = tank_form(rec.unit_id);
            let mut bt = u32::from(self.unit_build_time(usize::from(t)));
            let base = match t {
                0x2c | 0x3e => Some(0x2b),
                0x3f => Some(0x3d),
                0x44 => Some(0x43),
                0x67 => Some(0x26),
                _ => None,
            };
            if let Some(b) = base {
                bt += u32::from(self.unit_build_time(b));
            }
            let due = if rec.times_died == 0 {
                prev.wrapping_add(5).wrapping_add(bt / 15)
            } else {
                prev.wrapping_add(300)
            };
            if now <= due {
                return;
            }
        }
        let r = self.region_at_point(rec.other_home);
        if !self.ai_region_is_safe(p as u8, r) {
            return;
        }
        let spare = if matches!(rec.unit_id, ZERGLING | SCOURGE) {
            self.find_reassignable_ai_military_unit(p as u8, rec.unit_id, rec.other_home)
        } else {
            None
        };
        if let Some(u) = spare {
            self.ai_remove_unit(u, false);
            let r = &mut self.ai_mut().guards.rec[usize::from(g)];
            r.home = r.other_home;
            r.parent = u;
            self.units[u].held.ai = UnitAi::Guard(g);
            self.issue_immediate_order_without_target(u, COMPUTER_AI);
        } else {
            self.ai_request_guard_unit(p, g);
            self.ai_mut().guards.rec[usize::from(g)].previous_update = now;
        }
    }

    /// `find_reassignable_ai_military_unit(p, id, x, y)`: the nearest military
    /// unit of the type, by player order on ties, whose region is not defending or attacking
    /// and keeps more ground strength than it needs without it.
    fn find_reassignable_ai_military_unit(&self, p: u8, id: u16, at: Point) -> Option<Slot> {
        let mut best = (FAR, None);
        for u in self.units.player_units(p) {
            if self.removed_or_dying(u) || self.units[u].unit_id.0 != id {
                continue;
            }
            let UnitAi::Military(m) = self.unit_ai(u) else {
                continue;
            };
            let (rp, rr) = self.ai().military.rec[usize::from(m)].region;
            let reg = self.ai().region(rp, rr);
            if reg.state == 1 || (7..=9).contains(&reg.state) {
                continue;
            }
            let spare = i32::from(reg.all_ground_strength) - i32::from(self.units[u].strength.1);
            if spare <= i32::from(reg.needed_ground_strength) {
                continue;
            }
            let q = self.units[u].flingy.position;
            let d = approximate_distance(
                i32::from(at.x) - i32::from(q.x),
                i32::from(at.y) - i32::from(q.y),
            ) as u32;
            if d < best.0 {
                best = (d, Some(u));
            }
        }
        best.1
    }

    /// `ai_request_guard_unit(p, g)`: nothing within 30 seconds of one of the
    /// player's buildings being hit; else the cost joins the needs, a guard request at 0x32
    /// and the unit's prerequisites for the region of the guard's home.
    fn ai_request_guard_unit(&mut self, p: usize, g: u16) {
        let stamp = self.ai().players[p].request_stamp_second;
        if stamp != 0 && self.triggers.elapsed_seconds.wrapping_sub(stamp) < 30 {
            return;
        }
        let rec = self.ai().guards.rec[usize::from(g)];
        let t = tank_form(rec.unit_id);
        self.add_request_cost(p, 2, t);
        self.enqueue_request(p, 2, t, 0x32, Context::Guard(g));
        let r = self.region_at_point(rec.home);
        self.ai_enqueue_unit_prerequisites(p, t, 0x32, Context::Region(p as u8, r));
    }

    /// `create_guard_ai_at_town_position(p, town, id, kind)`, `place_guard`: at
    /// the town's position, its mineral, or its gas building (a working one first).
    pub(super) fn place_guard(&mut self, p: usize, t: u16, id: u16, kind: u8) {
        let town = self.ai().towns.rec[usize::from(t)];
        let at = match kind {
            0 => Some(town.position),
            1 => town.mineral.get().map(|m| self.units[m].flingy.position),
            _ => self
                .town_gas(t, 3, 1)
                .or_else(|| self.town_gas(t, 2, 1))
                .map(|g| self.units[g].flingy.position),
        };
        if let Some(at) = at {
            self.add_guard_ai_request(p, id, at);
        }
    }

    /// `guard_resources`: a guard request at the center of each resource area neither occupied
    /// nor reserved, in area order, unless a guard of the player's (assigned or not, those just
    /// added included) has its home within 0x120 of it.
    pub(super) fn guard_resources(&mut self, p: usize, id: u16) {
        let count = self.ai().resource_areas.used_count();
        for a in 1..=count {
            let i = (a - 1) as usize;
            // `get_resource_area_center_*` read 0 past area 249, which also counts as free.
            let area = (a <= 249).then(|| self.ai().resource_areas.areas[i]);
            if area.is_some_and(|x| x.occupied || x.reserved) {
                continue;
            }
            let c = area.map_or(Point::default(), |x| x.center);
            let ai = self.ai();
            let near = ai.guards.iter(ai.guard_lists[p]).any(|g| {
                let h = ai.guards.rec[usize::from(g)].home;
                approximate_distance(
                    i32::from(h.x) - i32::from(c.x),
                    i32::from(h.y) - i32::from(c.y),
                ) <= 0x120
            });
            if !near {
                self.add_guard_ai_request(p, id, c);
            }
        }
    }

    /// `remove_unassigned_guard_ai(p)`, before a player's first town: every
    /// unassigned record goes, head first.
    pub(super) fn remove_unassigned_guard_ai(&mut self, p: usize) {
        let mut g = self.ai().guard_lists[p];
        while g != NONE {
            let next = self.ai().guards.next[usize::from(g)];
            if self.ai().guards.rec[usize::from(g)].parent.is_none() {
                self.free_guard(p, g);
            }
            if self.ai().guard_lists[p] == NONE {
                break;
            }
            g = next;
        }
    }

    /// `has_reachable_unassigned_guard_ai(p, id)`, the type exact, then
    /// `expedite_unassigned_guard_ai_for_unit_type`, the siege form as the tank:
    /// an unassigned guard of the type at a safe place makes every unassigned one of the type
    /// that was ever requested due at the next turn. True when one was found.
    pub(super) fn expedite_unassigned_guards(&mut self, p: usize, id: u16) -> bool {
        let terrain = self.world.terrain_arc();
        let mut past_table = false;
        let ai = self.ai();
        let found = ai.guards.iter(ai.guard_lists[p]).any(|g| {
            let r = &ai.guards.rec[usize::from(g)];
            r.parent.is_none() && r.unit_id == id && {
                let h = r.other_home;
                let region = terrain
                    .as_deref()
                    .map_or(Some(0), |t| table_region(t, i32::from(h.x), i32::from(h.y)));
                past_table |= region.is_none();
                self.ai_region_is_safe(p as u8, region.unwrap_or(0))
            }
        });
        if past_table {
            self.mark_past_region_table();
        }
        if !found {
            return false;
        }
        let ai = self.ai_mut();
        let mut g = ai.guard_lists[p];
        while g != NONE {
            let r = &mut ai.guards.rec[usize::from(g)];
            if r.parent.is_none() && r.previous_update != 0 && tank_form(r.unit_id) == id {
                r.previous_update = 1;
            }
            g = ai.guards.next[usize::from(g)];
        }
        true
    }

    /// `attach_guard_ai_to_unit(g, unit)`: the unit fills the record, which
    /// sends it to its place. Whatever the record now is, it is written.
    pub(super) fn attach_guard_ai_to_unit(&mut self, g: u16, u: Slot) {
        let r = &mut self.ai_mut().guards.rec[usize::from(g)];
        r.home = r.other_home;
        r.parent = u;
        self.units[u].held.ai = UnitAi::Guard(g);
    }

    /// The `reassign_guard_ai_unit_to_region` walk of a region sending its
    /// military: each of the player's guards out of a bunker standing in the target, among
    /// what the square of 0x100 around the target's center finds, joins the target's
    /// military, its record left unassigned.
    pub(super) fn reassign_guards_to_region(&mut self, p: u8, target: u16) {
        let c = self.region_center(target);
        let mut found = self.query.take();
        self.finder
            .border_query(super::reinforce::square(c, 0x100), &mut found);
        for &u in found.iter() {
            let x = &self.units[u];
            if matches!(x.held.ai, UnitAi::Guard(_))
                && x.status_flags & status::IN_BUNKER == 0
                && x.player == p
                && self.unit_region(u) == target
            {
                self.ai_remove_unit(u, false);
                self.add_military_ai((p, target), u, true);
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// AI Guard (0xA0; `order_ai_guard`), gated, a guard's idle order: every 15
    /// frames, a spell or a target first; at home, Computer AI; away, back home (a sieged tank
    /// unsieging first). An Observer stays.
    pub(crate) fn order_ai_guard(&mut self, u: Slot) {
        if self.units[u].order_timer != 0 {
            return;
        }
        self.units[u].order_timer = 15;
        if self.ai.is_none() {
            // Only a computer's guard gets this order, so a game without AI data has none.
            let why = "AI Guard in a game without AI data";
            return self.mark_inexact(crate::game::Inexact::NonStock(why));
        }
        if self.ai_spell_cast(u, false) || self.ai_update_attack_target(u, true) {
            return;
        }
        let id = self.units[u].unit_id.0;
        if id == 0x54 {
            return;
        }
        let UnitAi::Guard(g) = self.unit_ai(u) else {
            self.issue_immediate_order_without_target(u, COMPUTER_AI);
            return;
        };
        let home = self.ai().guards.rec[usize::from(g)].home;
        if self.units[u].flingy.position == home {
            self.issue_immediate_order_without_target(u, COMPUTER_AI);
            return;
        }
        if id == SIEGE_MODE {
            self.issue_order_without_target(u, OrderId(0x63), false);
        }
        let target = crate::flingy::Target {
            pos: home,
            unit: Slot::NONE,
        };
        self.prepare_issue_order(u, OrderId(0xa3), target, crate::orders::NO_FOW, false);
        self.begin_next_queued_or_idle_order(u);
    }

    /// Computer Return (0xA3; `order_ai_return`), gated: a target first (a Medic
    /// heals); walk to the order's point; arrived, a guard's home is where it stopped and it
    /// guards. A unit without AI stays in the order; one with other AI goes to Computer AI.
    pub(crate) fn order_ai_return(&mut self, u: Slot) {
        if self.ai_update_attack_target(u, true) {
            return;
        }
        if self.units[u].unit_id.0 == 0x22 {
            self.order_medic_idle(u);
            if self.units[u].order.0 != 0xa3 {
                return;
            }
        }
        if self.units[u].order_state == 0 {
            let to = self.units[u].order_target.pos;
            if !self.set_unit_move_target_position(u, to) {
                return;
            }
            self.units[u].order_state = 1;
        }
        match self.unit_ai(u) {
            UnitAi::None => return,
            UnitAi::Guard(_) => {}
            _ => {
                self.issue_immediate_order_without_target(u, COMPUTER_AI);
                return;
            }
        }
        if self.reached(u) == 0 {
            return;
        }
        let at = self.units[u].flingy.position;
        self.set_guard_ai_home(u, at);
        self.issue_immediate_order_without_target(u, OrderId(0x02));
    }
}
