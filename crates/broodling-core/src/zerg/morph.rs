//! Unit morphs (`production.md` 1.4, `commands.md` 4.8): the Unit Morph command, order 0x2A
//! turning a Larva, Hydralisk or Mutalisk into its egg and the egg into the new type, and Zerg
//! Birth (0x29) completing it.

use crate::events::{Action, Phase, Refusal};
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::production::NO_UNIT;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::lo::LoKind;
use broodling_rules::special_ability;
use broodling_rules::{OrderId, UnitId};

const UNIT_MORPH: OrderId = OrderId(0x2a);
const ZERG_BIRTH: OrderId = OrderId(0x29);

const LARVA: u16 = 0x23;
const EGG: u16 = 0x24;
const HYDRALISK: u16 = 0x26;
const MUTALISK: u16 = 0x2b;
const COCOON: u16 = 0x3b;
const LURKER_EGG: u16 = 0x61;
const LURKER: u16 = 0x67;
const ZERGLING: u16 = 0x25;
const SCOURGE: u16 = 0x2f;
/// Tech 0x20, Lurker Aspect: the Hydralisk's morph test.
const LURKER_ASPECT: u8 = 0x20;
/// The order signal iscript's `sigorder 4` sets when a hatch animation ends.
const HATCHED: u8 = 4;
/// units.dat "unknown 0" byte of the types that are born 7 pixels higher (the Drone).
const LOW_HOVER_CLASS: u8 = 0xc1;

/// The egg a type morphs through, for the three types that can morph.
const fn egg_of(id: u16) -> Option<u16> {
    match id {
        LARVA => Some(EGG),
        HYDRALISK => Some(LURKER_EGG),
        MUTALISK => Some(COCOON),
        _ => None,
    }
}

impl Game {
    /// Unit Morph (0x23, `recv_unit_morph`): every selected unit passing its check
    /// that is not already morphing reserves the type (spending its cost) and starts 0x2A.
    pub(crate) fn command_unit_morph(&mut self, player: u8, t: UnitId) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            let ok = match self.units[unit].unit_id.0 {
                HYDRALISK if t.0 == LURKER => {
                    self.check_tech_use_requirements(LURKER_ASPECT, player, unit)
                }
                LARVA | MUTALISK => self.check_unit_requirements(t, player, unit),
                _ => continue,
            };
            let morph = Action::Morph(t.0);
            if !ok {
                self.event_declined(unit, player, morph, None, Phase::Command);
                continue;
            }
            if self.units[unit].order == UNIT_MORPH {
                continue;
            }
            if !self.prepare_build_unit(unit, t) {
                self.event_unqueued(unit, morph, t);
                continue;
            }
            self.event_production_queued(unit, t);
            self.issue_immediate_order_without_target(unit, UNIT_MORPH);
        }
    }

    /// Whether `unit` is a completed Larva, Hydralisk or Mutalisk that has reserved a morph, and
    /// so paid for it, whose Unit Morph order has not started: the order is current in state 0,
    /// or waits in the order queue. Until that order's first run makes the unit an egg, any
    /// order that takes its place loses the morph and what it cost. The order is what tells
    /// this apart from a unit left holding the build queue entry of a morph it already lost.
    ///
    /// ShieldBattery's `has_paid_unstarted_morph` (`game_thread.rs`), which takes a current
    /// slot past the queue's five as nothing paid and, with Unit Morph current, never looks at
    /// the order queue.
    pub(crate) fn has_paid_unstarted_morph(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        if egg_of(u.unit_id.0).is_none() || u.status_flags & status::COMPLETED == 0 {
            return false;
        }
        let paid = u
            .build_queue
            .get(usize::from(u.current_build_slot))
            .is_some_and(|&t| t != NO_UNIT);
        if !paid {
            return false;
        }
        if u.order == UNIT_MORPH {
            return u.order_state == 0;
        }
        self.order_queue(unit).any(|o| o.order == UNIT_MORPH)
    }

    /// The type in the current build queue slot (`unit_current_build_queue_id`).
    fn queued_type(&self, unit: Slot) -> UnitId {
        let u = &self.units[unit];
        UnitId(u.build_queue[usize::from(u.current_build_slot) % 5])
    }

    /// Unit Morph (0x2A, `order_unit_morph`), every frame.
    pub(crate) fn order_unit_morph(&mut self, unit: Slot) {
        match self.units[unit].order_state {
            0 => self.start_unit_morph(unit),
            1 => {
                let step = self.build_time_step();
                let u = &mut self.units[unit];
                if u.remaining_build_time != 0 {
                    u.remaining_build_time = u.remaining_build_time.saturating_sub(step);
                    return;
                }
                self.unit_set_animation(unit, Animation::SpecialState1, true);
                self.units[unit].order_state = 2;
            }
            2 => self.hatch_unit_morph(unit),
            _ => {}
        }
    }

    /// State 0: the supply test, then the unit leaves the completed counts and becomes its egg.
    fn start_unit_morph(&mut self, unit: Slot) {
        let Some(egg) = egg_of(self.units[unit].unit_id.0) else {
            return;
        };
        let t = self.queued_type(unit);
        if !self.check_unit_supply(self.units[unit].player, t) {
            self.event_refused(
                unit,
                Action::Morph(t.0),
                None,
                Phase::Order,
                Refusal::Supply,
            );
            self.clear_build_queue(unit);
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
            self.issue_immediate_order_without_target(unit, idle);
            return;
        }
        self.event_morph_started(unit, t);
        self.count_completed(unit, -1, false);
        self.units[unit].status_flags &= !status::COMPLETED;
        self.transform_unit(unit, UnitId(egg));
        // `unit_set_buttons_if_allowed(unit, unit_id(unit))`.
        self.set_buttons(unit, egg);
        let build_time = self.unit_build_time(t.index());
        let u = &mut self.units[unit];
        u.remaining_build_time = build_time;
        u.order_state = 1;
    }

    /// State 2: on the hatch signal the egg becomes the queued type, which is completed at once
    /// if it has no construction image, else shows its birth image and goes to Zerg Birth.
    fn hatch_unit_morph(&mut self, unit: Slot) {
        let u = &mut self.units[unit];
        if u.flingy.order_signal & HATCHED == 0 {
            return;
        }
        u.flingy.order_signal &= !HATCHED;
        let old = u.unit_id.0;
        let t = self.queued_type(unit);
        self.transform_unit(unit, t);
        // A Drone or Overlord takes its AI as it hatches; the rest at their birth.
        if matches!(t.0, 0x29 | 0x2a) {
            self.add_ai_to_trained_unit(unit, unit);
        }
        let u = &mut self.units[unit];
        u.build_queue[usize::from(u.current_build_slot) % 5] = NO_UNIT;
        if units::CONSTRUCTION_IMAGE[t.index()] == 0 {
            self.complete_unit_without_placement(unit);
            if old == EGG {
                let hatchery = self.units[unit].connected;
                self.apply_rally(hatchery, unit);
            }
            return;
        }
        self.switch_construction_image(unit, true);
        self.unit_set_animation(unit, Animation::SpecialState1, true);
        self.issue_immediate_order_without_target(unit, ZERG_BIRTH);
    }

    /// Zerg Birth (0x29, `order_zerg_birth`), every frame: on the hatch signal the
    /// unit takes its own image, completes, steps off the egg's spot and takes the hatchery's
    /// rally.
    pub(crate) fn order_zerg_birth(&mut self, unit: Slot) {
        let u = &mut self.units[unit];
        if u.flingy.order_signal & HATCHED == 0 {
            return;
        }
        u.flingy.order_signal &= !HATCHED;
        let id = u.unit_id;
        let previous = u.previous_unit_id;
        let two =
            units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::TWO_UNITS_IN_ONE_EGG != 0;
        let second = if two {
            self.create_second_egg_unit(unit)
        } else {
            None
        };
        if let Some(s) = second {
            self.add_ai_to_trained_unit(unit, s);
        }
        if !matches!(id.0, 0x29 | 0x2a) {
            self.add_ai_to_trained_unit(unit, unit);
        }
        self.switch_construction_image(unit, false);
        self.complete_unit_without_placement(unit);
        let pos = self.unit_pos(unit);
        let mut y = pos.y;
        if !two && previous != COCOON {
            y = y.wrapping_add(if units::UNKNOWN_0[id.index()] == LOW_HOVER_CLASS {
                -7
            } else if self.units[unit].status_flags & status::FLYING != 0 {
                -42
            } else {
                0
            });
        }
        let to = self.clamp_type_position(id, Point::new(pos.x, y));
        if to != pos {
            self.move_unit(unit, to);
        }
        if previous != COCOON && previous != LURKER_EGG {
            let hatchery = self.units[unit].connected;
            self.apply_rally(hatchery, unit);
            if let Some(s) = second {
                self.apply_rally(hatchery, s);
            }
        }
        self.begin_next_clearing(unit);
    }

    /// `create_second_egg_unit` (named `clamp_unit_position_to_collision_extents`):
    /// the egg steps to its birth image's landing-dust offset 0 and its twin is created at
    /// offset 1, both clamped into the map, then the twin is completed.
    fn create_second_egg_unit(&mut self, unit: Slot) -> Option<Slot> {
        let id = self.units[unit].unit_id;
        let sprite = self.units[unit].flingy.sprite;
        let main = self.sprites[sprite].main_image.get()?;
        let dust = LoKind::LandingDust as u8;
        let a = self.overlay_offset(main, dust, 0)?;
        let b = self.overlay_offset(main, dust, 1)?;
        let pos = self.unit_pos(unit);
        let at = |o: (i8, i8)| {
            Point::new(
                pos.x.wrapping_add(i16::from(o.0)),
                pos.y.wrapping_add(i16::from(o.1)),
            )
        };
        let first = self.clamp_type_position(id, at(a));
        let twin = self.clamp_type_position(id, at(b));
        self.move_unit(unit, first);
        let player = self.units[unit].player;
        let second = self.create_unit(id, twin.x, twin.y, player)?;
        self.event_created_by(second, unit);
        let direction = match id.0 {
            ZERGLING => 0x90,
            SCOURGE => 0x10,
            _ => 0,
        };
        self.set_unit_direction(second, direction);
        self.complete_unit_without_placement(second);
        self.copy_status_effects(second, unit);
        Some(second)
    }

    /// `copy_and_reapply_unit_status_effects(dst, src)`: the status block
    /// (`copy_unit_status_effects`: death timer, every status timer, the status
    /// cycle, parasites, blind, acid spores, the bullet spread index and irradiate's credit) is
    /// copied, then each active effect is reapplied (`unit_reapply_status_effects`) and the
    /// speed updated, which is all stim needs.
    fn copy_status_effects(&mut self, dst: Slot, src: Slot) {
        let s = &self.units[src];
        let (death, effects, stim, ensnare) =
            (s.death_timer, s.effects, s.stim_timer, s.ensnare_timer);
        let (parasites, blind, spread) = (s.parasites, s.blind, s.spread_index);
        let d = &mut self.units[dst];
        let healed = d.effects.being_healed;
        d.death_timer = death;
        d.effects = effects;
        d.effects.being_healed = healed;
        d.stim_timer = stim;
        d.ensnare_timer = ensnare;
        d.parasites = parasites;
        d.blind = blind;
        d.spread_index = spread;
        self.reapply_status_effects(dst);
        self.update_unit_speed(dst);
    }
}
