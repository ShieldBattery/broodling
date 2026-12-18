//! The requirement interpreters (`production.md` 1.2): `check_unit_requirements` for the unit
//! stream and the generic `check_dat_requirements` for orders, with each caller's preconditions.
//!
//! Most callers keep only pass or fail, with the error code: the computer AI discards a request
//! on some codes (`computer-ai-towns.md` 2.10), so the one version gate
//! (`CurrentUnitRequirement`), which changes only the error code for every stock program, is
//! observable in a computer game. Result -1 against 0 is read by the button UI and, for tech
//! use, by the Heal and Place Mine order bodies, which take both -1 and 1.

use crate::events::Refusal;
use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::ruleset::{CurrentUnitRequirement, LogicFix};
use crate::timers::is_disabled;
use crate::unit::status;
use broodling_rules::generated::requirements::{ORDERS, TECH_RESEARCH, TECH_USE, UNITS, UPGRADES};
use broodling_rules::generated::{techdata, upgrades};
use broodling_rules::requirements::{Op, Programs};
use broodling_rules::special_ability;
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

/// A check's result, as the game returns it: 1, 0 or -1. Most callers take only 1; a few order
/// bodies take anything but 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Checked {
    Allowed,
    Refused,
    /// -1: a group that counted nothing, or one of the few ops that end the check with it. The
    /// button UI shows it as a requirement not yet met.
    Unmet,
}

/// What one op did.
enum Step {
    /// Add this to the group's sum.
    Add(i32),
    /// End the check: passed (`true`) or failed.
    End(bool),
}

use crate::cheats::bit::{MEDIEVAL_MAN, PHASE_VARIANCE};

impl Game {
    /// `check_unit_requirements(t, player, unit)`: whether `unit` may train or
    /// build `t` for `player`.
    pub(crate) fn check_unit_requirements(&mut self, t: UnitId, player: u8, unit: Slot) -> bool {
        let u = &self.units[unit];
        let p = usize::from(player);
        let slot4 = u.build_queue[(usize::from(u.current_build_slot) + 4) % 5];
        // The error codes are the computer AI's (`computer-ai-towns.md` 2.10); their order among
        // these tests is inferred.
        let refused = if t.0 >= NONE_TYPE {
            Some(0x10)
        } else if u.player != player {
            Some(1)
        } else if u.status_flags & status::COMPLETED == 0 {
            Some(0x14)
        } else if is_disabled(u) {
            Some(0xa)
        } else if self.players.unit_available[p][t.index()] == 0 {
            Some(2)
        } else if slot4 <= LAST_UNIT {
            Some(3)
        } else if u.status_flags & status::HALLUCINATION != 0 {
            Some(0x16)
        } else {
            None
        };
        if let Some(e) = refused {
            self.requirement_error = e;
            return false;
        }
        self.requirement_error = 0;
        self.run_program(&UNITS, t.index(), Interpreter::Units, player, unit)
    }

    /// `check_order_requirements(order, player, unit)`, with ShieldBattery's
    /// `UnstartedMorphRefusesOrders` on a check that passed.
    pub(crate) fn check_order_requirements(
        &mut self,
        order: OrderId,
        player: u8,
        unit: Slot,
    ) -> bool {
        self.order_preamble(order, player, unit).is_none()
            && self.run_program(&ORDERS, order.index(), Interpreter::Generic, player, unit)
            && !self.unstarted_morph_refuses(unit)
    }

    /// The tests of `check_order_requirements` before its program: why they fail, if they do.
    pub(crate) fn order_preamble(&self, order: OrderId, player: u8, unit: Slot) -> Option<Refusal> {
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
        if order.0 >= 0xbd {
            Some(Refusal::WrongUnit)
        } else if u.player != player {
            Some(Refusal::NotOwned)
        } else if u.status_flags & status::COMPLETED == 0 && !incomplete_ok {
            Some(Refusal::Incomplete)
        } else if is_disabled(u) {
            Some(Refusal::Disabled)
        } else if u.status_flags & status::BURROWED != 0 && !burrow_ok {
            Some(Refusal::Burrowed)
        } else if busy {
            Some(Refusal::Busy)
        } else {
            None
        }
    }

    /// `check_tech_use_requirements(tech, player, unit)`: owner, completed, not
    /// disabled, not a hallucination, the tech available to the player (any tech under Medieval
    /// Man), then the techdata use program, with ShieldBattery's `UnstartedMorphRefusesOrders`
    /// on a check that passed.
    pub(crate) fn check_tech_use_requirements(&mut self, tech: u8, player: u8, unit: Slot) -> bool {
        self.tech_use_result(tech, player, unit) == Checked::Allowed
    }

    /// `check_tech_use_requirements` as the Heal and Place Mine order bodies test it
    /// (`find_medic_heal_target`, `medic_try_heal_target`,
    /// `order_place_mine`): any result but 0, so -1 passes too.
    pub(crate) fn tech_use_not_refused(&mut self, tech: u8, player: u8, unit: Slot) -> bool {
        self.tech_use_result(tech, player, unit) != Checked::Refused
    }

    /// The tests of `check_tech_use_requirements` before its program: why they fail, if they do.
    pub(crate) fn tech_use_preamble(&self, tech: u8, player: u8, unit: Slot) -> Option<Refusal> {
        let u = &self.units[unit];
        let available = self
            .players
            .tech_available
            .get(usize::from(player))
            .and_then(|row| row.get(usize::from(tech)))
            .map(|&a| a != 0);
        if u.player != player {
            Some(Refusal::NotOwned)
        } else if u.status_flags & status::COMPLETED == 0 {
            Some(Refusal::Incomplete)
        } else if is_disabled(u) {
            Some(Refusal::Disabled)
        } else if u.status_flags & status::HALLUCINATION != 0 {
            Some(Refusal::Hallucination)
        } else if available == Some(true) || self.cheat(MEDIEVAL_MAN) {
            None
        } else {
            // No such tech: the unit has none for what was asked, such as a cloak.
            Some(available.map_or(Refusal::WrongUnit, |_| Refusal::Unavailable))
        }
    }

    fn tech_use_result(&mut self, tech: u8, player: u8, unit: Slot) -> Checked {
        if self.tech_use_preamble(tech, player, unit).is_some() {
            return Checked::Refused;
        }
        let t = usize::from(tech);
        match self.run_program_result(&TECH_USE, t, Interpreter::Generic, player, unit) {
            Checked::Allowed if self.unstarted_morph_refuses(unit) => Checked::Refused,
            result => result,
        }
    }

    /// ShieldBattery's `UnstartedMorphRefusesOrders` (`game_thread.rs`
    /// `check_command_requirements`): a hook around both checks that turns a pass into a refusal
    /// for a unit with a paid morph not yet started, for every caller. The check has run by
    /// then, so the requirement error is what the passing check left. Only a result of 1 is
    /// turned; -1 stays.
    pub(crate) fn unstarted_morph_refuses(&self, unit: Slot) -> bool {
        self.logic_fix(LogicFix::UnstartedMorphRefusesOrders) && self.has_paid_unstarted_morph(unit)
    }

    /// `check_tech_research_requirements(tech, player, unit)`: bound (error 0x11),
    /// owner (1), completed (0x14), not disabled (0xA), available (2), not being researched
    /// (0xC), not researched (0xD), then the program. Under Medieval Man every tech counts as
    /// available and as researched, so none can be researched (0xD).
    pub(crate) fn check_tech_research_requirements(
        &mut self,
        tech: u8,
        player: u8,
        unit: Slot,
    ) -> bool {
        let p = usize::from(player);
        let t = usize::from(tech);
        let medieval = self.cheat(MEDIEVAL_MAN);
        let refused = if t >= techdata::COUNT {
            Some(0x11)
        } else if let Some(e) = self.research_preamble(player, unit) {
            Some(e)
        } else {
            let pl = &self.players;
            if pl.tech_available[p][t] == 0 && !medieval {
                Some(2)
            } else if pl.researching[p] & (1 << t) != 0 {
                Some(0xc)
            } else if pl.tech_researched[p][t] != 0 || medieval {
                Some(0xd)
            } else {
                None
            }
        };
        self.requirement_error = refused.unwrap_or(0);
        refused.is_none() && self.run_program(&TECH_RESEARCH, t, Interpreter::Generic, player, unit)
    }

    /// `check_upgrade_requirements(upgrade, player, unit)`: bound (error 0x12),
    /// owner (1), completed (0x14), not disabled (0xA), below the maximum level (0xE), not in
    /// progress (0xC), then the program.
    pub(crate) fn check_upgrade_requirements(
        &mut self,
        upgrade: u8,
        player: u8,
        unit: Slot,
    ) -> bool {
        let p = usize::from(player);
        let u = usize::from(upgrade);
        let refused = if u >= upgrades::COUNT {
            Some(0x12)
        } else if let Some(e) = self.research_preamble(player, unit) {
            Some(e)
        } else {
            let pl = &self.players;
            if pl.upgrade_level[p][u] >= pl.upgrade_max[p][u] {
                Some(0xe)
            } else if pl.upgrading[p] & (1 << u) != 0 {
                Some(0xc)
            } else {
                None
            }
        };
        self.requirement_error = refused.unwrap_or(0);
        refused.is_none() && self.run_program(&UPGRADES, u, Interpreter::Generic, player, unit)
    }

    /// The research and upgrade preamble's error: not owned by `player` (1), incomplete (0x14)
    /// or disabled (0xA).
    fn research_preamble(&self, player: u8, unit: Slot) -> Option<u8> {
        let u = &self.units[unit];
        if u.player != player {
            Some(1)
        } else if u.status_flags & status::COMPLETED == 0 {
            Some(0x14)
        } else if is_disabled(u) {
            Some(0xa)
        } else {
            None
        }
    }

    /// Whether a program passes: [`Self::run_program_result`] of 1.
    fn run_program(
        &mut self,
        programs: &Programs,
        id: usize,
        mode: Interpreter,
        player: u8,
        unit: Slot,
    ) -> bool {
        self.run_program_result(programs, id, mode, player, unit) == Checked::Allowed
    }

    /// Run one program. An id with no record fails. The generic interpreter
    /// (`check_dat_requirements`) then fails a hallucination (0x16) unless the
    /// program ran 0xFF1E.
    fn run_program_result(
        &mut self,
        programs: &Programs,
        id: usize,
        mode: Interpreter,
        player: u8,
        unit: Slot,
    ) -> Checked {
        let Some(start) = programs.start(id) else {
            self.requirement_error = 0x17;
            return Checked::Refused;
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
                return Checked::Refused;
            };
            i += 1;
            let step = match op {
                // The record's end, reached after a group ended (or at once for an empty
                // record): a pending current-unit mismatch fails the units interpreter here.
                Op::End => {
                    if pending {
                        self.requirement_error = 0x19;
                        return Checked::Unmet;
                    }
                    return self.run_program_end(mode, allow_hallucination, unit);
                }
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
                    Step::Add(i32::from(researched || lurker || self.cheat(MEDIEVAL_MAN)))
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
                op => self.requirement_op(op, mode, pending, player, unit),
            };
            match step {
                Step::End(passed) => {
                    if !passed {
                        self.requirement_error = match (mode, op) {
                            // With a mismatch pending the add-on tests
                            // leave the code the check began with, 0.
                            (Interpreter::Units, Op::HasAddon(_) | Op::NoAddon) if pending => 0,
                            (Interpreter::Units, Op::AlwaysFail) => 0x15,
                            _ => op_error(op),
                        };
                    }
                    if passed {
                        return self.run_program_end(mode, allow_hallucination, unit);
                    }
                    return if ends_unmet(mode, op) {
                        Checked::Unmet
                    } else {
                        Checked::Refused
                    };
                }
                Step::Add(n) => sum += n,
            }
            // An op followed by Or joins the next one's group; any other ends its group.
            if ops.get(i) == Some(&Op::Or) {
                i += 1;
                continue;
            }
            if (mode == Interpreter::Generic && pending) || (sum == 0 && fail_if_empty) {
                // Either interpreter fails an empty group with 8, whatever op left it empty;
                // the units one even with a mismatch pending: under the legacy
                // rule the computer AI discards on it.
                // The generic interpreter's pending mismatch returns 0; an empty group -1.
                let (error, result) = match mode {
                    Interpreter::Generic if pending => (0x19, Checked::Refused),
                    _ => (8, Checked::Unmet),
                };
                self.requirement_error = error;
                return result;
            }
            sum = 0;
            fail_if_empty = true;
        }
    }

    /// A program that ran to its end: the generic interpreter then fails a hallucination (0x16)
    /// unless the program ran 0xFF1E. The units interpreter's preamble already refused one.
    fn run_program_end(
        &mut self,
        mode: Interpreter,
        allow_hallucination: bool,
        unit: Slot,
    ) -> Checked {
        if mode == Interpreter::Generic
            && !allow_hallucination
            && self.units[unit].status_flags & status::HALLUCINATION != 0
        {
            self.requirement_error = 0x16;
            return Checked::Refused;
        }
        Checked::Allowed
    }

    /// One op other than the group structure, Current Unit Is and the level jump.
    fn requirement_op(
        &mut self,
        op: Op,
        mode: Interpreter,
        pending: bool,
        player: u8,
        unit: Slot,
    ) -> Step {
        let p = usize::from(player);
        let u = &self.units[unit];
        let test = |ok: bool| if ok { Step::Add(1) } else { Step::End(false) };
        let generic = mode == Interpreter::Generic;
        let landed = u.status_flags & status::GROUNDED_BUILDING != 0;
        match op {
            // Modify the Phase Variance counts one more of the type, for unit requirements only.
            Op::Has(x) => Step::Add(
                self.players.completed.by_type[x.index()][p]
                    + i32::from(!generic && self.cheat(PHASE_VARIANCE)),
            ),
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
            // 0xFF11: the generic interpreter (`check_dat_requirements`) also passes
            // a burrowed unit with AI, so a computer's burrowed Defiler can cast.
            Op::NotBurrowed => test(
                u.status_flags & status::BURROWED == 0
                    || (generic && u.ai != crate::ai::UnitAi::None),
            ),
            Op::NoAddon if !generic => test(u.building.addon.is_none()),
            // 0xFF10: the +0x128 link set fails 3/0. The one stock program first
            // requires a silo, where the link is the missile; on any other type +0x128 is another
            // view, and the pending mismatch fails the check whatever this op does.
            Op::NoNuke if !generic && (u.unit_id.0 == 0x6c || pending) => {
                test(!self.specific2_set(unit))
            }
            // 0xFF0E: hangar space (special-units.md 1.4), else fail 3/0.
            Op::HangarSpace if !generic => test(self.hangar_has_space(unit)),
            Op::HasAddon(x) if !generic => {
                let a = u.building.addon;
                test((a.is_some() && self.units[a].unit_id == x) || self.cheat(PHASE_VARIANCE))
            }
            Op::Burrowed => test(u.status_flags & status::BURROWED != 0),
            Op::AlwaysFail | Op::Never => Step::End(false),
            Op::BroodWar => test(self.brood_war),
            Op::TechResearched(t) if !generic => {
                test(self.players.tech_researched[p][t.index()] != 0 || self.cheat(MEDIEVAL_MAN))
            }
            // `unit_has_eligible_right_click_action`: not a landed building, and
            // an action other than 0 and 3.
            Op::RightClickEligible if generic => {
                test(!landed && !matches!(self.right_click_action(unit), 0 | 3))
            }
            Op::Worker if generic => test(
                broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()]
                    & special_ability::WORKER
                    != 0,
            ),
            Op::HasRightClick if generic => test(self.right_click_action(unit) != 0),
            // 0xFF18: `unit_can_transport_units`: +1, else nothing.
            Op::CanTransport if generic => Step::Add(i32::from(self.can_transport_units(unit))),
            // 0xFF1B: a Vulture's mine count (+0x108) not 0: +1, else fail 8/0.
            Op::HasSpiderMines if generic => test(u.mine_count != 0),
            // 0xFF1C: a hero (units.dat special ability flag 0x40): +1, else nothing.
            Op::Hero if generic => Step::Add(i32::from(
                broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()]
                    & special_ability::HERO
                    != 0,
            )),
            // 0xFF0D: `unit_specific2_unit_pointer` (+0x128) null: +1, else fail
            // 8/0. The only stock program with it (0x2E) first requires a Nydus Canal, whose field
            // is its exit; on another type the pending mismatch fails the check with 0x19 at the
            // group's end.
            Op::NoUnitLink if generic && (u.unit_id.0 == 0x86 || pending) => {
                test(!self.specific2_set(unit))
            }
            Op::NoUnitLink if generic => {
                self.mark_inexact(Inexact::NonStock("requirement op 0xFF0D on a non-canal"));
                Step::End(false)
            }
            // 0xFF19: `unit_is_single_entity_type`, units.dat flag 0x800 (a
            // powerup): +1, else fail 0x13/0.
            Op::SingleEntity if generic => test(
                broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()]
                    & special_ability::SINGLE_ENTITY
                    != 0,
            ),
            // 0xFF1A: `unit_is_subunit_type` (units.dat flag 0x10): +1, else fail
            // 0x13/0.
            Op::SubunitType if generic => test(crate::collision::is_subunit_type(u.unit_id)),
            Op::FlyingBuildingType if generic => test(
                broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()]
                    & special_ability::FLYING_BUILDING
                    != 0,
            ),
            _ => {
                // Ops no stock program runs in this interpreter: 0xFF15 (can attack), the level
                // section markers, and ops this interpreter does not handle.
                self.mark_inexact(Inexact::Unsupported(unbuilt_op(op, mode)));
                Step::End(false)
            }
        }
    }

    /// Whether the qword at unit +0x128 (`unit_specific2_unit_pointer`) is not
    /// null, read through the union view the unit's type uses. A type with none of these views
    /// is taken as null.
    fn specific2_set(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        let flags = broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()];
        match u.unit_id.0 {
            0x6c => u.building.silo_nuke.is_some(),
            0x86 => u.building.nydus_partner.is_some(),
            0x9c => self.pylon_aura(unit).is_some(),
            0x83..=0x85 => u.larva_weights != [0; 4],
            _ if flags & special_ability::RESOURCE_CONTAINER != 0 => {
                let r = &u.resource;
                r.amount != 0 || r.iscript_anim != 0 || r.has_awaiting_workers != 0
            }
            _ if flags & 0x8 != 0 => u.worker.harvest_target.is_some(),
            _ if flags & 0x800 != 0 => u.powerup.origin != crate::geom::Point::default(),
            _ => u.nuke_dot.is_some(),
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

/// Whether a failing op ends the check with -1 and not 0: 0xFF22 in both interpreters, and in
/// the units one a missing add-on (0xFF04), an unresearched tech (0xFF25) and a unit not
/// burrowed (0xFF26).
fn ends_unmet(mode: Interpreter, op: Op) -> bool {
    match op {
        Op::AlwaysFail => true,
        Op::HasAddon(_) | Op::TechResearched(_) | Op::Burrowed => mode == Interpreter::Units,
        _ => false,
    }
}

/// The error code a failing op leaves, as both interpreters set it (`check_unit_requirements`,
/// `check_dat_requirements`) for the ops each runs.
fn op_error(op: Op) -> u8 {
    match op {
        Op::Has(_) | Op::HasAny(_) => 8,
        Op::CurrentUnitIs(_) => 0x19,
        Op::Landed => 7,
        Op::Lifted => 6,
        Op::NotLanded
        | Op::LandedGeneric
        | Op::RightClickEligible
        | Op::CanAttack
        | Op::Worker
        | Op::FlyingBuildingType
        | Op::SingleEntity
        | Op::SubunitType => 0x13,
        Op::Idle
        | Op::NotConstructing
        | Op::NotResearching
        | Op::NotUpgrading
        | Op::NotScvConstructing
        | Op::NotBurrowed
        | Op::Burrowed => 5,
        Op::HasAddon(_) | Op::NoAddon => 4,
        Op::HangarSpace | Op::NoNuke => 3,
        Op::NoUnitLink | Op::HasSpiderMines | Op::HasRightClick => 8,
        Op::TechResearched(_) | Op::CheckedTechResearched => 9,
        Op::AlwaysFail | Op::Never => 0x17,
        Op::BroodWar => 0x1a,
        _ => 0,
    }
}

/// The inexact reason of an op this interpreter does not run, by op and interpreter.
fn unbuilt_op(op: Op, mode: Interpreter) -> &'static str {
    let generic = mode == Interpreter::Generic;
    match (op, generic) {
        (Op::Has(_), true) => "requirement op unit count, generic interpreter",
        (Op::Has(_), false) => "requirement op unit count, units interpreter",
        (Op::Or, true) => "requirement op 0xFF01 (or), generic interpreter",
        (Op::Or, false) => "requirement op 0xFF01 (or), units interpreter",
        (Op::CurrentUnitIs(_), true) => {
            "requirement op 0xFF02 (current unit is), generic interpreter"
        }
        (Op::CurrentUnitIs(_), false) => {
            "requirement op 0xFF02 (current unit is), units interpreter"
        }
        (Op::HasAny(_), true) => "requirement op 0xFF03 (has any), generic interpreter",
        (Op::HasAny(_), false) => "requirement op 0xFF03 (has any), units interpreter",
        (Op::HasAddon(_), true) => "requirement op 0xFF04 (has add-on), generic interpreter",
        (Op::HasAddon(_), false) => "requirement op 0xFF04 (has add-on), units interpreter",
        (Op::Landed, true) => "requirement op 0xFF05 (landed), generic interpreter",
        (Op::Landed, false) => "requirement op 0xFF05 (landed), units interpreter",
        (Op::Lifted, true) => "requirement op 0xFF06 (lifted), generic interpreter",
        (Op::Lifted, false) => "requirement op 0xFF06 (lifted), units interpreter",
        (Op::Idle, true) => "requirement op 0xFF07 (idle), generic interpreter",
        (Op::Idle, false) => "requirement op 0xFF07 (idle), units interpreter",
        (Op::NotConstructing, true) => {
            "requirement op 0xFF08 (not constructing), generic interpreter"
        }
        (Op::NotConstructing, false) => {
            "requirement op 0xFF08 (not constructing), units interpreter"
        }
        (Op::NotResearching, true) => {
            "requirement op 0xFF09 (not researching), generic interpreter"
        }
        (Op::NotResearching, false) => "requirement op 0xFF09 (not researching), units interpreter",
        (Op::NotUpgrading, true) => "requirement op 0xFF0A (not upgrading), generic interpreter",
        (Op::NotUpgrading, false) => "requirement op 0xFF0A (not upgrading), units interpreter",
        (Op::NotScvConstructing, true) => {
            "requirement op 0xFF0B (not an SCV constructing), generic interpreter"
        }
        (Op::NotScvConstructing, false) => {
            "requirement op 0xFF0B (not an SCV constructing), units interpreter"
        }
        (Op::NoAddon, true) => "requirement op 0xFF0C (no add-on), generic interpreter",
        (Op::NoAddon, false) => "requirement op 0xFF0C (no add-on), units interpreter",
        (Op::NoUnitLink, true) => {
            "requirement op 0xFF0D (no unit-specific link), generic interpreter"
        }
        (Op::NoUnitLink, false) => {
            "requirement op 0xFF0D (no unit-specific link), units interpreter"
        }
        (Op::HangarSpace, true) => "requirement op 0xFF0E (hangar space), generic interpreter",
        (Op::HangarSpace, false) => "requirement op 0xFF0E (hangar space), units interpreter",
        (Op::CheckedTechResearched, true) => {
            "requirement op 0xFF0F (checked tech researched), generic interpreter"
        }
        (Op::CheckedTechResearched, false) => {
            "requirement op 0xFF0F (checked tech researched), units interpreter"
        }
        (Op::NoNuke, true) => "requirement op 0xFF10 (no nuke), generic interpreter",
        (Op::NoNuke, false) => "requirement op 0xFF10 (no nuke), units interpreter",
        (Op::NotBurrowed, true) => "requirement op 0xFF11 (not burrowed), generic interpreter",
        (Op::NotBurrowed, false) => "requirement op 0xFF11 (not burrowed), units interpreter",
        (Op::NotLanded, true) => "requirement op 0xFF12 (not landed), generic interpreter",
        (Op::NotLanded, false) => "requirement op 0xFF12 (not landed), units interpreter",
        (Op::LandedGeneric, true) => "requirement op 0xFF13 (landed), generic interpreter",
        (Op::LandedGeneric, false) => "requirement op 0xFF13 (landed), units interpreter",
        (Op::RightClickEligible, true) => {
            "requirement op 0xFF14 (eligible right-click), generic interpreter"
        }
        (Op::RightClickEligible, false) => {
            "requirement op 0xFF14 (eligible right-click), units interpreter"
        }
        (Op::CanAttack, true) => "requirement op 0xFF15 (can attack), generic interpreter",
        (Op::CanAttack, false) => "requirement op 0xFF15 (can attack), units interpreter",
        (Op::Worker, true) => "requirement op 0xFF16 (worker), generic interpreter",
        (Op::Worker, false) => "requirement op 0xFF16 (worker), units interpreter",
        (Op::FlyingBuildingType, true) => {
            "requirement op 0xFF17 (flying building type), generic interpreter"
        }
        (Op::FlyingBuildingType, false) => {
            "requirement op 0xFF17 (flying building type), units interpreter"
        }
        (Op::CanTransport, true) => "requirement op 0xFF18 (can transport), generic interpreter",
        (Op::CanTransport, false) => "requirement op 0xFF18 (can transport), units interpreter",
        (Op::SingleEntity, true) => "requirement op 0xFF19 (single entity), generic interpreter",
        (Op::SingleEntity, false) => "requirement op 0xFF19 (single entity), units interpreter",
        (Op::SubunitType, true) => "requirement op 0xFF1A (subunit type), generic interpreter",
        (Op::SubunitType, false) => "requirement op 0xFF1A (subunit type), units interpreter",
        (Op::HasSpiderMines, true) => {
            "requirement op 0xFF1B (has spider mines), generic interpreter"
        }
        (Op::HasSpiderMines, false) => {
            "requirement op 0xFF1B (has spider mines), units interpreter"
        }
        (Op::Hero, true) => "requirement op 0xFF1C (hero), generic interpreter",
        (Op::Hero, false) => "requirement op 0xFF1C (hero), units interpreter",
        (Op::HasRightClick, true) => {
            "requirement op 0xFF1D (has a right-click action), generic interpreter"
        }
        (Op::HasRightClick, false) => {
            "requirement op 0xFF1D (has a right-click action), units interpreter"
        }
        (Op::AllowHallucination, true) => {
            "requirement op 0xFF1E (allow hallucination), generic interpreter"
        }
        (Op::AllowHallucination, false) => {
            "requirement op 0xFF1E (allow hallucination), units interpreter"
        }
        (Op::UpgradeLevelJump { .. }, true) => {
            "requirement op 0xFF1F (upgrade level jump), generic interpreter"
        }
        (Op::UpgradeLevelJump { .. }, false) => {
            "requirement op 0xFF1F (upgrade level jump), units interpreter"
        }
        (Op::SectionLevel1, true) => "requirement op 0xFF20 (level 1 section), generic interpreter",
        (Op::SectionLevel1, false) => "requirement op 0xFF20 (level 1 section), units interpreter",
        (Op::SectionLevel2, true) => "requirement op 0xFF21 (level 2 section), generic interpreter",
        (Op::SectionLevel2, false) => "requirement op 0xFF21 (level 2 section), units interpreter",
        (Op::AlwaysFail, true) => "requirement op 0xFF22 (always fail), generic interpreter",
        (Op::AlwaysFail, false) => "requirement op 0xFF22 (always fail), units interpreter",
        (Op::Never, true) => "requirement op 0xFF23 (never), generic interpreter",
        (Op::Never, false) => "requirement op 0xFF23 (never), units interpreter",
        (Op::BroodWar, true) => "requirement op 0xFF24 (Brood War), generic interpreter",
        (Op::BroodWar, false) => "requirement op 0xFF24 (Brood War), units interpreter",
        (Op::TechResearched(_), true) => {
            "requirement op 0xFF25 (tech researched), generic interpreter"
        }
        (Op::TechResearched(_), false) => {
            "requirement op 0xFF25 (tech researched), units interpreter"
        }
        (Op::Burrowed, true) => "requirement op 0xFF26 (burrowed), generic interpreter",
        (Op::Burrowed, false) => "requirement op 0xFF26 (burrowed), units interpreter",
        (Op::End, true) => "requirement op 0xFFFF (end), generic interpreter",
        (Op::End, false) => "requirement op 0xFFFF (end), units interpreter",
    }
}

#[cfg(test)]
mod tests;
