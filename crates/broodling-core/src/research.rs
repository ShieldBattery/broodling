//! Research and upgrades (`production.md` 1.5; `commands.md` 4.8, 4.9): the commands, starting
//! and canceling, and the orders 0x4B and 0x4C that count down and complete them.

use crate::events::{Action, Phase, Refusal};
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::{techdata, upgrades};
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;

const RESEARCH: OrderId = OrderId(0x4b);
const UPGRADE: OrderId = OrderId(0x4c);
const NO_TECH: u8 = 0x2c;
const NO_UPGRADE: u8 = 0x3d;
/// The first Brood War tech and upgrade, written only in a Brood War game.
const FIRST_BW_TECH: u8 = 0x18;
const FIRST_BW_UPGRADE: u8 = 0x2e;
/// The upgrades `player_gained_upgrade` applies to existing units (`production.md` 1.5).
const UNIT_UPGRADES: [u8; 10] = [0x11, 0x1a, 0x1b, 0x1c, 0x1d, 0x22, 0x25, 0x27, 0x2a, 0x35];

/// A death refund: `cost * 3 / 4`, the cost zero-extended, so the signed division truncates.
const fn three_quarters(cost: u16) -> u16 {
    (cost as u32 * 3 / 4) as u16
}

impl Game {
    /// The one live selected unit, if exactly one.
    fn single_selected(&mut self) -> Option<Slot> {
        let (sel, n) = self.command_selection();
        (n == 1).then_some(sel[0])
    }

    /// Minerals and gas both at least the cost, compared signed (`check_cached_resources`).
    pub(crate) fn can_pay(&self, player: u8, minerals: u16, gas: u16) -> bool {
        let p = usize::from(player);
        self.players.minerals[p] as i32 >= i32::from(minerals)
            && self.players.gas[p] as i32 >= i32::from(gas)
    }

    fn pay(&mut self, player: u8, minerals: u16, gas: u16, refund: bool) {
        let p = usize::from(player);
        let pl = &mut self.players;
        if refund {
            pl.minerals[p] = pl.minerals[p].wrapping_add(u32::from(minerals));
            pl.gas[p] = pl.gas[p].wrapping_add(u32::from(gas));
        } else {
            pl.minerals[p] = pl.minerals[p].wrapping_sub(u32::from(minerals));
            pl.gas[p] = pl.gas[p].wrapping_sub(u32::from(gas));
        }
    }

    /// An upgrade's cost at the player's current level, in wrapping 16 bits.
    pub(crate) fn upgrade_cost(&self, player: u8, u: u8) -> (u16, u16) {
        let level = u16::from(self.players.upgrade_level(player, u));
        let i = usize::from(u);
        let m = self
            .upgrade_mineral_base(i)
            .wrapping_add(self.upgrade_mineral_factor(i).wrapping_mul(level));
        let g = self
            .upgrade_gas_base(i)
            .wrapping_add(self.upgrade_gas_factor(i).wrapping_mul(level));
        (m, g)
    }

    /// Research (0x30, `recv_research`).
    pub(crate) fn command_research(&mut self, player: u8, tech: u8) {
        let Some(unit) = self.single_selected() else {
            return;
        };
        if !self.check_tech_research_requirements(tech, player, unit) {
            return self.event_declined(unit, player, Action::Research(tech), None, Phase::Command);
        }
        if !self.start_research(unit, tech) {
            let minerals = self.tech_minerals(usize::from(tech));
            return self.event_unpaid(unit, Action::Research(tech), minerals);
        }
        self.issue_immediate_order_without_target(unit, RESEARCH);
    }

    /// Upgrade (0x32, `recv_upgrade`).
    pub(crate) fn command_upgrade(&mut self, player: u8, upgrade: u8) {
        let Some(unit) = self.single_selected() else {
            return;
        };
        if !self.check_upgrade_requirements(upgrade, player, unit) {
            return self.event_declined(
                unit,
                player,
                Action::Upgrade(upgrade),
                None,
                Phase::Command,
            );
        }
        if !self.start_upgrade(unit, upgrade) {
            let (minerals, _) = self.upgrade_cost(self.units[unit].player, upgrade);
            return self.event_unpaid(unit, Action::Upgrade(upgrade), minerals);
        }
        self.issue_immediate_order_without_target(unit, UPGRADE);
    }

    /// The unit's player could not pay for a research or upgrade costing `minerals` and gas.
    fn event_unpaid(&mut self, unit: Slot, action: Action, minerals: u16) {
        let reason = if self.can_pay(self.units[unit].player, minerals, 0) {
            Refusal::Gas
        } else {
            Refusal::Minerals
        };
        self.event_refused(unit, action, None, Phase::Command, reason);
    }

    /// `start_research`: resources, then tech, timer, spend, the researching bit
    /// and IsWorking.
    pub(crate) fn start_research(&mut self, unit: Slot, tech: u8) -> bool {
        let t = usize::from(tech);
        if t >= techdata::COUNT {
            return false;
        }
        let player = self.units[unit].player;
        let (m, g) = (self.tech_minerals(t), self.tech_gas(t));
        if !self.can_pay(player, m, g) {
            return false;
        }
        let time = self.tech_time(t);
        let b = &mut self.units[unit].building;
        b.tech = tech;
        b.research_time = time;
        self.pay(player, m, g, false);
        self.players.researching[usize::from(player)] |= 1 << t;
        self.event_research_started(unit, tech);
        self.unit_set_animation(unit, Animation::IsWorking, true);
        true
    }

    /// `start_upgrade`.
    pub(crate) fn start_upgrade(&mut self, unit: Slot, upgrade: u8) -> bool {
        let i = usize::from(upgrade);
        if i >= upgrades::COUNT {
            return false;
        }
        let player = self.units[unit].player;
        let (m, g) = self.upgrade_cost(player, upgrade);
        if !self.can_pay(player, m, g) {
            return false;
        }
        let level = self.players.upgrade_level(player, upgrade);
        let time = self
            .upgrade_time_factor(i)
            .wrapping_mul(u16::from(level))
            .wrapping_add(self.upgrade_time_base(i));
        let b = &mut self.units[unit].building;
        b.upgrade = upgrade;
        b.research_time = time;
        b.upgrade_level = level.wrapping_add(1);
        self.pay(player, m, g, false);
        self.players.upgrading[usize::from(player)] |= 1 << i;
        self.event_upgrade_started(unit, upgrade, level.wrapping_add(1));
        self.unit_set_animation(unit, Animation::IsWorking, true);
        true
    }

    /// 0x4B Research (`order_research_tech`), every frame.
    pub(crate) fn order_research_tech(&mut self, unit: Slot) {
        let player = self.units[unit].player;
        let p = usize::from(player);
        let tech = self.units[unit].building.tech;
        if tech != NO_TECH {
            let b = &mut self.units[unit].building;
            let t = b.research_time;
            b.research_time = t.wrapping_sub(1);
            // Operation CWAL finishes it at once.
            let done = self.players.tech_researched[p][usize::from(tech)] != 0
                || self.cheat(crate::cheats::bit::OPERATION_CWAL);
            if t != 0 && !done {
                return;
            }
            if tech < FIRST_BW_TECH || self.brood_war {
                self.players.tech_researched[p][usize::from(tech)] = 1;
            }
        }
        self.research_tail(unit);
    }

    /// The end of 0x4B, and of a canceled research's order.
    fn research_tail(&mut self, unit: Slot) {
        self.unit_set_animation(unit, Animation::WorkingToIdle, true);
        let p = usize::from(self.units[unit].player);
        let tech = self.units[unit].building.tech;
        if tech < 64 {
            self.players.researching[p] &= !(1 << tech);
        }
        self.units[unit].building.tech = NO_TECH;
        self.begin_next_queued_or_idle_order(unit);
    }

    /// 0x4C Upgrade (`order_upgrade`), every frame.
    pub(crate) fn order_upgrade(&mut self, unit: Slot) {
        let u = self.units[unit].building.upgrade;
        let landed = self.units[unit].status_flags & status::GROUNDED_BUILDING != 0;
        if landed && u != NO_UPGRADE {
            let player = self.units[unit].player;
            let p = usize::from(player);
            let b = &mut self.units[unit].building;
            let t = b.research_time;
            b.research_time = t.wrapping_sub(1);
            let target = b.upgrade_level;
            let level = self.players.upgrade_level[p][usize::from(u)];
            // Operation CWAL finishes it at once.
            if t != 0 && level < target && !self.cheat(crate::cheats::bit::OPERATION_CWAL) {
                return;
            }
            if level < target && level < self.players.upgrade_max[p][usize::from(u)] {
                if u < FIRST_BW_UPGRADE || self.brood_war {
                    self.players.upgrade_level[p][usize::from(u)] = target;
                    // An energy cap may have risen.
                    self.wake_player_units(player);
                }
                if UNIT_UPGRADES.contains(&u) {
                    self.player_gained_upgrade(player, u);
                }
            }
        }
        self.unit_set_animation(unit, Animation::WorkingToIdle, true);
        let p = usize::from(self.units[unit].player);
        let u = self.units[unit].building.upgrade;
        if u < 64 {
            self.players.upgrading[p] &= !(1 << u);
        }
        let b = &mut self.units[unit].building;
        b.upgrade = NO_UPGRADE;
        b.upgrade_level = 0;
        self.begin_next_queued_or_idle_order(unit);
    }

    /// Cancel Research (0x31, `cancel_research`): a full refund; the order is left
    /// to end itself.
    pub(crate) fn command_cancel_research(&mut self, player: u8) {
        let Some(unit) = self.single_selected() else {
            return;
        };
        let u = &self.units[unit];
        let building = broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()]
            & special_ability::BUILDING
            != 0;
        if !building || u.status_flags & status::COMPLETED == 0 || u.player != player {
            return;
        }
        if u.building.tech != NO_TECH {
            self.cancel_research(unit);
        }
    }

    /// `cancel_research`: the full cost back to the unit's owner, the
    /// researching bit and the unit's fields cleared, WorkingToIdle.
    pub(crate) fn cancel_research(&mut self, unit: Slot) {
        let player = self.units[unit].player;
        let tech = self.units[unit].building.tech;
        let t = usize::from(tech);
        self.pay(player, self.tech_minerals(t), self.tech_gas(t), true);
        self.players.researching[usize::from(player)] &= !(1 << t);
        let b = &mut self.units[unit].building;
        b.tech = NO_TECH;
        b.research_time = 0;
        self.unit_set_animation(unit, Animation::WorkingToIdle, true);
    }

    /// `cancel_research_on_unit_death`: 3/4 of the cost back (each resource
    /// truncated), the researching bit and the unit's fields cleared; no animation.
    pub(crate) fn cancel_research_on_unit_death(&mut self, unit: Slot) {
        let tech = self.units[unit].building.tech;
        if tech == NO_TECH {
            return;
        }
        let player = self.units[unit].player;
        let t = usize::from(tech);
        let (m, g) = (self.tech_minerals(t), self.tech_gas(t));
        self.pay(player, three_quarters(m), three_quarters(g), true);
        if tech < 64 {
            self.players.researching[usize::from(player)] &= !(1 << tech);
        }
        let b = &mut self.units[unit].building;
        b.tech = NO_TECH;
        b.research_time = 0;
    }

    /// `cancel_upgrade_on_unit_death`: 3/4 of the cost at the player's current
    /// level back, the upgrading bit and the unit's fields cleared; no animation.
    pub(crate) fn cancel_upgrade_on_unit_death(&mut self, unit: Slot) {
        let up = self.units[unit].building.upgrade;
        if up == NO_UPGRADE {
            return;
        }
        let player = self.units[unit].player;
        let (m, g) = self.upgrade_cost(player, up);
        self.pay(player, three_quarters(m), three_quarters(g), true);
        if up < 64 {
            self.players.upgrading[usize::from(player)] &= !(1 << up);
        }
        let b = &mut self.units[unit].building;
        b.upgrade = NO_UPGRADE;
        b.research_time = 0;
        b.upgrade_level = 0;
    }

    /// Cancel Upgrade (0x33, `cancel_upgrade`).
    pub(crate) fn command_cancel_upgrade(&mut self, player: u8) {
        let Some(unit) = self.single_selected() else {
            return;
        };
        let u = &self.units[unit];
        let building = broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()]
            & special_ability::BUILDING
            != 0;
        if u.status_flags & status::COMPLETED == 0 || u.player != player || !building {
            return;
        }
        if u.building.upgrade != NO_UPGRADE {
            self.cancel_upgrade(unit);
        }
    }

    /// `cancel_upgrade`: the cost at the current level back to the unit's
    /// owner, the upgrading bit and the unit's fields cleared, WorkingToIdle.
    pub(crate) fn cancel_upgrade(&mut self, unit: Slot) {
        let player = self.units[unit].player;
        let up = self.units[unit].building.upgrade;
        let (m, g) = self.upgrade_cost(player, up);
        self.pay(player, m, g, true);
        self.players.upgrading[usize::from(player)] &= !(1 << up);
        let b = &mut self.units[unit].building;
        b.upgrade = NO_UPGRADE;
        b.research_time = 0;
        b.upgrade_level = 0;
        self.unit_set_animation(unit, Animation::WorkingToIdle, true);
    }
}
