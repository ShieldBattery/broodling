//! A military unit's turns (`computer-ai-military.md` 4): its 0x9C turn, the Medic's, the
//! retreat to the nearest town region, and the orders a region gives its military when it has
//! targets.

use super::UnitAi;
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::approximate_distance;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;

const MEDIC: u16 = 0x22;
const MARINE: u16 = 0x00;
const FIREBAT: u16 = 0x20;
const BUNKER: u16 = 0x7d;
const LURKER: u16 = 0x67;
/// The types `ai_spell_cast` does anything for: Ghost, Science Vessel, Battlecruiser, Medic,
/// Queen, Defiler, Corsair, Dark Archon, High Templar, Arbiter.
const CASTERS: [u16; 10] = [0x01, 0x09, 0x0c, 0x22, 0x2d, 0x2e, 0x3c, 0x3f, 0x43, 0x47];

impl Game {
    /// The Medic's 0x9C turn, before the test for AI: a Medic whose military region is idle
    /// retreats, any other heals.
    pub(super) fn ai_medic_turn(&mut self, u: Slot) {
        if self.military_ai_unit_region_is_idle(u) {
            self.ai_try_retreat_to_nearest_town_region(u);
        } else {
            self.issue_immediate_order_without_target(u, OrderId(0xaf));
        }
    }

    /// `military_ai_unit_region_is_idle(unit)`: military AI in a state-0 region.
    fn military_ai_unit_region_is_idle(&self, u: Slot) -> bool {
        let UnitAi::Military(m) = self.unit_ai(u) else {
            return false;
        };
        let (p, r) = self.ai().military.rec[usize::from(m)].region;
        self.ai().region(p, r).state == 0
    }

    /// `ai_try_retreat_to_nearest_town_region(unit)`: a unit outside a town
    /// region (state 4 or 5 holding a worker or building of its player) goes to the nearest
    /// one's centre, its military record moving there.
    pub(super) fn ai_try_retreat_to_nearest_town_region(&mut self, u: Slot) -> bool {
        let ai = self.unit_ai(u);
        if ai == UnitAi::None {
            return false;
        }
        let p = self.units[u].player;
        let town = |g: &mut Self, r: u16| {
            matches!(g.ai().region(p, r).state, 4 | 5) && g.has_worker_or_building(p, r)
        };
        let here = self.unit_region(u);
        if town(self, here) {
            return false;
        }
        let pos = self.units[u].flingy.position;
        let mut best = (9_999_999i32, None);
        for r in 1..self.ai().region_count {
            if !town(self, r) {
                continue;
            }
            let c = self.region_centre(r);
            let d = approximate_distance(
                i32::from(c.x) - i32::from(pos.x),
                i32::from(c.y) - i32::from(pos.y),
            );
            if d < best.0 {
                best = (d, Some(c));
            }
        }
        let Some(c) = best.1 else {
            return false;
        };
        if matches!(ai, UnitAi::Military(_)) {
            self.ai_remove_unit(u, false);
            let r = self.region_at_point(c);
            self.add_military_ai((p, r), u, true);
        }
        let order = if matches!(self.units[u].order.0, 0x6f | 0x70) {
            0x70
        } else if self.units[u].unit_id.0 == MEDIC {
            0xb1
        } else {
            0x06
        };
        let target = Target {
            pos: c,
            unit: Slot::NONE,
        };
        self.issue_immediate_order(u, OrderId(order), target, crate::orders::NO_FOW);
        true
    }

    /// `unit_ai_military(unit)`: a Marine or Firebat looks for a Bunker of its
    /// region to enter; a caster may cast; a target may be taken; otherwise the unit stops in
    /// its region (or the state-1 gathering point) or is sent back to it.
    pub(super) fn unit_ai_military(&mut self, u: Slot, m: u16) {
        let rec = self.ai().military.rec[usize::from(m)];
        if rec.parent != u || self.unit_is_building(u) {
            return;
        }
        let (p, r) = rec.region;
        let id = self.units[u].unit_id.0;
        if matches!(id, MARINE | FIREBAT) && self.bunker_to_enter(u, r).is_some() {
            self.ai_unbuilt("a computer unit entering a bunker");
            return;
        }
        if self.ai_spell_cast(u, false) {
            return;
        }
        if self.ai_update_attack_target(u, true) {
            return;
        }
        let mut dest = r;
        if self.ai().region(p, r).state == 1 {
            if self.ai().region(p, r).slowest_military.is_none() {
                self.ai_region_update_slowest_military(p, r);
            }
            let slowest = self.ai().region(p, r).slowest_military;
            if slowest.is_some() {
                let ai = self.ai();
                let waiting = ai.military.iter(ai.region(p, r).military).any(|x| {
                    let q = &self.units[ai.military.rec[usize::from(x)].parent];
                    q.status_flags & status::COMPLETED == 0 || matches!(q.order.0, 0x6a | 0x96)
                });
                if waiting {
                    dest = self.unit_region(slowest);
                }
            }
        }
        if self.unit_region(u) == dest {
            self.stop_moving_and_reset_target_waypoint(u);
        } else {
            let c = self.region_centre(dest);
            self.ai_issue_military_order(u, 0x0e, c);
        }
    }

    /// `ai_spell_cast(unit, react)`: nothing for a type without a spell, nor,
    /// unless reacting to a hit, while the player's second countdown
    /// (`ai_player_can_cast_spell`) runs; the casts are not built.
    pub(crate) fn ai_spell_cast(&mut self, u: Slot, react: bool) -> bool {
        let pl = usize::from(self.units[u].player);
        if CASTERS.contains(&self.units[u].unit_id.0)
            && pl < super::PLAYERS
            && (react || self.ai().players[pl].cooldowns[1] == 0)
        {
            self.ai_unbuilt("an AI's spell cast");
        }
        false
    }

    /// The Bunker search of `unit_ai_military`: the first Bunker of the unit's player among the
    /// units the finder returns for region `r`, standing in it, that the unit can enter (a
    /// Firebat skips one holding a Firebat).
    fn bunker_to_enter(&mut self, u: Slot, r: u16) -> Option<Slot> {
        let terrain = self.world.terrain()?;
        let a = terrain.regions().regions()[usize::from(r)].area;
        let mut found = self.query.take();
        self.finder.border_query(
            crate::finder::Rect::new(a.left, a.top, a.right, a.bottom),
            &mut found,
        );
        let player = self.units[u].player;
        let firebat = self.units[u].unit_id.0 == FIREBAT;
        let hit = found.iter().copied().find(|&c| {
            let x = &self.units[c];
            x.unit_id.0 == BUNKER
                && x.player == player
                && self.unit_region(c) == r
                && !(firebat
                    && (0..8).any(|i| {
                        let s = self.passenger(c, i);
                        s.is_some() && self.units[s].unit_id.0 == FIREBAT
                    }))
                && self.can_enter_transport(u, c)
        });
        found.clear();
        self.query.give(found);
        hit
    }

    /// `ai_region_update_target`'s orders: with both an air and a ground target,
    /// each military unit with no order target that can attack either and is not already
    /// attack-moving takes immediate 0x9C; a burrowed one (but a Lurker with a target)
    /// unburrows, with 0x9C queued behind if nothing is.
    pub(super) fn ai_region_order_military(&mut self, p: u8, r: u16) {
        let reg = *self.ai().region(p, r);
        let (air, ground) = (reg.air_target, reg.ground_target);
        let mut m = reg.military;
        while m != super::NONE {
            let u = self.ai().military.rec[usize::from(m)].parent;
            m = self.ai().military.next[usize::from(m)];
            let own = match self.unit_ai(u) {
                UnitAi::Military(x) => self.ai().military.rec[usize::from(x)].parent == u,
                _ => false,
            };
            let x = &self.units[u];
            let t = x.order_target.unit;
            if !own
                || self.unit_is_building(u)
                || x.status_flags & (status::ORDER_NOT_INTERRUPTIBLE | status::NO_BREAK) != 0
                || t == ground
                || t == air
                || matches!(x.order.0, 0x0e | 0x9d | 0x9e)
                || self.can_transport_units(u)
            {
                continue;
            }
            let ok = (ground.is_some() && self.can_attack_unit(u, ground, true))
                || (air.is_some() && self.can_attack_unit(u, air, true));
            if !ok {
                continue;
            }
            if self.units[u].status_flags & status::BURROWED != 0 {
                // A Lurker with a target stays under.
                if self.units[u].unit_id.0 != LURKER || t.is_none() {
                    self.begin_unburrow(u);
                    if self.units[u].order_queue.head().is_none() {
                        self.issue_order_without_target(u, OrderId(0x9c), false);
                    }
                }
            } else if t.is_none() {
                self.issue_immediate_order_without_target(u, OrderId(0x9c));
            }
        }
    }
}
