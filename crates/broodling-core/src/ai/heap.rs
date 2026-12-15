//! The spending heap (`computer-ai-towns.md` 2.5): a player's requests, ordered by priority, and
//! the costs they add to the turn's needs.

use super::towns::GAS_BUILDING;
use super::{Context, Request};
use crate::game::Game;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// The ids whose cost a completed or discarded request does not release.
const UNRELEASED: [u16; 5] = [0x2c, 0x3e, 0x3f, 0x44, 0x67];

impl Game {
    /// The heap kind of a town's unit request: a worker, an add-on or anything else.
    pub(super) fn unit_request_kind(id: u16) -> u8 {
        let f = units::SPECIAL_ABILITY_FLAGS[usize::from(id)];
        if f & special_ability::WORKER != 0 {
            4
        } else if f & special_ability::ADDON != 0 {
            7
        } else {
            3
        }
    }

    /// `ai_enqueue_town_spending_request`.
    pub(super) fn enqueue_town_request(&mut self, p: usize, t: u16, kind: u8, id: u16, prio: u8) {
        let kind = match kind {
            1 => 5,
            2 | 3 => 6,
            _ => Self::unit_request_kind(id),
        };
        self.add_request_cost(p, kind, id);
        self.enqueue_request(p, kind, id, prio, Context::Town(t));
    }

    /// `ai_enqueue_town_unit_spending_request`: dropped within 30 seconds of one
    /// of the player's buildings being hit, unless for gas or urgent.
    pub(super) fn enqueue_town_unit_request(&mut self, p: usize, t: u16, id: u16, prio: u8) {
        let stamp = self.ai().players[p].request_stamp_second;
        let fresh = stamp != 0 && self.triggers.elapsed_seconds.wrapping_sub(stamp) < 30;
        let gas = self.ai_race(p).is_some_and(|r| GAS_BUILDING[r] == id);
        if fresh && !gas && prio != 0x8c {
            return;
        }
        let kind = Self::unit_request_kind(id);
        self.add_request_cost(p, kind, id);
        self.enqueue_request(p, kind, id, prio, Context::Town(t));
    }

    /// `add_ai_spending_request_cost`: the cost joins the turn's needs.
    pub(super) fn add_request_cost(&mut self, p: usize, kind: u8, id: u16) {
        let (m, g, s) = self.request_cost(p, kind, id);
        let a = &mut self.ai_mut().players[p];
        a.mineral_need = a.mineral_need.wrapping_add(m);
        a.gas_need = a.gas_need.wrapping_add(g);
        a.supply_need = a.supply_need.wrapping_add(s);
    }

    /// A request's cost to player `p`: an upgrade's next level (`get_upgrade_ai_cost`,
    /// at the level the player has now), a tech's (`get_tech_ai_cost`),
    /// both without supply; else `get_unit_ai_cost`: a unit's cost, its supply
    /// doubled for two per egg.
    fn request_cost(&self, p: usize, kind: u8, id: u16) -> (u32, u32, u32) {
        match kind {
            5 => {
                let (m, g) = self.upgrade_cost(p as u8, id as u8);
                return (u32::from(m), u32::from(g), 0);
            }
            6 => {
                let t = usize::from(id as u8);
                return (
                    u32::from(self.tech_minerals(t)),
                    u32::from(self.tech_gas(t)),
                    0,
                );
            }
            _ => {}
        }
        let i = usize::from(id).min(227);
        let mut s = units::SUPPLY_REQUIRED[i];
        if units::SPECIAL_ABILITY_FLAGS[i] & special_ability::TWO_UNITS_IN_ONE_EGG != 0 {
            s = s.wrapping_mul(2);
        }
        (
            u32::from(self.unit_minerals(i)),
            u32::from(self.unit_gas(i)),
            u32::from(s),
        )
    }

    /// `ai_enqueue_spending_request`: the defined maximum may drop a worker or
    /// military request; a full heap overwrites its last slot; then the request sifts up past
    /// lower priorities.
    pub(super) fn enqueue_request(
        &mut self,
        p: usize,
        kind: u8,
        id: u16,
        priority: u8,
        context: Context,
    ) {
        if matches!(kind, 1 | 2 | 4 | 8) && id < 228 && self.ai_unit_limit_reached(p, id) {
            return;
        }
        let a = &mut self.ai_mut().players[p];
        let mut i = usize::from(a.request_count);
        if i == super::REQUESTS {
            i = super::REQUESTS - 1;
        } else {
            a.request_count += 1;
        }
        a.requests[i] = Request {
            priority,
            kind,
            id,
            context,
        };
        while i > 0 {
            let parent = (i - 1) / 2;
            if a.requests[i].priority <= a.requests[parent].priority {
                break;
            }
            a.requests.swap(i, parent);
            i = parent;
        }
    }

    /// `ai_unit_limit_reached(p, id)`.
    pub(super) fn ai_unit_limit_reached(&self, p: usize, id: u16) -> bool {
        let l = self.ai().players[p].build_limits[usize::from(id)];
        if l == 0 {
            return false;
        }
        if l == 0xff {
            return true;
        }
        let all = &self.players.all.by_type;
        let mut n = all[usize::from(id)][p];
        if id == 5 {
            n += all[0x1e][p];
        }
        n as u32 >= u32::from(l)
    }

    /// `pop_ai_spending_request`: the last request moves to the top and sifts
    /// down; of two equal children the right one rises.
    pub(super) fn pop_request(&mut self, p: usize) {
        let a = &mut self.ai_mut().players[p];
        let was = usize::from(a.request_count);
        if was == 0 {
            return;
        }
        a.request_count -= 1;
        let count = was - 1;
        if count == 0 {
            return;
        }
        a.requests[0] = a.requests[count];
        if count == 1 {
            return;
        }
        let mut at = 0;
        loop {
            let l = 2 * at + 1;
            if l > count - 1 {
                break;
            }
            let r = l + 1;
            let child = if r >= count || a.requests[l].priority > a.requests[r].priority {
                l
            } else {
                r
            };
            if a.requests[at].priority >= a.requests[child].priority {
                break;
            }
            a.requests.swap(at, child);
            at = child;
        }
    }

    /// `release_ai_spending_request_cost` of the top, then the pop: `consume`
    /// completes the request, otherwise it is discarded.
    pub(super) fn finish_request(&mut self, p: usize, consume: bool) {
        let top = self.ai().players[p].requests[0];
        if !UNRELEASED.contains(&top.id) {
            let (m, g, s) = self.request_cost(p, top.kind, top.id);
            let a = &mut self.ai_mut().players[p];
            a.mineral_need = a.mineral_need.saturating_sub(m);
            a.gas_need = a.gas_need.saturating_sub(g);
            a.supply_need = a.supply_need.saturating_sub(s);
            if consume {
                a.minerals_available = a.minerals_available.wrapping_sub(m);
                a.gas_available = a.gas_available.wrapping_sub(g);
                a.supply_available = a.supply_available.wrapping_sub(s);
            }
        }
        self.pop_request(p);
    }

    /// The top request, if any.
    pub(super) fn top_request(&self, p: usize) -> Option<Request> {
        let a = &self.ai().players[p];
        (a.request_count != 0).then_some(a.requests[0])
    }
}
