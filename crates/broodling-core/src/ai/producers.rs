//! A producer at the top of the spending heap (`computer-ai-towns.md` 2.8): what a building's
//! AI does with the top request between spending turns (`ai_try_progress_spending_request`),
//!a failed request's discard and retry, an idle or rich producer's own request,
//! and the Mutalisk or Hydralisk a morph request takes. Nothing here draws.

use super::{Context, UnitAi, flag};
use crate::game::Game;
use crate::list::Slot;
use broodling_rules::{OrderId, UnitId};

/// Requirement errors that discard a request (`handle_failed_ai_spending_request`).
const DISCARDING_ERRORS: u32 = 0xa0_2184;
const LARVA: u16 = 0x23;

impl Game {
    /// What a building's AI does with the top request (`ai_try_progress_spending_request`
    /// after its unit-type branches): true to wait 45 frames, false 3. A started
    /// building morph (kind 3) or Observer (8), anything of kinds 4 to 7 and an empty heap that
    /// asks for nothing return true; a discard's retry is not this call's result.
    pub(super) fn ai_progress_request(&mut self, u: Slot) -> bool {
        let p = usize::from(self.units[u].player);
        let town = match self.unit_ai(u) {
            UnitAi::Building(b) => self.ai().buildings.rec[usize::from(b)].town,
            _ => return true,
        };
        if p >= super::PLAYERS {
            self.mark_ai_player_past_7();
            return true;
        }
        // A rich player's idle producer asks for its pending or default unit first, at
        // priority 160; a request so made is tried without the discard's retry.
        let suppress = self.players.minerals[p] as i32 > 1500
            && self.players.gas[p] as i32 > 1500
            && !self.has_active_or_queued_construction(u)
            && self.ai_request_for_idle_producer(p, u, 0xa0);
        let Some(top) = self.top_request(p) else {
            if self.ai_request_for_idle_producer(p, u, 0x32) {
                return self.ai_try_start_unit_request(p, u, true);
            }
            return true;
        };
        let id = UnitId(top.id);
        match top.kind {
            1 | 2 => self.ai_try_start_unit_request(p, u, suppress),
            3 => {
                if !self.ai_can_afford(p, id) {
                    return false;
                }
                if top.id == 0x2a {
                    if self.units[u].unit_id.0 == LARVA
                        && self.prepare_ai_build_unit(u, id, 3, Context::Town(town))
                    {
                        self.issue_immediate_order_without_target(u, OrderId(0x2a));
                        self.finish_request(p, true);
                    }
                    return false;
                }
                if !matches!(top.id, 0x84 | 0x85 | 0x89 | 0x90 | 0x92)
                    || top.context != Context::Town(town)
                {
                    return false;
                }
                if !self.unit_matches_race(u, top.id)
                    || !self.check_unit_requirements(id, p as u8, u)
                {
                    self.handle_failed_request(p, u);
                    return false;
                }
                if !self.prepare_build_unit(u, id) {
                    return false;
                }
                self.issue_immediate_order_without_target(u, OrderId(0x2b));
                self.finish_request(p, true);
                true
            }
            4 => {
                if top.context != Context::Town(town)
                    || !self.unit_matches_race(u, top.id)
                    || !self.check_unit_requirements(id, p as u8, u)
                    || !self.ai_can_afford(p, id)
                {
                    return true;
                }
                if self.ai_unit_limit_reached(p, top.id) {
                    self.finish_request(p, false);
                    return true;
                }
                if self.prepare_build_unit(u, id) {
                    if self.units[u].unit_id.0 == LARVA {
                        self.issue_immediate_order_without_target(u, OrderId(0x2a));
                    } else {
                        self.set_secondary_order(u, OrderId(0x26));
                    }
                    self.finish_request(p, true);
                }
                true
            }
            5 | 6 => {
                self.ai_progress_research(p, u, top);
                true
            }
            7 => {
                self.ai_progress_addon(p, u, town, top);
                true
            }
            8 => self.ai_progress_observer(p, u, top),
            _ => true,
        }
    }

    /// The discard test of a failed request (`handle_failed_ai_spending_request(p, unit, false,
    /// false)` (unnamed) and its inlined copy): the requirement error code the
    /// game last left, even when the failure was a race mismatch, discards the request on a
    /// discarding code; the producer then tries the next one, whose result is dropped.
    pub(super) fn handle_failed_request(&mut self, p: usize, u: Slot) {
        if self.requirement_discards() {
            self.finish_request(p, false);
            self.ai_progress_request(u);
        }
    }

    /// Whether the last requirement error code is one that discards a request.
    fn requirement_discards(&self) -> bool {
        let e = u32::from(self.requirement_error);
        e <= 23 && DISCARDING_ERRORS >> e & 1 != 0
    }

    /// `prepare_ai_build_unit(unit, id, kind, context)`: `prepare_build_unit` and
    /// what the slot was queued for.
    pub(super) fn prepare_ai_build_unit(
        &mut self,
        u: Slot,
        id: UnitId,
        kind: u8,
        context: Context,
    ) -> bool {
        let cur = usize::from(self.units[u].current_build_slot);
        let slot = (0..5)
            .map(|k| (cur + k) % 5)
            .find(|&s| self.units[u].build_queue[s] == 0xe4);
        if !self.prepare_build_unit(u, id) {
            return false;
        }
        if let (Some(s), UnitAi::Building(b)) = (slot, self.unit_ai(u)) {
            let rec = &mut self.ai_mut().buildings.rec[usize::from(b)];
            rec.queue_kind[s] = kind;
            rec.queue_context[s] = context;
        }
        true
    }

    /// `ai_request_unit_for_idle_producer(p, producer, priority)`: a pending
    /// `train` unit is asked for. Whether the heap then holds a request; trying it is the
    /// caller's.
    fn ai_request_for_idle_producer(&mut self, p: usize, u: Slot, priority: u8) -> bool {
        if self.ai_assignment_blocked(u) || self.units[u].secondary_order.0 != 0x17 {
            return false;
        }
        let pending = self.ai().players[p].train_unit_id;
        if pending == 0 {
            let a = &self.ai().players[p];
            if self.players.minerals[p] as i32 >= 600
                && self.players.gas[p] as i32 >= 300
                && a.flags & flag::DEFAULT_BUILD_OFF == 0
            {
                return self.ai_request_default_army(p, u, priority);
            }
            return false;
        }
        self.ai_mut().players[p].train_unit_id = 0;
        let id = pending - 1;
        // A guard waiting for this type is brought forward and the producer makes its army.
        if self.expedite_unassigned_guards(p, id) {
            return self.ai_request_default_army(p, u, priority);
        }
        if id == 0xe4 {
            return false;
        }
        let ctx = Context::Region(p as u8, self.unit_region(u));
        self.ai_request_unit(p, ctx, id, priority, true, true);
        self.top_request(p).is_some()
    }

    /// The default army of `ai_request_unit_for_idle_producer`: by producer, the first unit
    /// it may make (requirements met and under the defined maximum, or only under the
    /// maximum where noted), asked for without bypassing the army comparison.
    fn ai_request_default_army(&mut self, p: usize, u: Slot, priority: u8) -> bool {
        // Each choice: (unit, whether only its maximum is tested).
        let (first, second) = match self.units[u].unit_id.0 {
            LARVA => ((0x26, false), Some((0x2b, false))),
            0x6f => ((0x00, true), Some((0x01, false))),
            0x71 => ((0x03, false), Some((0x05, false))),
            0x72 => ((0x08, true), Some((0x0c, false))),
            0x9b => ((0x53, false), None),
            0xa0 => ((0x42, false), Some((0x41, true))),
            0xa7 => ((0x46, true), Some((0x48, false))),
            _ => return false,
        };
        // `ai_unit_request_is_blocked`, or the maximum alone.
        let blocked = |g: &mut Self, (id, limit_only): (u16, bool)| {
            (!limit_only && !g.check_unit_requirements(UnitId(id), p as u8, u))
                || g.ai_unit_limit_reached(p, id)
        };
        let id = if !blocked(self, first) {
            first.0
        } else if let Some(s) = second
            && !blocked(self, s)
        {
            s.0
        } else {
            return false;
        };
        let ctx = Context::Region(self.units[u].player, self.unit_region(u));
        self.ai_request_unit(p, ctx, id, priority, true, false);
        self.top_request(p).is_some()
    }

    /// `ai_try_start_unit_spending_request(p, producer, suppress)` for a military
    /// or guard request: true only when it starts the unit. A race mismatch takes the failed
    /// requirement path; an unaffordable request is discarded unless the AI is a campaign one.
    fn ai_try_start_unit_request(&mut self, p: usize, u: Slot, suppress: bool) -> bool {
        let Some(top) = self.top_request(p) else {
            return false;
        };
        let id = UnitId(top.id);
        if matches!(top.id, 0x3f | 0x44) {
            self.ai_start_meld(p, top.id);
            return false;
        }
        // A Guardian, Devourer or Lurker morphs from a Mutalisk or Hydralisk of the player's.
        let m = match top.id {
            0x2c | 0x3e => self.find_ai_unit_for_morph(p as u8, 0x2b),
            0x67 => self.find_ai_unit_for_morph(p as u8, 0x26),
            _ => Some(u),
        };
        let Some(m) = m else {
            self.finish_request(p, false);
            return false;
        };
        if !self.unit_matches_race(m, top.id) || !self.check_unit_requirements(id, p as u8, m) {
            if self.requirement_discards() {
                self.discard_and_retry(p, u, suppress);
            }
            return false;
        }
        if !self.ai_can_afford(p, id) {
            if self.ai().players[p].flags & flag::CAMPAIGN == 0 {
                self.discard_and_retry(p, u, suppress);
            }
            return false;
        }
        if self.ai_unit_limit_reached(p, top.id) {
            self.finish_request(p, false);
            return false;
        }
        if m == u {
            if !self.prepare_ai_build_unit(u, id, top.kind, top.context) {
                return false;
            }
        } else {
            // The morpher leaves its AI and takes the request's own at once.
            if !self.prepare_build_unit(m, id) {
                return false;
            }
            self.ai_remove_unit(m, false);
            match (top.kind, top.context) {
                (2, Context::Guard(g)) => self.attach_guard_ai_to_unit(g, m),
                (_, Context::Region(rp, r)) => self.add_military_ai((rp, r), m, true),
                _ => self.ai_unbuilt("a morph request without a region"),
            }
        }
        self.finish_request(p, true);
        if matches!(self.units[m].unit_id.0, LARVA | 0x2b | 0x26) {
            self.issue_immediate_order_without_target(m, OrderId(0x2a));
        } else {
            self.set_secondary_order(m, OrderId(0x26));
        }
        true
    }

    /// `find_ai_mutalisk_for_morph` and `find_ai_hydralisk_for_morph`:
    ///the first of the player's units of the type, alive, unprovoked and
    /// without an order target, that is a guard or a military unit of a region in state 0, 4
    /// or 5; else the last military one seen.
    fn find_ai_unit_for_morph(&self, p: u8, ty: u16) -> Option<Slot> {
        let mut fallback = None;
        for x in self.units.player_units(p) {
            let r = &self.units[x];
            if self.removed_or_dying(x)
                || r.unit_id.0 != ty
                || r.previous_attacker.is_some()
                || r.order_target.unit.is_some()
            {
                continue;
            }
            match self.unit_ai(x) {
                UnitAi::Guard(_) => return Some(x),
                UnitAi::Military(mi) => {
                    fallback = Some(x);
                    let (rp, rr) = self.ai().military.rec[usize::from(mi)].region;
                    if matches!(self.ai().region(rp, rr).state, 0 | 4 | 5) {
                        return Some(x);
                    }
                }
                _ => {}
            }
        }
        fallback
    }

    /// A discard, then the producer's next request unless suppressed; its result is dropped.
    fn discard_and_retry(&mut self, p: usize, u: Slot, suppress: bool) {
        self.finish_request(p, false);
        if !suppress {
            self.ai_progress_request(u);
        }
    }
}
