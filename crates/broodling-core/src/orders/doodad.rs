//! The doodads' orders (`map-settings.md` 4): Disable Doodad (0xAD) and Enable Doodad (0xAC),
//! which Set Doodad State issues to any unit, and the doors' Open Door (0xA8) and Close Door
//! (0xA9) they lead to. A door's state is only its collision, sprite elevation and flag 0x400:
//! no tile, region or pathing changes, and pathing ignores doors in every state.

use crate::flingy::Target;
use crate::game::Game;
use crate::list::Slot;
use crate::timers::is_disabled;
use crate::unit::{NOT_COMPUTED, status};
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;

const OPEN_DOOR: OrderId = OrderId(0xa8);
const CLOSE_DOOR: OrderId = OrderId(0xa9);
const ENABLE_DOODAD: OrderId = OrderId(0xac);
const DISABLE_DOODAD: OrderId = OrderId(0xad);
/// Set Doodad State's modifiers: enable, disable, toggle (0 toggles too).
const ENABLE: u8 = 4;
const DISABLE: u8 = 5;
const TOGGLE: u8 = 6;

/// The four doors (`unit_is_map_door`).
const fn is_door(id: u16) -> bool {
    matches!(id, 0xcd..=0xd0)
}

/// The doodads whose sprite drops to elevation 1 while disabled: Floor Missile Trap, the doors
/// and Floor Gun Trap.
const fn lowers_when_disabled(id: u16) -> bool {
    matches!(id, 0xcb | 0xcd..=0xd1)
}

impl Game {
    /// Set Doodad State on its unit: Enable (4) on a disabled unit clears 0x400
    /// and issues Enable Doodad (`unit_clear_disabling_effects`); Disable (5) on one that is
    /// not issues Disable Doodad; Toggle (6, and 0) does whichever applies
    /// (`unit_update_disabled_order`). Any unit takes it, door or not; a lockdown, stasis or
    /// maelstrom counts as disabled. Other modifiers do nothing.
    pub(crate) fn set_doodad_state(&mut self, unit: Slot, modifier: u8) {
        let disabled = is_disabled(&self.units[unit]);
        match (modifier, disabled) {
            (ENABLE | TOGGLE | 0, true) => {
                self.wake_unit(unit);
                self.units[unit].status_flags &= !status::DISABLED;
                self.issue_immediate_order_without_target(unit, ENABLE_DOODAD);
            }
            (DISABLE | TOGGLE | 0, false) => {
                self.issue_immediate_order_without_target(unit, DISABLE_DOODAD);
            }
            _ => {}
        }
    }

    /// Disable Doodad (`order_disable_doodad`), gated. A disabled unit just goes
    /// on; one that cannot be interrupted (0x2000) waits. Otherwise the Disable animation, the
    /// low elevation for the doodads that drop, then a door opens (Open Door before its queue,
    /// the sound local) and any other unit is cloaked and disabled at once, its detection to be
    /// recomputed.
    pub(super) fn order_disable_doodad(&mut self, unit: Slot) {
        if is_disabled(&self.units[unit]) {
            return self.doodad_done(unit);
        }
        if self.units[unit].status_flags & status::NO_BREAK != 0 {
            return;
        }
        self.unit_set_animation(unit, Animation::Disable, true);
        let id = self.units[unit].unit_id.0;
        if lowers_when_disabled(id) {
            self.set_sprite_elevation(self.units[unit].flingy.sprite, 1);
        }
        if is_door(id) {
            self.prepend_order(unit, OPEN_DOOR, Target::default());
            return self.begin_next_clearing(unit);
        }
        self.units.wake_mover(unit);
        let u = &mut self.units[unit];
        u.status_flags |= status::INVISIBILITY | status::DISABLED;
        u.detection_status = NOT_COMPUTED;
        u.secondary_order_wait = 0;
        self.doodad_done(unit);
    }

    /// Enable Doodad (`order_enable_doodad`), gated: as Disable Doodad with the
    /// Enable animation and the type's own elevation, a door closing (Close Door). Nothing else
    /// is undone: a cloaked unit that is not a trap stays cloaked.
    pub(super) fn order_enable_doodad(&mut self, unit: Slot) {
        if is_disabled(&self.units[unit]) {
            return self.doodad_done(unit);
        }
        if self.units[unit].status_flags & status::NO_BREAK != 0 {
            return;
        }
        self.unit_set_animation(unit, Animation::Enable, true);
        let id = self.units[unit].unit_id;
        if lowers_when_disabled(id.0) {
            let elevation = units::ELEVATION_LEVEL[id.index()];
            self.set_sprite_elevation(self.units[unit].flingy.sprite, elevation);
        }
        if is_door(id.0) {
            self.prepend_order(unit, CLOSE_DOOR, Target::default());
            return self.begin_next_clearing(unit);
        }
        self.doodad_done(unit);
    }

    /// Open Door (`order_open_door`), gated: on the Disable animation's signal
    /// bit 1, cleared, the door passes through units, drops to elevation 1, gets its idle order
    /// and flag 0x400, and goes on. Then it requests the computer AI's target-ignore reset
    /// (`request_ai_target_ignore_reset`, `computer-ai.md` 4.4), whatever the door's
    /// owner; only `step_ai_frame` reads the flag, so it is kept only with AI state.
    pub(super) fn order_open_door(&mut self, unit: Slot) {
        if !self.take_signal(unit, 1) {
            return;
        }
        self.units[unit].status_flags |= status::NO_COLLIDE;
        self.set_sprite_elevation(self.units[unit].flingy.sprite, 1);
        self.issue_idle(unit);
        self.units[unit].status_flags |= status::DISABLED;
        self.begin_next_clearing(unit);
        if let Some(ai) = self.ai.as_deref_mut() {
            ai.counters.ignore_request = 1;
        }
    }

    /// Close Door (`order_close_door`), gated: on the Enable animation's signal,
    /// the door collides again at its type's elevation, gets its idle order, goes on, and the
    /// units it now overlaps are marked to be pushed out.
    pub(super) fn order_close_door(&mut self, unit: Slot) {
        if !self.take_signal(unit, 1) {
            return;
        }
        self.units[unit].status_flags &= !status::NO_COLLIDE;
        let elevation = units::ELEVATION_LEVEL[self.units[unit].unit_id.index()];
        self.set_sprite_elevation(self.units[unit].flingy.sprite, elevation);
        self.issue_idle(unit);
        self.begin_next_clearing(unit);
        self.mark_overlapping_units(unit);
    }

    /// The type's idle order, at once.
    fn issue_idle(&mut self, unit: Slot) {
        let idle = units::RETURN_TO_IDLE[self.units[unit].unit_id.index()];
        self.issue_immediate_order_without_target(unit, OrderId(idle));
    }

    /// The doodad orders' end: an empty queue gets the idle order, then the next order begins.
    fn doodad_done(&mut self, unit: Slot) {
        if self.units[unit].order_queue.is_empty() {
            self.issue_idle(unit);
        }
        self.begin_next_clearing(unit);
    }
}
