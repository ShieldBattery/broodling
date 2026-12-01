//! The requirement interpreters (`production.md` 1.2): `check_unit_requirements` for the unit
//! stream and the generic `check_dat_requirements` for orders, with each caller's preconditions.
//!
//! Only the pass or fail result is kept. The error codes, and result -1 against 0, are read by the
//! button UI alone; the one version gate (`CurrentUnitRequirement`) changes only the error code
//! for every stock program, but it is still applied as read, so a non-stock program behaves as
//! the game's would.

use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::ruleset::CurrentUnitRequirement;
use crate::timers::is_disabled;
use crate::unit::status;
use broodling_rules::generated::requirements::{ORDERS, TECH_RESEARCH, TECH_USE, UNITS, UPGRADES};
use broodling_rules::generated::{techdata, upgrades};
use broodling_rules::requirements::{Op, Programs};
use broodling_rules::{OrderId, UnitId};

/// No unit type: an empty build queue slot.
const NONE_TYPE: u16 = 0xe4;
/// The last unit type a build queue entry can hold.
const LAST_UNIT: u16 = 0x69;
/// `building.tech` and `building.upgrade` when nothing is being researched.
const NO_TECH: u8 = 0x2c;
const NO_UPGRADE: u8 = 0x3d;

/// What the interpreter is checking for: the two interpreters read some ops differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Interpreter {
    Units,
    Generic,
}

/// What one op did.
enum Step {
    /// Add this to the group's sum.
    Add(i32),
    /// End the check: passed (`true`) or failed.
    End(bool),
}

impl Game {
    /// `check_unit_requirements(t, player, unit)`: whether `unit` may train or
    /// build `t` for `player`.
    pub(crate) fn check_unit_requirements(&mut self, t: UnitId, player: u8, unit: Slot) -> bool {
        let u = &self.units[unit];
        let p = usize::from(player);
        let slot4 = u.build_queue[(usize::from(u.current_build_slot) + 4) % 5];
        if t.0 >= NONE_TYPE
            || u.player != player
            || u.status_flags & status::COMPLETED == 0
            || is_disabled(u)
            || self.players.unit_available[p][t.index()] == 0
            || slot4 <= LAST_UNIT
            || u.status_flags & status::HALLUCINATION != 0
        {
            return false;
        }
        self.run_program(&UNITS, t.index(), Interpreter::Units, player, unit)
            .0
    }

    /// `check_order_requirements(order, player, unit)`.
    pub(crate) fn check_order_requirements(
        &mut self,
        order: OrderId,
        player: u8,
        unit: Slot,
    ) -> bool {
        let u = &self.units[unit];
        let incomplete_ok = matches!(order.0, 0x27 | 0x28);
        let burrow_ok = u.unit_id.0 == 0x67 || order.0 == 0x76;
        // Units busy in an order that takes no commands: a constructing SCV takes
        // only Stop; a ghost calling down a nuke, and types 0x44 and 0x3f in 0x6a, take none.
        let busy = match (u.unit_id.0, u.order.0) {
            (7, 0x21) => order.0 != 1,
            (0x01 | 0x10 | 0x63 | 0x64 | 0x68, 0x81) | (0x44 | 0x3f, 0x6a) => true,
            _ => false,
        };
        if order.0 >= 0xbd
            || u.player != player
            || (u.status_flags & status::COMPLETED == 0 && !incomplete_ok)
            || is_disabled(u)
            || (u.status_flags & status::BURROWED != 0 && !burrow_ok)
            || busy
        {
            return false;
        }
        let (passed, allow_hallucination) =
            self.run_program(&ORDERS, order.index(), Interpreter::Generic, player, unit);
        // After the program a hallucination fails unless the program ran 0xFF1E.
        passed
            && (allow_hallucination || self.units[unit].status_flags & status::HALLUCINATION == 0)
    }

    /// `check_tech_use_requirements(tech, player, unit)`: owner, completed, not
    /// disabled, not a hallucination, the tech available to the player, then the techdata use
    /// program.
    pub(crate) fn check_tech_use_requirements(&mut self, tech: u8, player: u8, unit: Slot) -> bool {
        let u = &self.units[unit];
        let available = self
            .players
            .tech_available
            .get(usize::from(player))
            .and_then(|row| row.get(usize::from(tech)))
            .is_some_and(|&a| a != 0);
        if u.player != player
            || u.status_flags & status::COMPLETED == 0
            || is_disabled(u)
            || u.status_flags & status::HALLUCINATION != 0
            || !available
        {
            return false;
        }
        self.run_program(
            &TECH_USE,
            usize::from(tech),
            Interpreter::Generic,
            player,
            unit,
        )
        .0
    }

    /// `check_tech_research_requirements(tech, player, unit)`: bound, owner,
    /// completed, not disabled, available, not being researched, not researched, then the program
    /// and the hallucination rule.
    pub(crate) fn check_tech_research_requirements(
        &mut self,
        tech: u8,
        player: u8,
        unit: Slot,
    ) -> bool {
        let p = usize::from(player);
        let t = usize::from(tech);
        if t >= techdata::COUNT || !self.unit_may_take(player, unit) {
            return false;
        }
        let pl = &self.players;
        if pl.tech_available[p][t] == 0
            || pl.researching[p] & (1 << t) != 0
            || pl.tech_researched[p][t] != 0
        {
            return false;
        }
        let (passed, hallucination_ok) =
            self.run_program(&TECH_RESEARCH, t, Interpreter::Generic, player, unit);
        passed && (hallucination_ok || self.units[unit].status_flags & status::HALLUCINATION == 0)
    }

    /// `check_upgrade_requirements(upgrade, player, unit)`: bound, owner,
    /// completed, not disabled, below the maximum level, not in progress, then the program.
    pub(crate) fn check_upgrade_requirements(
        &mut self,
        upgrade: u8,
        player: u8,
        unit: Slot,
    ) -> bool {
        let p = usize::from(player);
        let u = usize::from(upgrade);
        if u >= upgrades::COUNT || !self.unit_may_take(player, unit) {
            return false;
        }
        let pl = &self.players;
        if pl.upgrade_level[p][u] >= pl.upgrade_max[p][u] || pl.upgrading[p] & (1 << u) != 0 {
            return false;
        }
        let (passed, hallucination_ok) =
            self.run_program(&UPGRADES, u, Interpreter::Generic, player, unit);
        passed && (hallucination_ok || self.units[unit].status_flags & status::HALLUCINATION == 0)
    }

    /// The research and upgrade preamble: owned by `player`, completed, not disabled.
    fn unit_may_take(&self, player: u8, unit: Slot) -> bool {
        let u = &self.units[unit];
        u.player == player && u.status_flags & status::COMPLETED != 0 && !is_disabled(u)
    }

    /// Run one program: whether it passed, and whether it ran 0xFF1E (allow hallucination). An
    /// id with no record fails.
    fn run_program(
        &mut self,
        programs: &Programs,
        id: usize,
        mode: Interpreter,
        player: u8,
        unit: Slot,
    ) -> (bool, bool) {
        let Some(start) = programs.start(id) else {
            return (false, false);
        };
        let ops = programs.ops();
        let current_rule = self.ruleset.current_unit_requirement == CurrentUnitRequirement::Current;
        let mut sum = 0i32;
        let mut fail_if_empty = true;
        let mut pending = false;
        let mut unmatched = true;
        let mut allow_hallucination = false;
        let mut i = start;
        loop {
            let Some(&op) = ops.get(i) else {
                self.mark_inexact(Inexact::NonStock("a requirement program past its stream"));
                return (false, false);
            };
            i += 1;
            let step = match op {
                // The record's end, reached after a group ended (or at once for an empty
                // record): a pending current-unit mismatch fails the units interpreter here.
                Op::End => return (!pending, allow_hallucination),
                Op::Or => continue,
                Op::AllowHallucination if mode == Interpreter::Generic => {
                    allow_hallucination = true;
                    Step::Add(1)
                }
                Op::CurrentUnitIs(x) => {
                    if self.players.completed.by_type[x.index()][usize::from(player)] > 0 {
                        fail_if_empty = false;
                    }
                    if self.units[unit].unit_id == x {
                        pending = false;
                        unmatched = false;
                        Step::Add(1)
                    } else {
                        if unmatched {
                            pending = true;
                            if mode == Interpreter::Units && current_rule {
                                fail_if_empty = false;
                            }
                        }
                        Step::Add(0)
                    }
                }
                // 0xFF0F: the tech being checked is researched (a Lurker counts for tech 0x0B):
                // +1, else nothing.
                Op::CheckedTechResearched if mode == Interpreter::Generic => {
                    let researched = self
                        .players
                        .tech_researched
                        .get(usize::from(player))
                        .and_then(|row| row.get(id))
                        .is_some_and(|&r| r != 0);
                    let lurker = id == 0x0b && self.units[unit].unit_id.0 == 0x67;
                    Step::Add(i32::from(researched || lurker))
                }
                Op::UpgradeLevelJump { .. } if mode == Interpreter::Units => Step::End(false),
                Op::UpgradeLevelJump { level1, level2 } => {
                    let level = self.players.upgrade_level(player, id as u8);
                    i = match level {
                        1 => usize::from(level1) + 1,
                        2 => usize::from(level2) + 1,
                        _ => i,
                    };
                    Step::Add(1)
                }
                op => self.requirement_op(op, mode, player, unit),
            };
            match step {
                Step::End(passed) => return (passed, allow_hallucination),
                Step::Add(n) => sum += n,
            }
            // An op followed by Or joins the next one's group; any other ends its group.
            if ops.get(i) == Some(&Op::Or) {
                i += 1;
                continue;
            }
            if (mode == Interpreter::Generic && pending) || (sum == 0 && fail_if_empty) {
                return (false, allow_hallucination);
            }
            sum = 0;
            fail_if_empty = true;
        }
    }

    /// One op other than the group structure, Current Unit Is and the level jump.
    fn requirement_op(&mut self, op: Op, mode: Interpreter, player: u8, unit: Slot) -> Step {
        let p = usize::from(player);
        let u = &self.units[unit];
        let test = |ok: bool| if ok { Step::Add(1) } else { Step::End(false) };
        let generic = mode == Interpreter::Generic;
        let landed = u.status_flags & status::GROUNDED_BUILDING != 0;
        match op {
            Op::Has(x) => Step::Add(self.players.completed.by_type[x.index()][p]),
            Op::HasAny(x) => Step::Add(
                self.players.all.by_type[x.index()][p]
                    + self.players.completed.by_type[x.index()][p],
            ),
            Op::Landed => test(landed),
            Op::Lifted | Op::NotLanded if generic => test(!landed),
            Op::LandedGeneric if generic => test(landed),
            Op::Idle => test(!self.is_constructing(unit) && !self.is_busy(unit)),
            Op::NotConstructing => test(!self.is_constructing(unit)),
            Op::NotResearching => test(u.building.tech == NO_TECH),
            Op::NotUpgrading => test(u.building.upgrade == NO_UPGRADE),
            Op::NotScvConstructing if !generic => test(!(u.unit_id.0 == 7 && u.order.0 == 0x21)),
            Op::NotBurrowed => test(u.status_flags & status::BURROWED == 0),
            Op::NoAddon if !generic => test(u.building.addon.is_none()),
            // 0xFF0E: hangar space (special-units.md 1.4), else fail 3/0.
            Op::HangarSpace if !generic => test(self.hangar_has_space(unit)),
            Op::HasAddon(x) if !generic => {
                let a = u.building.addon;
                test(a.is_some() && self.units[a].unit_id == x)
            }
            Op::Burrowed => test(u.status_flags & status::BURROWED != 0),
            Op::AlwaysFail | Op::Never => Step::End(false),
            Op::BroodWar => test(self.brood_war),
            Op::TechResearched(t) if !generic => {
                test(self.players.tech_researched[p][t.index()] != 0)
            }
            // `unit_has_eligible_right_click_action`: not a landed building, and
            // an action other than 0 and 3.
            Op::RightClickEligible if generic => {
                test(!landed && !matches!(self.right_click_action(unit), 0 | 3))
            }
            Op::Worker if generic => test(
                broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & 0x8
                    != 0,
            ),
            Op::HasRightClick if generic => test(self.right_click_action(unit) != 0),
            // 0xFF18: `unit_can_transport_units`: +1, else nothing.
            Op::CanTransport if generic => Step::Add(i32::from(self.can_transport_units(unit))),
            // 0xFF1B: a Vulture's mine count (+0x108) not 0: +1, else fail 8/0.
            Op::HasSpiderMines if generic => test(u.mine_count != 0),
            // 0xFF1C: a hero (units.dat special ability flag 0x40): +1, else nothing.
            Op::Hero if generic => Step::Add(i32::from(
                broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & 0x40
                    != 0,
            )),
            Op::FlyingBuildingType if generic => test(
                broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & 0x20
                    != 0,
            ),
            _ => {
                // Ops no stock program of this order path reaches: add-ons, hangars, nukes,
                // spider mines, the unit-specific link and the right-click tests.
                self.mark_inexact(Inexact::Unsupported("a requirement op"));
                Step::End(false)
            }
        }
    }

    /// The add-on and order-0x1F tests of 0xFF07 and 0xFF08.
    fn is_constructing(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        let incomplete =
            |t: Slot| t.is_some() && self.units[t].status_flags & status::COMPLETED == 0;
        (u.secondary_order.0 == 0x25 && incomplete(u.secondary_order_target.unit))
            || (u.order.0 == 0x1f && incomplete(u.order_target.unit))
    }

    /// The rest of 0xFF07: training, researching or upgrading.
    fn is_busy(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        u.build_queue[usize::from(u.current_build_slot) % 5] != NONE_TYPE
            || u.building.tech != NO_TECH
            || u.building.upgrade != NO_UPGRADE
    }
}

#[cfg(test)]
mod tests;
