//! The lives of units in the event stream, told in the game's terms (`events` module docs): a
//! creation another event announces better is held back and dropped, the type changes a unit
//! goes through while it is made are not reported, and a death says why it happened.

use super::hooks::{player_race, player_supply};
use super::{Cause, Event, EventLog, NO_UNIT, Record, Tracked, UnitRef};
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::UnitId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

const VESPENE_GEYSER: u16 = 0xbc;
const DRONE: u16 = 0x29;
/// Refinery, Extractor and Assimilator.
const GAS_BUILDINGS: [u16; 3] = [0x6e, 0x95, 0x9d];
/// Units whose time runs out: Broodling, Dark Swarm, Disruption Web, Scanner Sweep and Map
/// Revealer.
const TIMED: [u16; 5] = [0x28, 0xca, 0x69, 0x21, 0x65];
/// Units that use themselves up: Scourge, Infested Terran, Spider Mine, Scarab and Nuclear
/// Missile.
const SPENT: [u16; 5] = [0x2f, 0x32, 0x0d, 0x55, 0x0e];
const MINERAL_FIELDS: [u16; 3] = [0xb0, 0xb1, 0xb2];
const INTERCEPTOR: u16 = 0x49;

/// Whether units of type `t` are buildings, which the building events name.
pub fn is_building(t: u16) -> bool {
    units::SPECIAL_ABILITY_FLAGS
        .get(usize::from(t))
        .is_some_and(|&f| f & special_ability::BUILDING != 0)
}

/// `slot`'s unit as an event names it now, a subunit as its base unit; none if the log has no
/// id for it.
pub(super) fn unit_ref(g: &Game, log: &EventLog, slot: Slot) -> UnitRef {
    if slot.is_none() {
        return UnitRef::NONE;
    }
    let base = if crate::collision::is_subunit_type(g.units[slot].unit_id) {
        g.units[slot].subunit
    } else {
        slot
    };
    let id = log.id(base);
    if id == NO_UNIT {
        return UnitRef::NONE;
    }
    let r = &g.units[base];
    UnitRef {
        id,
        unit_type: r.unit_id.0,
        player: r.player,
        x: r.flingy.position.x,
        y: r.flingy.position.y,
        parent: parent_id(log, base, r.hangar_parent),
    }
}

/// The log's id of `parent`, the Carrier or Reaver of the unit in `child`, while both live: a
/// dead unit's slot keeps its last link, and a command can still name the unit by its tag after
/// another unit took the parent's slot.
fn parent_id(log: &EventLog, child: Slot, parent: Slot) -> u32 {
    if log.live(child) && log.live(parent) {
        log.id(parent)
    } else {
        NO_UNIT
    }
}

/// Why a unit no hit killed died, from what it is.
fn removal_cause(g: &Game, u: Slot) -> Cause {
    let r = &g.units[u];
    // An Interceptor without its Carrier was left in flight to run out.
    let stray = r.unit_id.0 == INTERCEPTOR && r.hangar_parent.is_none();
    if r.status_flags & status::HALLUCINATION != 0 || TIMED.contains(&r.unit_id.0) || stray {
        Cause::Expired
    } else if SPENT.contains(&r.unit_id.0) {
        Cause::Spent
    } else if MINERAL_FIELDS.contains(&r.unit_id.0) {
        Cause::Depleted
    } else {
        Cause::Removed
    }
}

impl Game {
    /// `slot`'s unit as events name it now ([`unit_ref`]).
    pub(super) fn event_ref(&self, slot: Slot) -> UnitRef {
        self.events
            .as_deref()
            .map_or(UnitRef::NONE, |log| unit_ref(self, log, slot))
    }

    pub(crate) fn event_unit_created(&mut self, u: Slot) {
        if self.events.is_some() {
            self.log_unit_created(u);
        }
    }

    /// The unit gets its id, and its creation is held back ([`EventLog::pending`]).
    #[cold]
    #[inline(never)]
    pub(super) fn log_unit_created(&mut self, u: Slot) {
        if crate::collision::is_subunit_type(self.units[u].unit_id) {
            return;
        }
        let r = &self.units[u];
        let (unit_type, player, pos, order) = (r.unit_id.0, r.player, r.flingy.position, r.order.0);
        let parent = r.hangar_parent;
        let tag = self.units.pool.tag_of(u).raw();
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        log.flush_pending();
        let id = log.next_id;
        log.next_id += 1;
        log.ids[u.index()] = id;
        log.geysers[u.index()] = NO_UNIT;
        log.units[u.index()] = Tracked {
            live: true,
            owner: player,
            order,
            ..Tracked::default()
        };
        let unit = UnitRef {
            id,
            unit_type,
            player,
            x: pos.x,
            y: pos.y,
            parent: if log.live(parent) {
                log.id(parent)
            } else {
                NO_UNIT
            },
        };
        let event = Event::UnitCreated {
            unit,
            tag,
            source: UnitRef::NONE,
        };
        log.pending = Some((u, Record { frame, event }));
    }

    /// `child`, just created, came from `source`.
    pub(crate) fn event_created_by(&mut self, child: Slot, source: Slot) {
        if self.events.is_some() {
            let from = self.event_ref(source);
            if let Some(log) = self.events.as_deref_mut()
                && let Some((slot, r)) = log.pending.as_mut()
                && *slot == child
                && let Event::UnitCreated { source, .. } = &mut r.event
            {
                *source = from;
            }
        }
    }

    /// A richer event announces the unit in `slot`, just created as `ty`: its held-back
    /// creation is dropped. A creation of another type (a Drone that becomes its building) is
    /// the unit's own and stays.
    fn claim_created(&mut self, slot: Slot, ty: UnitId) {
        if let Some(log) = self.events.as_deref_mut()
            && let Some((s, r)) = &log.pending
            && *s == slot
            && matches!(r.event, Event::UnitCreated { unit, .. } if unit.unit_type == ty.0)
        {
            log.pending = None;
        }
    }

    pub(crate) fn event_unit_completed(&mut self, u: Slot) {
        if self.events.is_some() {
            self.log_unit_completed(u);
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn log_unit_completed(&mut self, u: Slot) {
        let unit = self.event_ref(u);
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        if !log.live(u) {
            return;
        }
        let t = &mut log.units[u.index()];
        let made = core::mem::take(&mut t.making);
        if core::mem::take(&mut t.reverting) {
            return;
        }
        // A unit complete as it is created is announced so by its creation: the units at the
        // start, Larvae, Broodlings, Spider Mines, the second of a Zergling pair, ...
        if !made && log.pending.as_ref().is_some_and(|(s, _)| *s == u) {
            return;
        }
        let event = if is_building(unit.unit_type) {
            Event::BuildingCompleted { unit }
        } else {
            Event::UnitCompleted { unit }
        };
        log.push(frame, event);
    }

    /// Before `transform_unit` turns `u` into `to`.
    pub(crate) fn event_unit_morphed(&mut self, u: Slot, to: UnitId) {
        if self.events.is_some() {
            self.log_unit_morphed(u, to);
        }
    }

    /// Only a change no other event covers: not a step of a unit being made or going back,
    /// and not a geyser's, which its gas building's start and end tell.
    #[cold]
    #[inline(never)]
    fn log_unit_morphed(&mut self, u: Slot, to: UnitId) {
        let from = self.units[u].unit_id.0;
        let unit = self.event_ref(u).as_type(to.0);
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        let t = log.units[u.index()];
        if !t.live || t.making || t.reverting || from == to.0 {
            return;
        }
        if from != VESPENE_GEYSER && to.0 != VESPENE_GEYSER {
            log.push(frame, Event::UnitMorphed { unit, from });
        }
    }

    /// A hit is about to kill `u`: remember who for its death.
    pub(crate) fn event_killed_by(&mut self, u: Slot, attacker: Slot, player: u8) {
        if self.events.is_some() {
            let killer = self.event_ref(attacker);
            if let Some(log) = self.events.as_deref_mut() {
                let t = &mut log.units[u.index()];
                t.killer = killer;
                t.killer_player = (player < 12).then_some(player);
            }
        }
    }

    /// `u` is about to be removed for `cause`.
    pub(crate) fn event_cause(&mut self, u: Slot, cause: Cause) {
        if let Some(log) = self.events.as_deref_mut() {
            log.units[u.index()].cause = Some(cause);
        }
    }

    /// `u` dies with the unit whose death was just recorded, credited as it is: a transport's
    /// passengers, a Carrier's or Reaver's fighters inside it.
    pub(crate) fn event_dies_with(&mut self, u: Slot) {
        if let Some(log) = self.events.as_deref_mut() {
            let (killer, player) = log.last_killer;
            let t = &mut log.units[u.index()];
            t.killer = killer;
            t.killer_player = player;
        }
    }

    /// `unit_death_cleanup`: the unit is dead or removed.
    pub(crate) fn event_unit_died(&mut self, u: Slot) {
        if self.events.is_some() {
            self.log_unit_died(u);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_unit_died(&mut self, u: Slot) {
        let unit = self.event_ref(u);
        let removal = removal_cause(self, u);
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        if !log.live(u) {
            return;
        }
        let t = core::mem::take(&mut log.units[u.index()]);
        let (killer, killer_player) = (t.killer, t.killer_player);
        log.last_killer = (killer, killer_player);
        if t.canceled {
            return;
        }
        // A cause the code gave decides, then a hit, then what the unit is.
        let killed = !killer.is_none() || killer_player.is_some();
        let cause = t
            .cause
            .unwrap_or(if killed { Cause::Killed } else { removal });
        let event = if is_building(unit.unit_type) {
            Event::BuildingDestroyed {
                unit,
                cause,
                killer,
                killer_player,
            }
        } else {
            Event::UnitDied {
                unit,
                cause,
                killer,
                killer_player,
            }
        };
        log.push(frame, event);
    }

    /// `gas_building_to_geyser`: the geyser under a gas building that is gone takes its id
    /// back, or is announced if the log never saw it (under a building there at its start).
    pub(crate) fn event_geyser_restored(&mut self, u: Slot) {
        if self.events.is_some() {
            self.log_geyser_restored(u);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_geyser_restored(&mut self, u: Slot) {
        let (owner, order) = (self.units[u].player, self.units[u].order.0);
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        let geyser = core::mem::replace(&mut log.geysers[u.index()], NO_UNIT);
        if geyser == NO_UNIT {
            return self.log_unit_created(u);
        }
        log.ids[u.index()] = geyser;
        log.units[u.index()] = Tracked {
            live: true,
            owner,
            order,
            ..Tracked::default()
        };
    }

    /// `builder` started `building` of type `ty`, paid for. A Drone, its own building, is
    /// reported before it becomes one, while its supply still counts.
    pub(crate) fn event_construction(&mut self, builder: Slot, building: Slot, ty: UnitId) {
        if self.events.is_some() {
            self.log_construction(builder, building, ty);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_construction(&mut self, builder: Slot, building: Slot, ty: UnitId) {
        let supply = player_supply(self, self.units[builder].player);
        let by = self.event_ref(builder);
        if GAS_BUILDINGS.contains(&ty.0) {
            self.cover_geyser(building);
        }
        // The only Drone that builds a building other than itself is an Extractor's.
        if builder != building && by.unit_type == DRONE {
            self.event_cause(builder, Cause::Consumed);
        }
        self.claim_created(building, ty);
        self.log_started(building, ty, by, supply);
    }

    /// A gas building takes the geyser's slot: the geyser's id is kept for when it is gone, and
    /// the building gets one of its own.
    fn cover_geyser(&mut self, building: Slot) {
        let (owner, order) = (self.units[building].player, self.units[building].order.0);
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        let i = building.index();
        // The geyser's own creation, if still held back, goes in under its id.
        log.flush_pending();
        log.geysers[i] = if log.units[i].live {
            log.ids[i]
        } else {
            NO_UNIT
        };
        log.ids[i] = log.next_id;
        log.next_id += 1;
        log.units[i] = Tracked {
            live: true,
            owner,
            order,
            ..Tracked::default()
        };
    }

    /// `order_train` began the queue's head as `child`, which the supply counters already hold.
    pub(crate) fn event_production_started(&mut self, producer: Slot, child: Slot) {
        if self.events.is_some() {
            let (ty, player) = (self.units[child].unit_id, self.units[child].player);
            let own = if crate::production::race(ty) == Some(player_race(self, player)) {
                self.counted_supply(child)
            } else {
                0
            };
            let supply = (i32::from(player_supply(self, player)) - own).max(0) as u16;
            if let Some(log) = self.events.as_deref_mut() {
                log.units[producer.index()].stalled = false;
            }
            let by = self.event_ref(producer);
            self.claim_created(child, ty);
            self.log_started(child, ty, by, supply);
        }
    }

    /// A Zerg morph of `unit` into `ty` begins, paid for, before the unit changes type.
    pub(crate) fn event_morph_started(&mut self, unit: Slot, ty: UnitId) {
        if self.events.is_some() {
            let supply = player_supply(self, self.units[unit].player);
            let by = self.event_ref(unit);
            self.log_started(unit, ty, by, supply);
        }
    }

    /// `unit` began as `ty`, made by `by`: a building or a unit started.
    fn log_started(&mut self, unit: Slot, ty: UnitId, by: UnitRef, supply: u16) {
        let tag = self.units.pool.tag_of(unit).raw();
        let made = self.event_ref(unit).as_type(ty.0);
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        if !log.live(unit) {
            return;
        }
        let t = &mut log.units[unit.index()];
        t.making = true;
        t.reverting = false;
        t.stalled = false;
        let event = if is_building(ty.0) {
            Event::BuildingStarted {
                unit: made,
                tag,
                builder: by,
                supply,
            }
        } else {
            Event::UnitStarted {
                unit: made,
                tag,
                producer: by,
                supply,
            }
        };
        log.push(frame, event);
    }

    /// `unit`, being made into `ty`, is canceled: removed, or back to `reverts_to`.
    pub(crate) fn event_canceled(&mut self, unit: Slot, ty: UnitId, reverts_to: Option<UnitId>) {
        if self.events.is_some() {
            self.log_canceled(unit, ty, reverts_to);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_canceled(&mut self, unit: Slot, ty: UnitId, reverts_to: Option<UnitId>) {
        let made = self.event_ref(unit).as_type(ty.0);
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        if !log.live(unit) {
            return;
        }
        let t = &mut log.units[unit.index()];
        if reverts_to.is_some() {
            t.reverting = true;
        } else {
            t.canceled = true;
        }
        let reverts_to = reverts_to.map(|r| r.0);
        let event = if is_building(ty.0) {
            Event::BuildingCanceled {
                unit: made,
                reverts_to,
            }
        } else {
            Event::UnitCanceled {
                unit: made,
                reverts_to,
            }
        };
        log.push(frame, event);
    }
}
