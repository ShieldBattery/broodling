//! A unit with AI hit by something it cannot see (`computer-ai-military.md` 7):
//! `ai_request_detection_for_invisible_target` asks its region's detector, a Comsat, the
//! nearest free detector or a Queen for help.

use super::{NONE, UnitAi, flag};
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::approximate_distance;
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::unit::status;
use broodling_rules::OrderId;

const SCIENCE_VESSEL: u16 = 0x09;
const OVERLORD: u16 = 0x2a;
const QUEEN: u16 = 0x2d;
const OBSERVER: u16 = 0x54;
const LURKER: u16 = 0x67;
const COMSAT: u16 = 0x6b;
const BUNKER: u16 = 0x7d;
const AI_PATROL: OrderId = OrderId(0x9f);
const SCANNER_SWEEP: OrderId = OrderId(0x8b);
const COMPUTER_RETURN: OrderId = OrderId(0xa3);
const ENSNARE: OrderId = OrderId(0x92);
const SCANNER_TECH: usize = 4;
const ENSNARE_TECH: u8 = 0x11;
/// The orders a detector is free in: 0x7A (as read), Computer AI, AI Patrol, AI Guard and
/// Computer Return (the bits 0x26400000001 over `order - 0x7A`).
const FREE: [u8; 5] = [0x7a, 0x9c, 0x9f, 0xa0, 0xa3];

impl Game {
    /// `ai_request_detection_for_invisible_target(unit, target)`: the player's
    /// flag 0x100 is set. The unit's region (its military record's, or a guard's region at its
    /// other home) sends its detector to the unit by AI Patrol. Otherwise, walking the player's
    /// units, the first completed Comsat with a scan's energy and not scanning scans the target
    /// when the unit is a loaded Bunker or armed and not a worker, which ends the request;
    /// else the nearest free, unblinded Science Vessel, Observer or empty Overlord returns to
    /// the unit (0xA3) and the nearest Queen that can ensnare casts at the target.
    pub(crate) fn ai_request_detection(&mut self, u: Slot, t: Slot) {
        let ai = self.unit_ai(u);
        if ai == UnitAi::None {
            return;
        }
        let p = self.units[u].player;
        self.ai_mut().players[usize::from(p)].flags |= flag::ATTACK_PREPARED;
        let region = match ai {
            UnitAi::Military(m) => Some(self.ai().military.rec[usize::from(m)].region),
            UnitAi::Guard(g) => {
                let home = self.ai().guards.rec[usize::from(g)].other_home;
                Some((p, self.region_at_point(home)))
            }
            _ => None,
        };
        if let Some((rp, r)) = region.filter(|&(_, r)| r != NONE) {
            let d = self.ai().region(rp, r).detector;
            if d.is_some() {
                return self.issue_immediate_order_targeting(d, AI_PATROL, u);
            }
        }
        let scans = (self.units[u].unit_id.0 == BUNKER && self.has_passengers(u))
            || (self.has_attack_capability(u) && !self.unit_is_worker(u));
        let at = self.unit_pos(u);
        let dist = |g: &Self, c: Slot| {
            let q = g.unit_pos(c);
            approximate_distance(
                i32::from(q.x) - i32::from(at.x),
                i32::from(q.y) - i32::from(at.y),
            ) as u32
        };
        let (mut det, mut det_d) = (Slot::NONE, 9_999_999u32);
        let (mut queen, mut queen_d) = (Slot::NONE, 9_999_999u32);
        let mut c = self.units.players[usize::from(p)].head();
        while let Some(x) = c.get() {
            c = crate::list::next_of(&self.units.player_links, x);
            if self.removed_or_dying(x) {
                continue;
            }
            let r = &self.units[x];
            match r.unit_id.0 {
                SCIENCE_VESSEL | OBSERVER | OVERLORD => {
                    if (r.unit_id.0 == OVERLORD && self.has_passengers(x))
                        || r.blind != 0
                        || !FREE.contains(&r.order.0)
                    {
                        continue;
                    }
                    let d = dist(self, x);
                    if d < det_d {
                        (det, det_d) = (x, d);
                    }
                }
                QUEEN => {
                    if !self.can_attack_unit(u, t, true) || self.units[t].unit_id.0 == LURKER {
                        continue;
                    }
                    let cost = self.energy_cost_of(ENSNARE.0);
                    let p = self.units[x].player;
                    if self.lacks_energy(x, cost)
                        || !self.check_tech_use_requirements(ENSNARE_TECH, p, x)
                    {
                        continue;
                    }
                    let d = dist(self, x);
                    if d < queen_d {
                        (queen, queen_d) = (x, d);
                    }
                }
                COMSAT if r.status_flags & status::COMPLETED != 0 && scans => {
                    let cost = self.tech_energy(SCANNER_TECH) << 8;
                    if !self.lacks_energy(x, cost) && self.units[x].order != SCANNER_SWEEP {
                        return self.issue_immediate_order_targeting(x, SCANNER_SWEEP, t);
                    }
                }
                _ => {}
            }
        }
        if det.is_some() {
            let to = Target {
                pos: at,
                unit: Slot::NONE,
            };
            self.issue_immediate_order(det, COMPUTER_RETURN, to, NO_FOW);
        }
        if queen.is_some() {
            // Unreached: the Queen needs `can_attack_unit(unit, target, 1)`, whose detection
            // test is the very one `ai_unit_was_hit` asked for. Only `attack_unit`'s tail for
            // a sieged tank, itself marked inexact, asks with a target the unit
            // may see.
            self.ai_unbuilt("an AI Queen ensnaring for detection");
            let to = Target {
                pos: self.unit_pos(t),
                unit: Slot::NONE,
            };
            self.issue_immediate_order(queen, ENSNARE, to, NO_FOW);
        }
    }
}
