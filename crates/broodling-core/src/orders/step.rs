//! Running a unit's orders each frame (orders spec 1.5, 1.7, 1.9): `step_order` with its gate,
//! the secondary orders, and the reduced order step of hidden units.
//!
//! Every id in either dispatch table has a body; ids in neither do nothing, exactly as in the game.
//! The run is marked inexact for 0xAE Warp In, whose body is not implemented (no issuer of it is
//! known), and for a hidden unit in 0x96 or 0x97, which the hidden step does not implement.

use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::timers::is_disabled;
use crate::unit::status;
use broodling_rules::OrderId;

/// The gated dispatch table's ids (orders spec 1.9, second table). `gated_body` runs for every
/// order, so this is only checked against the other table.
#[cfg(test)]
const fn gated(o: u8) -> bool {
    matches!(
        o,
        0x01..=0x03
            | 0x06
            | 0x07
            | 0x09..=0x0f
            | 0x11..=0x15
            | 0x17
            | 0x19
            | 0x1b..=0x1d
            | 0x20
            | 0x23
            | 0x24
            | 0x2b
            | 0x2e
            | 0x2f
            | 0x31..=0x3e
            | 0x40
            | 0x43
            | 0x45
            | 0x46
            | 0x4a
            | 0x4d
            | 0x4f..=0x57
            | 0x5a
            | 0x5c..=0x61
            | 0x64
            | 0x65
            | 0x67
            | 0x6b
            | 0x6c
            | 0x6f..=0x7a
            | 0x7d..=0x80
            | 0x84..=0x89
            | 0x8b..=0x94
            | 0x98..=0x9a
            | 0x9c..=0xa4
            | 0xa7..=0xad
            | 0xaf
            | 0xb4..=0xb6
            | 0xb8..=0xbb
    )
}

/// The every-frame table's ids (orders spec 1.9, first table).
const fn every_frame(o: u8) -> bool {
    matches!(
        o,
        0x04 | 0x16
            | 0x1a
            | 0x1e
            | 0x1f
            | 0x21
            | 0x22
            | 0x29
            | 0x2a
            | 0x2c
            | 0x2d
            | 0x41
            | 0x42
            | 0x47
            | 0x48
            | 0x4b
            | 0x4c
            | 0x58
            | 0x59
            | 0x5b
            | 0x62
            | 0x63
            | 0x69
            | 0x6a
            | 0x7c
            | 0x82
            | 0x96
            | 0x97
            | 0x9b
            | 0xa5
            | 0xa6
            | 0xb0..=0xb3 | 0xb7
    )
}

/// How `step_order` treats an order before its gate.
pub(crate) mod kind {
    /// Only the gated body, if the order has one.
    pub const GATED: u8 = 0;
    /// An every-frame body, then the gate.
    pub const EVERY_FRAME: u8 = 1;
    /// Die, Protoss Build Self, Nuke Track and Warp In: handled first, with no gate.
    pub const FIRST: u8 = 2;
}

/// [`kind`] per order id.
pub(crate) static ORDER_KIND: [u8; 256] = {
    let mut out = [kind::GATED; 256];
    let mut o = 0;
    while o < 256 {
        if every_frame(o as u8) {
            out[o] = kind::EVERY_FRAME;
        }
        o += 1;
    }
    out[0x00] = kind::FIRST;
    out[0x30] = kind::FIRST;
    out[0x81] = kind::FIRST;
    out[0xae] = kind::FIRST;
    out
};

/// Secondary orders with a body in the active step: the arms of `step_secondary_order`'s match.
pub(crate) const fn secondary_body(o: u8) -> bool {
    matches!(
        o,
        0x25 | 0x26 | 0x3f | 0x44 | 0x4e | 0x66 | 0x6d | 0x6e | 0x83
    )
}

impl Game {
    /// `step_order`.
    #[inline]
    pub(crate) fn step_order(&mut self, unit: Slot) {
        let ui = unit.index();
        let u = &self.units.records[ui];
        let o = u.order.0;
        let k = ORDER_KIND[usize::from(o)];
        if k == kind::FIRST {
            return self.step_order_first(unit);
        }
        if is_disabled(u) {
            return self.ai_focus_disabled(unit);
        }
        if u.status_flags & (status::CAN_MOVE | status::CANNOT_ATTACK) == status::CANNOT_ATTACK {
            self.ai_focus_disabled(unit);
        }
        if k == kind::EVERY_FRAME {
            self.every_frame_body(unit, o);
        }
        let u = &mut self.units.records[ui];
        let read = u.order_wait.0;
        u.order_wait.0 = read.wrapping_sub(1);
        if read == 0 {
            self.run_gated_body(unit);
        }
    }

    /// The orders `step_order` handles before anything else.
    #[inline(never)]
    fn step_order_first(&mut self, unit: Slot) {
        match self.units[unit].order.0 {
            0x00 => self.order_die(unit),
            0x30 => self.order_protoss_build_self(unit),
            0x81 => self.order_nuke_track(unit),
            o => self.mark_inexact(Inexact::Order {
                site: "every frame",
                order: o,
            }),
        }
    }

    /// The gate is open: reload it and run the gated body.
    #[inline(never)]
    pub(crate) fn run_gated_body(&mut self, unit: Slot) {
        let ui = unit.index();
        self.units.records[ui].order_wait.0 = crate::cadence::ORDER_WAIT_AFTER_RUN;
        if self.ai.is_some() {
            self.update_ai_air_focus(unit);
        }
        // The AI's spell target marks last until the unit's next gated step, so one the air
        // focus has just put on the unit itself is cleared too.
        let u = &mut self.units.records[ui];
        u.ai_spell_flags = 0;
        let o = u.order.0;
        if o == 0x03 {
            return self.order_player_guard(unit);
        }
        self.gated_body(unit, o);
    }

    /// An every-frame body.
    #[inline(never)]
    fn every_frame_body(&mut self, unit: Slot, o: u8) {
        match o {
            0x04 => self.order_turret_guard(unit),
            0x16 => self.order_turret_attack(unit),
            0x1e => self.order_scv_build(unit),
            0x1f => self.order_probe_build(unit),
            0x21 => self.order_constructing(unit),
            0x22 => self.order_repair(unit),
            0xb0 => self.order_medic_heal(unit),
            0xb1 => self.order_medic_move(unit),
            0xb2 => self.order_medic_hold_position(unit),
            0xb3 => self.order_medic_heal_to_idle(unit),
            0x1a => self.order_drone_build(unit),
            0x29 => self.order_zerg_birth(unit),
            0x2a => self.order_unit_morph(unit),
            0x2d => self.order_zerg_build_self(unit),
            0x2c => self.order_terran_build_self(unit),
            0x47 => self.order_building_land(unit),
            0x48 => self.order_liftoff(unit),
            0x4b => self.order_research_tech(unit),
            0x4c => self.order_upgrade(unit),
            0x62 => self.order_siege_mode(unit),
            0x63 => self.order_tank_mode(unit),
            0x69 => self.order_archon_warp(unit),
            0x6a => self.order_archon_summon(unit),
            0x7c => self.order_nuke_train(unit),
            0xb7 => self.order_dark_archon_meld(unit),
            0xa5 => self.kill_unit(unit),
            0xa6 => self.order_critter(unit),
            0x58 => self.order_mining_interrupted(unit),
            0x59 => self.order_waiting_interrupted(unit),
            0x41 => self.order_scarab_attack(unit),
            0x42 => self.order_recharge_shields_unit(unit),
            0x5b => self.order_recharge_done(unit),
            0x82 => self.order_init_arbiter(unit),
            0x96 => self.order_reset_collision(unit),
            0x9b => self.order_ctf_cop_move(unit),
            0x97 => self.order_reset_harvest_collision(unit),
            // Only ids in `every_frame` reach here, and each has an arm above.
            _ => {}
        }
    }

    /// A gated body.
    fn gated_body(&mut self, unit: Slot, o: u8) {
        match o {
            0x01 => self.order_stop(unit),
            0x07 => self.order_reaver_stop(unit),
            0x32 | 0x38 | 0x39 => self.order_carrier(unit),
            0x34 => self.order_carrier_stop(unit),
            0x35 | 0x3b => self.order_hangar_attack(unit),
            0x37 => self.order_hangar_move(unit),
            0x3a | 0x3d | 0x3e => self.order_reaver(unit),
            0x40 => self.order_interceptor_attack(unit),
            0x45 => self.order_interceptor_return(unit),
            0x02 => self.order_guard(unit),
            0x03 => self.order_player_guard(unit),
            0x06 | 0x33 => self.order_move(unit),
            0x0a => {
                self.order_attack_unit(unit);
                self.restart_stalled_walk(unit);
            }
            0x0b => self.order_attack_fixed_range(unit),
            0x0e => self.order_attack_move(unit),
            0x12 => self.order_tower_guard(unit),
            0x15 => self.order_stay_in_range(unit),
            0x13 => self.order_tower_attack(unit),
            0x0c | 0x0d => {}
            0x17 => self.order_nothing(unit),
            0x7d => self.order_nuke_launch(unit),
            0x7e => self.order_nuke_paint(unit),
            0x7f => self.order_nuke_unit(unit),
            0x80 => self.order_nuke_ground(unit),
            0x19 => self.order_drone_start_build(unit),
            0x1b => self.order_infest(unit),
            0x1d => self.order_infest_inside(unit),
            0x0f => self.order_being_infested(unit),
            0x86 => self.order_sap_unit(unit),
            0x87 => self.order_sap_location(unit),
            0x46 => self.order_drone_land(unit),
            0x2b => self.order_building_morph(unit),
            0x2e => self.order_build_nydus_exit(unit),
            0x2f => self.order_enter_nydus_canal(unit),
            0x24 => self.order_place_addon(unit),
            // `issue_probe_build_order`: Probe Build at state 2, written raw.
            0x20 => {
                let u = &mut self.units[unit];
                u.order = OrderId(0x1f);
                u.order_state = 2;
                self.order_probe_build(unit);
            }
            0x31 => self.order_follow(unit),
            0x43 => self.order_recharge_shields_area(unit),
            0x4a => self.order_lifting_off(unit),
            0x4d => self.order_larva(unit),
            0x4f | 0x51 => self.order_harvest_move(unit),
            0x52 => self.order_wait_for_gas(unit),
            0x53 => self.order_in_gas_building(unit),
            0x54 | 0x5a => self.order_return_resources(unit),
            0x55 => self.order_move_to_minerals(unit),
            0x56 => self.order_wait_for_minerals(unit),
            0x57 => self.order_mining(unit),
            0x5c => self.order_enter_transport(unit),
            0x5d => self.order_transport_idle(unit),
            0x5e => self.order_load_unit_transport(unit),
            0x5f => self.order_load_unit_bunker(unit),
            0x60 => self.order_load_unit_ai(unit),
            0x61 => self.order_powerup(unit),
            0x64 => self.order_watch_target(unit),
            0x6f => self.order_unload(unit),
            0x70 => self.order_move_unload(unit),
            0x74 => self.order_burrow(unit),
            0x75 => self.order_burrowed(unit),
            0x76 => self.order_unburrow(unit),
            0x14 => self.order_spider_mine(unit),
            0x84 => self.order_place_mine(unit),
            0x8b => self.order_scanner_sweep(unit),
            0x8c => self.order_scanner(unit),
            0x8d => self.order_defensive_matrix(unit),
            0x71 | 0x73 | 0x77 | 0x78 | 0x79 | 0x7a | 0x8e | 0x8f | 0x90 | 0x91 | 0x92 | 0x93
            | 0xb4 | 0xb5 | 0xb9 | 0xba => self.order_cast_spell(unit),
            0x94 => self.order_hallucination(unit),
            0x89 => self.order_recall(unit),
            0xb6 => self.order_mind_control(unit),
            0xb8 => self.order_feedback(unit),
            0x65 => self.order_spread_creep_init(unit),
            0x67 => self.order_spread_creep_stop(unit),
            0x85 => self.order_right_click(unit),
            0xa4 => self.order_init_pylon_power(unit),
            0x6b => self.order_hold_position(unit),
            0x98 => self.order_patrol(unit),
            0xaf => self.order_medic_idle(unit),
            0xa1 => self.order_rescuable_idle(unit),
            0xa2 => self.order_neutral_idle(unit),
            0xbb => self.order_junk_yard_dog(unit),
            0xa7 => self.order_trap(unit),
            0xaa => self.order_hide_trap(unit),
            0xab => self.order_reveal_trap(unit),
            0xa8 => self.order_open_door(unit),
            0xa9 => self.order_close_door(unit),
            0xac => self.order_enable_doodad(unit),
            0xad => self.order_disable_doodad(unit),
            0x11 => self.order_flag_dropped(unit),
            0x99 => self.order_ctf_cop_init(unit),
            0x9a => self.order_ctf_cop_idle(unit),
            0x9c => self.order_computer_ai(unit),
            0x9d => self.order_ai_attack_move(unit),
            0x9e => self.order_ai_harass_move(unit),
            0x9f => self.order_ai_patrol(unit),
            0xa0 => self.order_ai_guard(unit),
            0xa3 => self.order_ai_return(unit),
            0x6c | 0x88 => {
                if self.units[unit].order_state == 0 {
                    self.stop_moving_and_reset_target_waypoint(unit);
                    self.units[unit].order_state = 1;
                }
                self.order_nothing(unit);
            }
            0x09 | 0x1c | 0x23 | 0x36 | 0x3c | 0x50 | 0x72 => self.order_obscured_target(unit),
            // Every id in `gated` has an arm above; the rest do nothing here.
            _ => {}
        }
    }

    /// The secondary order, after the main order, every frame (orders spec 1.5).
    #[inline(always)]
    pub(crate) fn step_secondary_order(&mut self, unit: Slot) {
        let u = &self.units.records[unit.index()];
        let o = u.secondary_order.0;
        if o == 0x17 {
            return;
        }
        if o == 0x95 {
            return self.order_hallucinated(unit);
        }
        if !secondary_body(o) || is_disabled(u) {
            return;
        }
        self.run_secondary_order(unit, o);
    }

    #[inline(never)]
    fn run_secondary_order(&mut self, unit: Slot, o: u8) {
        match o {
            0x4e => self.order_spawning_larva(unit),
            0x66 => self.order_spread_creep(unit),
            0x26 => self.order_train(unit),
            0x25 => self.order_build_addon(unit),
            // `order_cloak` and `order_decloak` (vision.md 1.9).
            0x6d => self.add_invisibility_effect(unit),
            0x6e => self.set_secondary_order(unit, crate::orders::id::NOTHING),
            0x3f => self.order_train_fighter(unit),
            0x83 => self.order_cloaking_nearby_units(unit),
            0x44 => self.order_shield_battery(unit),
            _ => {}
        }
    }

    /// `ai_focus_disabled`: at an order timer of 0 it reloads to 15, and a locked
    /// down, maelstrommed or webbed unit threatens the units with AI near it (stasis is not one
    /// of the three). Only units with AI react, so a game without AI data skips the search.
    fn ai_focus_disabled(&mut self, unit: Slot) {
        let u = &mut self.units[unit];
        if u.order_timer.0 != 0 {
            return;
        }
        u.order_timer.0 = 15;
        let held = u.effects.lockdown != 0
            || u.effects.maelstrom != 0
            || u.status_flags & status::CANNOT_ATTACK != 0;
        if self.ai.is_none() || !held {
            return;
        }
        self.ai_focus_nearby(unit, 0x280, false);
    }

    /// `step_hidden_unit_frame` (orders spec 1.7).
    pub(crate) fn step_hidden_unit_frame(&mut self, unit: Slot) {
        // The hidden step does not keep the dormant flag; the unit is awake when it is shown.
        self.wake_unit(unit);
        let sub = self.units[unit].subunit;
        if sub.is_some() && !crate::collision::is_subunit_type(self.units[unit].unit_id) {
            let saved = self.context.unit;
            self.context.unit = sub;
            self.step_hidden_unit_frame(sub);
            self.context.unit = saved;
        }
        if self.units[unit].movement_state != crate::movement::state::HIDDEN {
            self.step_unit_movement(unit);
        }
        self.step_unit_timers(unit);
        match self.units[unit].order.0 {
            0x00 => self.order_die(unit),
            0x03 | 0x04 | 0x16 | 0x5c => {
                let to = if self.units[unit].status_flags & status::IN_BUNKER != 0 {
                    OrderId(0x05)
                } else {
                    OrderId(0x17)
                };
                self.issue_immediate_order_without_target(unit, to);
            }
            0x53 => self.order_in_gas_building(unit),
            0x7d => self.order_nuke_launch(unit),
            0x61 => self.order_powerup(unit),
            0x11 => self.order_flag_dropped(unit),
            0x1d => self.order_infest_inside(unit),
            o @ (0x96 | 0x97) => {
                self.mark_inexact(Inexact::Order {
                    site: "hidden",
                    order: o,
                });
            }
            0x17 | 0x18 | 0xa2 | 0xaf | 0xb0 => {}
            o => {
                let u = &mut self.units[unit];
                let read = u.order_wait.0;
                u.order_wait.0 = read.wrapping_sub(1);
                if read == 0 {
                    u.order_wait.0 = crate::cadence::ORDER_WAIT_AFTER_RUN;
                    if o == 0x05 {
                        self.order_bunker_guard(unit);
                    } else if o == 0xa1 {
                        self.order_rescuable_idle(unit);
                    } else if o == 0x9c {
                        // `unit_issue_bunker_guard_order_if_in_bunker`: Bunker
                        // Guard's work, the order left as it is.
                        if self.units[unit].status_flags & status::IN_BUNKER != 0 {
                            self.order_bunker_guard(unit);
                        }
                    } else if o == 0x60 {
                        self.order_load_unit_ai(unit);
                    }
                }
            }
        }
        match self.units[unit].secondary_order.0 {
            0x3f => self.order_train_fighter(unit),
            // `order_cloak` and `order_decloak`, with no disabled test here.
            0x6d => self.add_invisibility_effect(unit),
            0x6e => self.set_secondary_order(unit, crate::orders::id::NOTHING),
            _ => {}
        }
        self.step_unit_sprite(unit);
    }

    /// `flingy_step_sprite_and_clear_if_empty`: one iscript step of the unit's
    /// sprite; a sprite left with no images is dropped.
    #[inline]
    pub(crate) fn step_unit_sprite(&mut self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_none() {
            return;
        }
        if self.step_sprite(sprite) != crate::sprite::SpriteStep::Alive {
            self.units[unit].flingy.sprite = Slot::NONE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_kinds_follow_the_tables() {
        for o in 0..=0xffu8 {
            let k = ORDER_KIND[usize::from(o)];
            if matches!(o, 0x00 | 0x30 | 0x81 | 0xae) {
                assert_eq!(k, kind::FIRST, "order {o:#x}");
            } else {
                assert_eq!(k == kind::EVERY_FRAME, every_frame(o), "order {o:#x}");
            }
        }
    }

    #[test]
    fn the_tables_are_disjoint() {
        for o in 0..=0xffu8 {
            assert!(!(gated(o) && every_frame(o)), "order {o:#x} in both tables");
        }
    }

    #[test]
    fn ids_in_neither_table_include_the_spec_list() {
        for o in [
            0x05u8, 0x08, 0x10, 0x18, 0x25, 0x26, 0x27, 0x28, 0x3f, 0x44, 0x4e, 0x66, 0x68, 0x6d,
            0x6e, 0x83, 0x8a, 0x95, 0xbc,
        ] {
            assert!(!gated(o) && !every_frame(o), "order {o:#x}");
        }
    }
}
