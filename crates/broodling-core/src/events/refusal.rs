//! What the game declines and why. The reasons are worked out only for a game with a log, after
//! the check that failed has run: from the checks' own tests before a requirement program, the
//! error code a program left, or the cost.

use super::Event;
use crate::ai::UnitAi;
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::production::NO_UNIT;
use crate::timers::is_disabled;
use crate::unit::status;
use broodling_rules::generated::orders;
use broodling_rules::generated::requirements::{ORDERS, TECH_USE};
use broodling_rules::requirements::{Op, Programs};
use broodling_rules::{OrderId, UnitId};

/// orders.dat's "no tech".
const NO_TECH: u8 = 0x2c;
const SPIDER_MINES: u8 = 3;
const LURKER_ASPECT: u8 = 0x20;
const LURKER: u16 = 0x67;
const UNLOAD: u8 = 0x6f;
/// The orders of a Build command that place a building: a Drone's, an SCV's, a Probe's two, an
/// add-on's, a Nydus Canal's exit and a landing.
const BUILD_ORDERS: [u8; 7] = [0x19, 0x1e, 0x1f, 0x20, 0x24, 0x2e, 0x47];

/// What a unit was to do that the game declined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Place a building of this type, an add-on or a Nydus Canal's exit included.
    Build(u16),
    /// Train this type, Interceptors and Scarabs included.
    Train(u16),
    /// Turn into this type: a Zerg unit, or a Zerg building into its next tier.
    Morph(u16),
    /// Land, for a lifted building of this type.
    Land(u16),
    Research(u8),
    Upgrade(u8),
    /// Use this tech: cast a spell, siege, burrow, cloak, stim, lay a mine, merge.
    Use(u8),
    /// Any other order.
    Order(u8),
}

impl Action {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Build(_) => "build",
            Self::Train(_) => "train",
            Self::Morph(_) => "morph",
            Self::Land(_) => "land",
            Self::Research(_) => "research",
            Self::Upgrade(_) => "upgrade",
            Self::Use(_) => "use",
            Self::Order(_) => "order",
        }
    }

    /// Whether its point is the center of a building to be.
    pub const fn places(self) -> bool {
        matches!(self, Self::Build(_) | Self::Land(_))
    }

    /// Whether a command gives it to a whole selection, which passes over the units it is not
    /// for.
    const fn for_group(self) -> bool {
        matches!(self, Self::Morph(_) | Self::Use(_) | Self::Order(_))
    }
}

/// When a refusal happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// As the command ran.
    Command,
    /// At the site, as a building was to go down there: a worker's, an add-on's, a Nydus
    /// Canal's exit, a building landing.
    Arrival,
    /// As the unit carried its order out: a spell about to be cast, a morph about to begin.
    Order,
}

impl Phase {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Arrival => "arrival",
            Self::Order => "order",
        }
    }
}

/// Why the game declined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Minerals,
    Gas,
    Supply,
    Energy,
    /// Too few for Stim Packs' cost.
    HitPoints,
    /// The placement test's code (`construction.md` 1.1.1).
    Placement(u8),
    /// The unit stopped short of its site.
    OutOfRange,
    /// The unit could get no closer to its site or target.
    Stuck,
    /// The target is gone, or not one the spell takes.
    InvalidTarget,
    /// Held by Lockdown, Stasis or Maelstrom, or without power.
    Disabled,
    /// A building or unit the player must have.
    Requirements,
    /// A tech not researched yet.
    NotResearched,
    Researched,
    /// At its highest level.
    MaxLevel,
    /// Under way already.
    InProgress,
    /// Ruled out by the map.
    Unavailable,
    /// The production queue or the order queue is full.
    QueueFull,
    /// No space: a transport, a hangar or a silo that is full, nowhere to unload.
    NoRoom,
    /// No Nuclear Missile is ready.
    NoNuke,
    /// The Vulture is out of Spider Mines.
    NoMines,
    /// The game holds no more units.
    UnitLimit,
    /// At something that does not let it: training, researching, constructing.
    Busy,
    Burrowed,
    Landed,
    Lifted,
    /// The add-on it needs is missing, or it has one already.
    AddOn,
    /// Still being made.
    Incomplete,
    Hallucination,
    /// Not a type that can do it.
    WrongUnit,
    /// Another player's.
    NotOwned,
    /// A Drone was no longer at its spot.
    Moved,
}

impl Refusal {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Minerals => "minerals",
            Self::Gas => "gas",
            Self::Supply => "supply",
            Self::Energy => "energy",
            Self::HitPoints => "hit points",
            Self::Placement(code) => placement_name(code),
            Self::OutOfRange => "out of range",
            Self::Stuck => "stuck",
            Self::InvalidTarget => "invalid target",
            Self::Disabled => "disabled",
            Self::Requirements => "requirements",
            Self::NotResearched => "not researched",
            Self::Researched => "already researched",
            Self::MaxLevel => "max level",
            Self::InProgress => "in progress",
            Self::Unavailable => "unavailable",
            Self::QueueFull => "queue full",
            Self::NoRoom => "no room",
            Self::NoNuke => "no nuke",
            Self::NoMines => "no mines",
            Self::UnitLimit => "unit limit",
            Self::Busy => "busy",
            Self::Burrowed => "burrowed",
            Self::Landed => "landed",
            Self::Lifted => "lifted",
            Self::AddOn => "add-on",
            Self::Incomplete => "incomplete",
            Self::Hallucination => "hallucination",
            Self::WrongUnit => "wrong unit",
            Self::NotOwned => "not owned",
            Self::Moved => "moved",
        }
    }
}

/// A placement code's meaning (`construction.md` 1.1.1).
pub const fn placement_name(code: u8) -> &'static str {
    match code {
        1 => "invisible unit in the way",
        2 => "too close to resources",
        3 => "outside the map",
        4 => "blocked",
        5 => "no creep",
        6 => "no power",
        7 => "unreachable",
        8 => "no geyser",
        9 => "not visible",
        0xa => "unexplored",
        _ => "placement",
    }
}

/// Whether the program for `id` is for other unit types than `ty`: it names some, and not `ty`.
/// A program may test the tech before the type, so its error code alone does not tell.
fn for_other_types(programs: &Programs, id: u8, ty: UnitId) -> bool {
    let ops = programs.program(usize::from(id)).unwrap_or_default();
    let types = || ops.iter().filter(|op| matches!(op, Op::CurrentUnitIs(_)));
    types().next().is_some() && !types().any(|&op| op == Op::CurrentUnitIs(ty))
}

/// `pos` as a target with no unit, for a refusal at a point.
pub(crate) const fn point(pos: Point) -> Option<Target> {
    Some(Target {
        pos,
        unit: Slot::NONE,
    })
}

impl Game {
    /// The game declined `action` for `unit`; `at` is the target it was for, a building's
    /// center for a placement.
    pub(crate) fn event_refused(
        &mut self,
        unit: Slot,
        action: Action,
        at: Option<Target>,
        phase: Phase,
        reason: Refusal,
    ) {
        if self.events.is_some() {
            let unit = self.event_ref(unit);
            let target = self.event_ref(at.map_or(Slot::NONE, |t| t.unit));
            self.push_event(Event::Refused {
                unit,
                action,
                target,
                at: at.map(|t| (t.pos.x, t.pos.y)),
                phase,
                reason,
            });
        }
    }

    /// [`Self::event_refused`] for a building whose cost check failed, with its reason.
    pub(crate) fn event_unaffordable(
        &mut self,
        unit: Slot,
        ty: UnitId,
        at: Option<Target>,
        phase: Phase,
    ) {
        if self.events.is_some() {
            let reason = self.afford_refusal(self.units[unit].player, ty, true);
            self.event_refused(unit, Action::Build(ty.0), at, phase, reason);
        }
    }

    /// The requirement check for `action` just failed. A unit the command passes over
    /// because its type cannot do it, or that is another player's, is not a refusal.
    pub(crate) fn event_declined(
        &mut self,
        unit: Slot,
        player: u8,
        action: Action,
        at: Option<Target>,
        phase: Phase,
    ) {
        if self.events.is_some() {
            let reason = self.check_refusal(action, player, unit);
            let passed_over = match reason {
                Refusal::WrongUnit => action.for_group(),
                Refusal::NotOwned => true,
                _ => false,
            };
            if !passed_over {
                self.event_refused(unit, action, at, phase, reason);
            }
        }
    }

    /// The Build command's checks failed for `action` through `order`.
    pub(crate) fn event_build_declined(
        &mut self,
        unit: Slot,
        player: u8,
        order: OrderId,
        action: Action,
        site: Option<Target>,
    ) {
        if self.events.is_some() && BUILD_ORDERS.contains(&order.0) {
            // Landing and a canal's exit are for a building of the type itself.
            let own = matches!(order.0, 0x2e | 0x47);
            let reason = match action {
                Action::Build(t) | Action::Land(t) if own && self.units[unit].unit_id.0 != t => {
                    Refusal::WrongUnit
                }
                _ => self.check_refusal(Action::Order(order.0), player, unit),
            };
            self.event_refused(unit, action, site, Phase::Command, reason);
        }
    }

    /// The caster gives up the spell its order is for. A computer's tries its spells over and
    /// over, so its own are not reported.
    pub(crate) fn event_cast_refused(&mut self, unit: Slot, reason: Refusal) {
        if self.events.is_some() && self.unit_ai(unit) == UnitAi::None {
            let r = &self.units[unit];
            let (order, at) = (r.order, r.order_target);
            let action = match orders::TECH.get(order.index()) {
                Some(&t) if t < NO_TECH => Action::Use(t),
                _ => Action::Order(order.0),
            };
            self.event_refused(unit, action, Some(at), Phase::Order, reason);
        }
    }

    /// An Unload command for the passenger `p` did nothing.
    pub(crate) fn event_unload_refused(&mut self, p: Slot) {
        if self.events.is_some() {
            let transport = self.units[p].connected;
            let t = &self.units[transport];
            let reason = if is_disabled(t) {
                Refusal::Disabled
            } else if t.order_timer != 0 && t.status_flags & status::GROUNDED_BUILDING == 0 {
                // The wait after the unit before it.
                Refusal::Busy
            } else {
                Refusal::NoRoom
            };
            let at = Target {
                pos: self.unit_pos(transport),
                unit: p,
            };
            let unload = Action::Order(UNLOAD);
            self.event_refused(transport, unload, Some(at), Phase::Command, reason);
        }
    }

    /// `unit`, not a computer's, gives up entering the transport `t`, which does not take it.
    pub(crate) fn event_boarding_refused(&mut self, unit: Slot, t: Slot) {
        if self.events.is_some() && t.is_some() && self.unit_ai(unit) == UnitAi::None {
            let reason = if !self.can_transport_units(t) {
                Refusal::InvalidTarget
            } else if is_disabled(&self.units[t]) {
                Refusal::Disabled
            } else {
                Refusal::NoRoom
            };
            let (order, at) = (self.units[unit].order.0, self.units[unit].order_target);
            let enter = Action::Order(order);
            self.event_refused(unit, enter, Some(at), Phase::Order, reason);
        }
    }

    /// `check_order_requirements` for a command, a failure logged.
    pub(crate) fn command_may_order(
        &mut self,
        order: OrderId,
        player: u8,
        unit: Slot,
        at: Option<Target>,
    ) -> bool {
        let passed = self.check_order_requirements(order, player, unit);
        if !passed {
            self.event_declined(unit, player, Action::Order(order.0), at, Phase::Command);
        }
        passed
    }

    /// `check_tech_use_requirements` for a command, a failure logged.
    pub(crate) fn command_may_use(
        &mut self,
        tech: u8,
        player: u8,
        unit: Slot,
        at: Option<Target>,
    ) -> bool {
        let passed = self.check_tech_use_requirements(tech, player, unit);
        if !passed {
            self.event_declined(unit, player, Action::Use(tech), at, Phase::Command);
        }
        passed
    }

    /// Why the requirement check for `action` that just ran failed.
    pub(crate) fn check_refusal(&self, action: Action, player: u8, unit: Slot) -> Refusal {
        let ty = self.units[unit].unit_id;
        let other_types = match action {
            Action::Use(t) => for_other_types(&TECH_USE, t, ty),
            Action::Order(o) => for_other_types(&ORDERS, o, ty),
            _ => false,
        };
        if other_types {
            return Refusal::WrongUnit;
        }
        // The tech the check asked for: a Hydralisk's morph asks for its tech, where the other
        // morphs ask for the type.
        let tech = match action {
            Action::Use(t) => Some(t),
            Action::Morph(LURKER) => Some(LURKER_ASPECT),
            _ => None,
        };
        let preamble = match action {
            Action::Order(o) => Some(self.order_preamble(OrderId(o), player, unit)),
            _ => tech.map(|t| self.tech_use_preamble(t, player, unit)),
        };
        match preamble {
            Some(Some(reason)) => return reason,
            Some(None) if self.unstarted_morph_refuses(unit) => return Refusal::Busy,
            _ => {}
        }
        // The error codes (`requirements`).
        match self.requirement_error {
            1 => Refusal::NotOwned,
            2 => Refusal::Unavailable,
            3 if self.units[unit].build_queue.contains(&NO_UNIT) => Refusal::NoRoom,
            3 => Refusal::QueueFull,
            4 => Refusal::AddOn,
            5 if self.units[unit].status_flags & status::BURROWED != 0 => Refusal::Burrowed,
            5 => Refusal::Busy,
            6 => Refusal::Landed,
            7 => Refusal::Lifted,
            // An unresearched tech leaves the code of an empty group.
            8 if tech.is_some_and(|t| !self.has_tech(player, t)) => Refusal::NotResearched,
            8 if tech == Some(SPIDER_MINES) => Refusal::NoMines,
            9 => Refusal::NotResearched,
            0xa => Refusal::Disabled,
            0xc => Refusal::InProgress,
            0xd => Refusal::Researched,
            0xe => Refusal::MaxLevel,
            0x13 | 0x19 => Refusal::WrongUnit,
            0x14 => Refusal::Incomplete,
            0x16 => Refusal::Hallucination,
            _ => Refusal::Requirements,
        }
    }

    fn has_tech(&self, player: u8, tech: u8) -> bool {
        self.players
            .tech_researched
            .get(usize::from(player))
            .and_then(|row| row.get(usize::from(tech)))
            .is_some_and(|&r| r != 0)
    }

    /// Why `check_unit_resources_and_supply(player, ty, supply)` fails, in its order.
    pub(crate) fn afford_refusal(&self, player: u8, ty: UnitId, supply: bool) -> Refusal {
        let p = usize::from(player);
        if ty.0 >= NO_UNIT {
            return Refusal::Requirements;
        }
        if self.players.minerals[p] < u32::from(self.unit_minerals(ty.index())) {
            Refusal::Minerals
        } else if self.players.gas[p] < u32::from(self.unit_gas(ty.index())) {
            Refusal::Gas
        } else if supply && !self.check_unit_supply(player, ty) {
            Refusal::Supply
        } else {
            Refusal::Requirements
        }
    }
}
