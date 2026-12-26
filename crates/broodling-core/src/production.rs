//! Training (`production.md` 1.1, 1.3; `commands.md` 4.4): the Train command's reservation and
//! spend, the build queue, and the producer's secondary order 0x26 with the unit in production.

use crate::events::{Action, Phase, Refusal};
use crate::game::Game;
use crate::list::Slot;
use crate::orders::id as order;
use crate::ruleset::{ClientBuild, LogicFix};
use crate::unit::status;
use broodling_rules::generated::{self, units};
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;
use broodling_rules::{ImageId, OrderId, UnitId};

/// An empty build queue slot.
pub(crate) const NO_UNIT: u16 = 0xe4;
/// Secondary order Train.
pub(crate) const TRAIN: OrderId = OrderId(0x26);
/// The rally's orders: Move and Follow.
const MOVE: OrderId = OrderId(0x06);
const FOLLOW: OrderId = OrderId(0x31);
/// The three eggs a cancel refunds by their queue: larva Egg, Cocoon, Lurker Egg.
const EGG: u16 = 0x24;
const COCOON: u16 = 0x3b;
const LURKER_EGG: u16 = 0x61;
/// What a canceled Cocoon and Lurker Egg go back to.
const MUTALISK: u16 = 0x2b;
const HYDRALISK: u16 = 0x26;
const NYDUS_CANAL: u16 = 0x86;
const ZERG_BIRTH: OrderId = OrderId(0x29);
/// The order signal bit a hatch animation sends.
const HATCHED: u8 = 4;

/// A type's race index (`unit_type_race_index`): 0 Zerg, 1 Terran, 2 Protoss.
pub(crate) fn race(id: UnitId) -> Option<usize> {
    let g = units::STAR_EDIT_GROUP_FLAGS[id.index()];
    [0x1, 0x2, 0x4].iter().position(|&b| g & b != 0)
}

/// The supply a type costs in half supply, as `check_unit_resources_and_supply`
/// leaves it for the AI's budget test: doubled for two units in one egg, and a Lurker less the
/// Hydralisk it morphs from (no type with that subtraction costs nothing or ignores supply).
pub(crate) fn supply_cost(id: UnitId) -> i32 {
    let mut c = i32::from(units::SUPPLY_REQUIRED[id.index()]);
    if units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::TWO_UNITS_IN_ONE_EGG != 0 {
        c *= 2;
    }
    if id.0 == 0x67 {
        c -= i32::from(units::SUPPLY_REQUIRED[usize::from(HYDRALISK)]);
    }
    c
}

/// The supply test of `check_unit_supply`: `used`, `provided` and `max` of the
/// type's race, all in half supply.
pub(crate) fn supply_allows(id: UnitId, used: i32, provided: i32, max: i32) -> bool {
    let c = supply_cost(id);
    if c == 0
        || units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::IGNORE_SUPPLY_CHECK != 0
    {
        return true;
    }
    if used + c > max {
        return false;
    }
    let avail = (provided.min(max) as u32).wrapping_sub(used as u32);
    avail.wrapping_sub(c as u32) as i32 >= 0
}

impl Game {
    /// `check_unit_supply(player, type)`.
    pub(crate) fn check_unit_supply(&self, player: u8, id: UnitId) -> bool {
        let Some(r) = race(id) else {
            return supply_allows(id, 0, 0, crate::players::MELEE_SUPPLY_MAX);
        };
        let p = usize::from(player);
        let used = self.players.all.supply[r][p];
        let max = self.players.supply_max[r][p];
        // Food for Thought: the maximum is available whatever is provided.
        let provided = if self.cheat(crate::cheats::bit::FOOD_FOR_THOUGHT) {
            max
        } else {
            self.players.completed.supply[r][p]
        };
        supply_allows(id, used, provided, max)
    }

    /// `check_unit_resources_and_supply(player, type, check_supply)`.
    pub(crate) fn check_unit_resources_and_supply(
        &self,
        player: u8,
        id: UnitId,
        check_supply: bool,
    ) -> bool {
        let p = usize::from(player);
        let i = id.index();
        self.players.minerals[p] >= u32::from(self.unit_minerals(i))
            && self.players.gas[p] >= u32::from(self.unit_gas(i))
            && (!check_supply || self.check_unit_supply(player, id))
    }

    /// The same check for the None unit id (nothing queued): the gas it costs when it passes.
    /// The 64-bit client, and ShieldBattery's `NoneUnitCostMatches64Bit` on either client,
    /// answer free, needing no supply. The 32-bit client answers 360 gas, passing once the
    /// player holds that much; its supply half is assumed to pass.
    pub(crate) fn none_unit_cost(&self, player: u8) -> Option<u32> {
        const GAS_32_BIT: u32 = 360;
        if self.ruleset.client == ClientBuild::Bits64
            || self.logic_fix(LogicFix::NoneUnitCostMatches64Bit)
        {
            return Some(0);
        }
        (self.players.gas[usize::from(player)] >= GAS_32_BIT).then_some(GAS_32_BIT)
    }

    /// `prepare_build_unit(unit, type)`: reserve the first empty queue slot from
    /// the current one, spending a non-building's cost now.
    pub(crate) fn prepare_build_unit(&mut self, unit: Slot, id: UnitId) -> bool {
        let u = &self.units[unit];
        let current = usize::from(u.current_build_slot);
        let Some(k) = (0..5).find(|k| u.build_queue[(current + k) % 5] == NO_UNIT) else {
            return false;
        };
        let player = u.player;
        if !self.check_unit_resources_and_supply(player, id, k == 0) {
            return false;
        }
        self.units[unit].build_queue[(current + k) % 5] = id.0;
        if units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::BUILDING == 0 {
            let p = usize::from(player);
            self.players.minerals[p] -= u32::from(self.unit_minerals(id.index()));
            self.players.gas[p] -= u32::from(self.unit_gas(id.index()));
        }
        true
    }

    /// [`Self::prepare_build_unit`] failed for `action`: no empty queue slot, or the cost
    /// (supply only for the queue's head).
    pub(crate) fn event_unqueued(&mut self, unit: Slot, action: Action, id: UnitId) {
        if !self.events_enabled() {
            return;
        }
        let u = &self.units[unit];
        let current = usize::from(u.current_build_slot);
        let reason = match (0..5).find(|k| u.build_queue[(current + k) % 5] == NO_UNIT) {
            None => Refusal::QueueFull,
            Some(k) => self.afford_refusal(u.player, id, k == 0),
        };
        self.event_refused(unit, action, None, Phase::Command, reason);
    }

    /// Cancel construction (0x18): the single selected unit, if its owner sent it,
    /// through `cancel_unit`.
    pub(crate) fn command_cancel_construction(&mut self, player: u8) {
        let (sel, n) = self.command_selection();
        if n == 1 && self.units[sel[0]].player == player {
            self.cancel_unit(sel[0]);
        }
    }

    /// Cancel Add-on (0x34, `recv_cancel_addon`): a single selected, completed building
    /// of the commanding player that is building an add-on cancels it.
    pub(crate) fn command_cancel_addon(&mut self, player: u8) {
        let (sel, n) = self.command_selection();
        if n != 1 {
            return;
        }
        let b = sel[0];
        let u = &self.units[b];
        if self.constructing_addon(b)
            && u.status_flags & status::COMPLETED != 0
            && u.player == player
        {
            self.cancel_addon_construction(b);
        }
    }

    /// Cancel Morph (0x19, `recv_cancel_morph`): `cancel_unit` on every selected unit
    /// of the commanding player.
    pub(crate) fn command_cancel_morph(&mut self, player: u8) {
        let (sel, n) = self.command_selection();
        for &u in &sel[..n] {
            if self.units[u].player == player {
                self.cancel_unit(u);
            }
        }
    }

    /// Step 4 of `cancel_unit`: a Cocoon or Lurker Egg goes back to the Mutalisk
    /// or Hydralisk it was, still showing the egg's image, and hatches again through Zerg Birth.
    fn revert_unit_morph(&mut self, unit: Slot) {
        let to = if self.units[unit].unit_id.0 == COCOON {
            MUTALISK
        } else {
            HYDRALISK
        };
        self.transform_unit(unit, UnitId(to));
        let u = &mut self.units[unit];
        u.remaining_build_time = 0;
        u.build_queue[usize::from(u.current_build_slot) % 5] = NO_UNIT;
        // The egg's image: `previous_unit_id`'s flingy, its sprite, that sprite's image.
        let egg = usize::from(u.previous_unit_id);
        let sprite = u.flingy.sprite;
        let image = generated::sprites::IMAGE
            [usize::from(generated::flingy::SPRITE[usize::from(units::FLINGY[egg])])];
        if sprite.is_some() {
            self.replace_images(sprite, ImageId(image), 0);
        }
        self.units[unit].flingy.order_signal &= !HATCHED;
        self.unit_set_animation(unit, Animation::SpecialState2, true);
        self.issue_immediate_order_without_target(unit, ZERG_BIRTH);
    }

    /// `cancel_unit(U)` (body `cancel_unit_impl`;
    /// `production.md` 1.6).
    pub(crate) fn cancel_unit(&mut self, unit: Slot) -> bool {
        // `unit_is_removed_or_dying`: no sprite, or order Die in any state, so a
        // unit killed earlier in the frame is not refunded.
        if self.removed_or_dying(unit) {
            return false;
        }
        let u = &self.units[unit];
        // A Nydus Canal with a partner (an exit, or the canal of an exit) is never canceled.
        let linked = u.unit_id.0 == NYDUS_CANAL && u.building.nydus_partner.is_some();
        if linked
            || u.status_flags & status::COMPLETED != 0
            || matches!(u.unit_id.0, 0x2c | 0x67 | 0x3e | 0x2b | 0x26)
        {
            return false;
        }
        let zerg = race(u.unit_id) == Some(0);
        let landed = u.status_flags & status::GROUNDED_BUILDING != 0;
        if landed && zerg {
            self.cancel_zerg_building(unit);
            return true;
        }
        if !landed {
            // A unit in production or an egg (step 3): refused at a low pool or 8 highlighted
            // orders, else refunded in full (an egg its queue's current type) and killed.
            if self.orders.is_low() || u.order_queue_count >= 8 {
                return false;
            }
            let egg = matches!(u.unit_id.0, EGG | COCOON | LURKER_EGG);
            let ty = if egg {
                usize::from(u.build_queue[usize::from(u.current_build_slot) % 5])
            } else {
                u.unit_id.index()
            };
            let p = usize::from(u.player);
            let morph = matches!(u.unit_id.0, COCOON | LURKER_EGG);
            let back = match u.unit_id.0 {
                COCOON => Some(UnitId(MUTALISK)),
                LURKER_EGG => Some(UnitId(HYDRALISK)),
                _ => None,
            };
            self.event_canceled(unit, UnitId(ty as u16), back);
            let (minerals, gas) = (self.unit_minerals(ty), self.unit_gas(ty));
            let pl = &mut self.players;
            pl.minerals[p] = pl.minerals[p].wrapping_add(u32::from(minerals));
            pl.gas[p] = pl.gas[p].wrapping_add(u32::from(gas));
            if morph {
                self.revert_unit_morph(unit);
                return true;
            }
            // A Nuclear Missile in its Silo: the Silo forgets it and its Nuke Train starts over;
            // its readiness is left to the missile's death.
            let silo = self.units[unit].connected;
            if self.units[unit].unit_id.0 == 0x0e && silo.is_some() {
                self.units[silo].building.silo_nuke = Slot::NONE;
                self.units[silo].order_state = 0;
            }
            self.kill_unit(unit);
            return true;
        }
        // `refund_unit_cost_to_player`: `(cost * 3) / 4` per resource.
        let (id, p) = (u.unit_id.index(), usize::from(u.player));
        self.event_canceled(unit, u.unit_id, None);
        let (minerals, gas) = (self.unit_minerals(id), self.unit_gas(id));
        let pl = &mut self.players;
        pl.minerals[p] = pl.minerals[p].wrapping_add(u32::from(minerals) * 3 / 4);
        pl.gas[p] = pl.gas[p].wrapping_add(u32::from(gas) * 3 / 4);
        self.kill_unit(unit);
        true
    }

    /// Train (0x1f), `recv_train`.
    pub(crate) fn command_train(&mut self, player: u8, id: UnitId) {
        let (sel, n) = self.command_selection();
        if n != 1 {
            return;
        }
        let unit = sel[0];
        if !self.check_unit_requirements(id, player, unit) || id.0 > 0x69 {
            return self.event_declined(unit, player, Action::Train(id.0), None, Phase::Command);
        }
        if !self.prepare_build_unit(unit, id) {
            return self.event_unqueued(unit, Action::Train(id.0), id);
        }
        self.event_production_queued(unit, id);
        self.set_secondary_order(unit, TRAIN);
    }

    /// Secondary order Train (`order_train`).
    pub(crate) fn order_train(&mut self, unit: Slot) {
        let u = &self.units[unit];
        if race(u.unit_id) == Some(0) && u.unit_id.0 != 0x82 {
            return;
        }
        if u.secondary_order_state < 2 {
            let t = u.build_queue[usize::from(u.current_build_slot)];
            if t == NO_UNIT {
                self.set_secondary_order(unit, order::NOTHING);
                self.unit_set_animation(unit, Animation::WorkingToIdle, true);
                return;
            }
            let child = self.create_trained_unit(unit, UnitId(t));
            self.units.note_ref(child);
            let u = &mut self.units[unit];
            u.secondary_order_target.unit = child;
            if child.is_none() {
                u.secondary_order_state = 1;
            } else {
                u.secondary_order_state = 2;
                self.event_production_started(unit, child);
                self.unit_set_animation(unit, Animation::IsWorking, true);
            }
            return;
        }
        let child = self.units[unit].secondary_order_target.unit;
        if child.is_none() {
            self.end_training_step(unit);
            return;
        }
        match self.step_train(child, true) {
            Some(false) => {}
            Some(true) => {
                self.add_ai_to_trained_unit(unit, child);
                if self.units[child].unit_id.0 == 0x0e {
                    self.hide_unit(child);
                } else {
                    self.apply_rally(unit, child);
                }
                let slot = usize::from(self.units[unit].current_build_slot);
                self.clear_extended_build_queue_slot(unit, slot);
                let u = &mut self.units[unit];
                u.build_queue[usize::from(u.current_build_slot)] = NO_UNIT;
                u.current_build_slot = (u.current_build_slot + 1) % 5;
                self.end_training_step(unit);
            }
            // No room to exit: the child is canceled with a full refund and the queue moves
            // on; a blocked exit is not retried.
            None => {
                self.cancel_queued_unit(unit, 0);
                self.end_training_step(unit);
            }
        }
    }

    /// `apply_rally_point_order_to_unit` (inline in `order_train`): a producer that
    /// can rally sends the child to its rally unit (Follow, same owner only) or point (Move);
    /// nothing for a rally on itself or a point with x 0.
    pub(crate) fn apply_rally(&mut self, producer: Slot, child: Slot) {
        if producer.is_none() {
            return;
        }
        let p = &self.units[producer];
        if !crate::command::can_rally(p.unit_id.0) {
            return;
        }
        let rally = p.rally;
        if rally.unit == producer || rally.pos.x == 0 {
            return;
        }
        if rally.unit.is_some() && self.units[rally.unit].player == self.units[child].player {
            let pos = self.unit_pos(rally.unit);
            let target = crate::flingy::Target {
                pos,
                unit: rally.unit,
            };
            self.issue_immediate_order(child, FOLLOW, target, crate::orders::NO_FOW);
        } else {
            let target = crate::flingy::Target {
                pos: rally.pos,
                unit: Slot::NONE,
            };
            self.issue_immediate_order(child, MOVE, target, crate::orders::NO_FOW);
        }
    }

    /// `clear_build_queue`: cancel relative slots 4 down to 0, then empty all five
    /// and reset the current slot.
    pub(crate) fn clear_build_queue(&mut self, unit: Slot) {
        for k in (0..5).rev() {
            self.cancel_queued_unit(unit, k);
        }
        let u = &mut self.units[unit];
        u.build_queue = [NO_UNIT; 5];
        u.current_build_slot = 0;
    }

    /// Cancel Train (0x20; `commands.md` 4.9): a single completed owned producer that is not a
    /// larva, Mutalisk, Hydralisk, Hatchery, Lair, Spire or Creep Colony; slot 0xFE cancels the
    /// last queued unit, 0xFF nothing, slots up to 4 that one, then the queue closes up.
    pub(crate) fn command_cancel_train(&mut self, player: u8, slot: u16) {
        let (sel, n) = self.command_selection();
        if n != 1 {
            return;
        }
        let unit = sel[0];
        let u = &self.units[unit];
        if u.status_flags & status::COMPLETED == 0
            || u.player != player
            || matches!(u.unit_id.0, 0x23 | 0x2b | 0x26 | 0x83 | 0x84 | 0x8d | 0x8f)
        {
            return;
        }
        let k = match slot {
            0xff => return,
            // `cancel_last_queued_unit`: the highest non-empty relative slot.
            0xfe => {
                let cur = usize::from(u.current_build_slot);
                match (0..5)
                    .rev()
                    .find(|&k| u.build_queue[(cur + k) % 5] != NO_UNIT)
                {
                    Some(k) => k,
                    None => return,
                }
            }
            s => usize::from(s),
        };
        self.cancel_queued_unit(unit, k);
    }

    /// `cancel_queued_unit(unit, k)`: the child in production is canceled for
    /// slot 0, else a non-building type is refunded in full; then the queue closes up.
    pub(crate) fn cancel_queued_unit(&mut self, unit: Slot, k: usize) {
        let u = &self.units[unit];
        let cur = usize::from(u.current_build_slot);
        let t = u.build_queue[(cur + k) % 5];
        if k > 4 || t == NO_UNIT {
            return;
        }
        let (child, p) = (u.secondary_order_target.unit, usize::from(u.player));
        // A unit that had begun is reported canceled as itself; its queue item only if the
        // unit refuses.
        let begun = k == 0 && child.is_some();
        if !begun {
            self.event_production_canceled(unit, t, k == 0);
        }
        if begun {
            if !self.cancel_unit(child) {
                self.event_production_canceled(unit, t, true);
            }
        } else if units::SPECIAL_ABILITY_FLAGS[usize::from(t)] & special_ability::BUILDING == 0 {
            let t = usize::from(t);
            let (minerals, gas) = (self.unit_minerals(t), self.unit_gas(t));
            let pl = &mut self.players;
            pl.minerals[p] = pl.minerals[p].wrapping_add(u32::from(minerals));
            pl.gas[p] = pl.gas[p].wrapping_add(u32::from(gas));
        }
        // The shift: close up from the canceled slot, at most 4 - k times. A
        // computer producer's per-slot AI metadata moves with its entries.
        let mut i = k;
        while i < 4 && self.units[unit].build_queue[(cur + i) % 5] != NO_UNIT {
            let q = &mut self.units[unit].build_queue;
            q[(cur + i) % 5] = q[(cur + i + 1) % 5];
            self.copy_extended_build_queue_slot(unit, cur + i, cur + i + 1);
            i += 1;
        }
        self.units[unit].build_queue[(cur + i) % 5] = NO_UNIT;
    }

    /// Back to state 0 with no target.
    fn end_training_step(&mut self, unit: Slot) {
        let u = &mut self.units[unit];
        u.secondary_order_target.unit = Slot::NONE;
        u.secondary_order_state = 0;
    }

    /// The creation half of state 0 and 1 (`try_start_queued_unit_training`): a
    /// landed building, a hangar user or an egg creates the unit at its sprite position if
    /// supply allows; any other producer creates nothing.
    pub(crate) fn create_trained_unit(&mut self, unit: Slot, id: UnitId) -> Slot {
        let u = &self.units[unit];
        if u.status_flags & status::GROUNDED_BUILDING == 0
            && u.unit_id.0 != 0x24
            && !crate::orders::uses_hangar(u.unit_id.0)
        {
            return Slot::NONE;
        }
        let player = u.player;
        if !self.check_unit_supply(player, id) {
            self.event_production_stalled(unit, id, Refusal::Supply);
            return Slot::NONE;
        }
        let pos = self.sprites[u.flingy.sprite].pos;
        self.create_unit(id, pos.x, pos.y, player)
            .unwrap_or(Slot::NONE)
    }

    /// `step_train(child, gain, placed)`: `Some(false)` while building,
    /// `Some(true)` once finished, `None` if finishing failed. Unplaced (a hangar child), the
    /// unit completes where it is, still hidden.
    pub(crate) fn step_train(&mut self, child: Slot, placed: bool) -> Option<bool> {
        let gain = i32::from(self.effective_build_gain(self.units[child].build_gain.0));
        self.add_hitpoints(child, gain);
        let step = self.build_time_step();
        let u = &mut self.units[child];
        if u.remaining_build_time != 0 {
            u.remaining_build_time = u.remaining_build_time.saturating_sub(step);
            return Some(false);
        }
        if !placed {
            self.complete_unit_without_placement(child);
            return Some(true);
        }
        self.finish_unit(child).then_some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supply_needs_room_under_provided_and_max() {
        let scv = UnitId(7);
        assert!(supply_allows(scv, 8, 20, 400));
        assert!(supply_allows(scv, 18, 20, 400), "exactly full");
        assert!(!supply_allows(scv, 19, 20, 400));
        assert!(!supply_allows(scv, 399, 800, 400), "over max");
        assert!(supply_allows(UnitId(0x6a), 30, 0, 400), "no supply cost");
    }

    /// A Command Center, its queue empty at current slot 4 after trained SCVs, takes the Comsat
    /// Build command and is at slot 0 the next frame.
    #[test]
    fn clearing_the_queue_refunds_units_and_restarts_at_slot_0() {
        let mut g = crate::testkit::game();
        let cc = g.create_unit(UnitId(0x6a), 500, 500, 0).expect("created");
        g.units[cc].current_build_slot = 4;
        g.clear_build_queue(cc);
        assert_eq!(g.units[cc].current_build_slot, 0);

        // Queued, not started: an SCV refunded in full, a building type for nothing.
        g.players.minerals[0] = 0;
        let u = &mut g.units[cc];
        u.current_build_slot = 3;
        u.build_queue[4] = 7;
        u.build_queue[0] = 0x6d;
        g.clear_build_queue(cc);
        assert_eq!(g.players.minerals[0], 50);
        assert_eq!(g.units[cc].build_queue, [NO_UNIT; 5]);
        assert_eq!(g.units[cc].current_build_slot, 0);
    }

    /// A canceled slot is refunded and the slots behind it close up, wrapping the ring.
    #[test]
    fn canceling_a_queued_unit_closes_up_the_queue() {
        let mut g = crate::testkit::game();
        let cc = g.create_unit(UnitId(0x6a), 500, 500, 0).expect("created");
        g.players.minerals[0] = 0;
        let u = &mut g.units[cc];
        u.current_build_slot = 3;
        u.build_queue = [0, NO_UNIT, NO_UNIT, 7, 7];
        g.cancel_queued_unit(cc, 1);
        assert_eq!(g.players.minerals[0], 50);
        assert_eq!(g.units[cc].build_queue, [NO_UNIT, NO_UNIT, NO_UNIT, 7, 0]);
    }

    #[test]
    fn none_unit_cost_follows_the_client_unless_the_fix_applies() {
        let mut g = crate::testkit::game();
        g.players.gas[0] = 359;
        assert_eq!(g.none_unit_cost(0), Some(0), "64-bit");
        g.ruleset.client = ClientBuild::Bits32;
        assert_eq!(g.none_unit_cost(0), None);
        g.players.gas[0] = 360;
        assert_eq!(g.none_unit_cost(0), Some(360));
        g.play.logic.version = 4;
        assert_eq!(g.none_unit_cost(0), Some(0), "ShieldBattery's fix");
    }
}
