//! A town's upgrades, techs and add-ons, and the Observer (`computer-ai-towns.md` 2.4, 2.8):
//! what a town counts as having of an upgrade or tech, and what a producer does with an
//! upgrade (kind 5), tech (6), add-on (7) or Observer (8) request at the top of the heap.
//! Nothing here draws.
//!
//! No kind-5 or kind-6 path checks the town, the race or the producer's type: every building AI
//! of the player that polls the request runs the requirement check, which picks the producer.

use super::{Context, Request, flag};
use crate::flingy::Target;
use crate::game::Game;
use crate::list::Slot;
use broodling_rules::{OrderId, UnitId};

const RESEARCH: OrderId = OrderId(0x4b);
const UPGRADE: OrderId = OrderId(0x4c);
const PLACE_ADDON: OrderId = OrderId(0x24);
const TRAIN: OrderId = OrderId(0x26);
const OBSERVER: u16 = 0x54;

impl Game {
    /// What a town has of an upgrade: the player's level plus each of its live units in order
    /// Upgrade on it (normally 0 or 1). The maximum level is not consulted.
    pub(super) fn ai_upgrade_have(&self, player: u8, id: u8) -> u32 {
        let level = u32::from(self.players.upgrade_level(player, id));
        let upgrading = self
            .units
            .player_units(player)
            .filter(|&u| {
                let r = &self.units[u];
                !self.removed_or_dying(u) && r.order == UPGRADE && r.building.upgrade == id
            })
            .count();
        level + upgrading as u32
    }

    /// What a town has of a tech: 1 if researched (Medieval Man does not count) or being
    /// researched by a live unit of the player's, else 0.
    pub(super) fn ai_tech_have(&self, player: u8, id: u8) -> u32 {
        let researched = self
            .players
            .tech_researched
            .get(usize::from(player))
            .and_then(|row| row.get(usize::from(id)))
            .is_some_and(|&r| r != 0);
        let researching = || {
            self.units.player_units(player).any(|u| {
                let r = &self.units[u];
                !self.removed_or_dying(u) && r.order == RESEARCH && r.building.tech == id
            })
        };
        u32::from(researched || researching())
    }

    /// Kinds 5 and 6 of `ai_try_progress_spending_request`: the requirement check, whose
    /// failure on a discarding error code discards the request and has the producer retry (its
    /// result dropped); else the affordability and the start. The caller waits 45 frames
    /// whatever happens.
    pub(super) fn ai_progress_research(&mut self, p: usize, u: Slot, top: Request) {
        let id = top.id as u8;
        let upgrade = top.kind == 5;
        let met = if upgrade {
            self.check_upgrade_requirements(id, p as u8, u)
        } else {
            self.check_tech_research_requirements(id, p as u8, u)
        };
        if !met {
            self.handle_failed_request(p, u);
            return;
        }
        // `ai_can_afford_upgrade_request` and `ai_can_afford_tech_request`:
        // the player's resources (signed), then the turn's budget, no supply.
        let (m, g) = if upgrade {
            self.upgrade_cost(p as u8, id)
        } else {
            let t = usize::from(id);
            (self.tech_minerals(t), self.tech_gas(t))
        };
        let a = &self.ai().players[p];
        let budget = a.minerals_available >= u32::from(m) && a.gas_available >= u32::from(g);
        if !self.can_pay(p as u8, m, g) || !budget {
            return;
        }
        let started = if upgrade {
            self.start_upgrade(u, id)
        } else {
            self.start_research(u, id)
        };
        if started {
            let order = if upgrade { UPGRADE } else { RESEARCH };
            self.issue_immediate_order_without_target(u, order);
            self.finish_request(p, true);
        }
    }

    /// Kind 7: an add-on for the producer's own town, which the add-on's units program makes
    /// the parent. Its spot, or else (campaign AI only) a remembered search near it; found, the
    /// request completes and the parent goes to place it, its queue emptied; not found, a
    /// discard and the retry. The caller waits 45 frames whatever happens.
    pub(super) fn ai_progress_addon(&mut self, p: usize, u: Slot, town: u16, top: Request) {
        if top.context != Context::Town(town) {
            return;
        }
        let id = UnitId(top.id);
        if !self.unit_matches_race(u, top.id) || !self.check_unit_requirements(id, p as u8, u) {
            self.handle_failed_request(p, u);
            return;
        }
        if !self.ai_can_afford(p, id) {
            return;
        }
        // `ai_place_building_near_worker(unit, id, &out, 0)`.
        let at = self.units[u].flingy.position;
        let mut out = self.ai_place_building_near(u, id, at, false, 3);
        if out.is_none() && self.ai().players[p].flags & flag::CAMPAIGN != 0 {
            out = self.ai_place_building_near(u, id, at, true, 0x40);
        }
        let Some(pos) = out else {
            self.finish_request(p, false);
            self.ai_progress_request(u);
            return;
        };
        let owner = usize::from(self.ai().towns.rec[usize::from(town)].player);
        self.finish_request(owner, true);
        let target = Target {
            pos,
            unit: Slot::NONE,
        };
        self.issue_immediate_order(u, PLACE_ADDON, target, crate::orders::NO_FOW);
        self.clear_build_queue(u);
        self.units[u].building.addon_type = top.id;
    }

    /// Kind 8, the Observer, for any producer of the player's (no town test): true only when
    /// it starts one, its queue slot written as kind 5 with no context.
    pub(super) fn ai_progress_observer(&mut self, p: usize, u: Slot, top: Request) -> bool {
        if top.id != OBSERVER {
            return false;
        }
        let id = UnitId(OBSERVER);
        if !self.unit_matches_race(u, OBSERVER) || !self.check_unit_requirements(id, p as u8, u) {
            self.handle_failed_request(p, u);
            return false;
        }
        if !self.ai_can_afford(p, id) {
            return false;
        }
        if self.ai_unit_limit_reached(p, OBSERVER) {
            self.finish_request(p, false);
            return false;
        }
        if !self.prepare_ai_build_unit(u, id, 5, Context::None) {
            return false;
        }
        self.set_secondary_order(u, TRAIN);
        self.finish_request(p, true);
        true
    }

    /// The Protoss part of `ai_train_military`'s tail: under two Observers (all
    /// counted), the rest asked for at 0x50 as kind 8 with no context, each cost added
    /// (`ai_request_unit_without_prerequisites`).
    pub(super) fn ai_request_observers(&mut self, p: usize) {
        let have = self.players.all.by_type[usize::from(OBSERVER)][p].max(0) as u32;
        for _ in have..2 {
            self.add_request_cost(p, 8, OBSERVER);
            self.enqueue_request(p, 8, OBSERVER, 0x50, Context::None);
        }
    }
}
