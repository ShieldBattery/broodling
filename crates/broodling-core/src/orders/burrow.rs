//! Burrowing (`unit-modes.md` 1.9 to 1.11; `commands.md` 4.7): the Burrow and Unburrow
//! commands, `begin_unburrow`, and the orders Burrow (0x74), Burrowed (0x75) and Unburrow (0x76).

use crate::flingy::{Target, flags as fl};
use crate::game::Game;
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::orders::id as order;
use crate::sprite::{image_flags, sprite_flags};
use crate::unit::{NOT_COMPUTED, status};
use broodling_rules::generated::{flingy, units};
use broodling_rules::iscript::Animation;
use broodling_rules::{OrderId, SpriteId};

const BURROW: OrderId = OrderId(0x74);
const BURROWED: OrderId = OrderId(0x75);
const UNBURROW: OrderId = OrderId(0x76);
const BURROWING_TECH: u8 = 0x0b;
const LURKER: u16 = 0x67;
const HYDRALISK: u16 = 0x26;
const UNIT_MORPH: OrderId = OrderId(0x2a);
/// units.dat special ability flag: the type can burrow.
const BURROWABLE: u32 = 0x10_0000;

impl Game {
    /// Burrow (0x2c): every burrowable selected unit with Burrowing that is not
    /// burrowed or burrowing gets 0x74, queued when asked.
    pub(crate) fn command_burrow(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            let u = &self.units[unit];
            if units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & BURROWABLE == 0
                || u.status_flags & status::BURROWED != 0
                || u.order == BURROW
            {
                continue;
            }
            if self.check_tech_use_requirements(BURROWING_TECH, player, unit) {
                self.issue_or_queue_without_target(unit, BURROW, queued);
            }
        }
    }

    /// Unburrow (0x2d): `begin_unburrow` on every burrowable selected unit with
    /// Burrowing; the queue flag is ignored.
    pub(crate) fn command_unburrow(&mut self, player: u8) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            let id = self.units[unit].unit_id;
            if units::SPECIAL_ABILITY_FLAGS[id.index()] & BURROWABLE != 0
                && self.check_tech_use_requirements(BURROWING_TECH, player, unit)
            {
                self.begin_unburrow(unit);
            }
        }
    }

    /// `begin_unburrow`: only a unit burrowing or burrowed, or a Lurker. The
    /// activation comes from the clearing call, with the interruptible tail already trimmed.
    pub(crate) fn begin_unburrow(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let lurker = u.unit_id.0 == LURKER;
        if !(matches!(u.order, BURROW | BURROWED) || lurker) {
            return;
        }
        if lurker {
            self.units[unit].status_flags |= status::ORDER_NOT_INTERRUPTIBLE;
        }
        self.issue_immediate_order_without_target(unit, UNBURROW);
        self.begin_next_clearing(unit);
    }

    /// 0x74 Burrow (`order_burrow`), gated: stop, turn to the burrow direction, play Burrow and
    /// on its signal go under.
    pub(super) fn order_burrow(&mut self, unit: Slot) {
        loop {
            match self.units[unit].order_state {
                0 => {
                    self.stop_moving(unit);
                    self.units[unit].order_state = 1;
                }
                1 => {
                    let f = &self.units[unit].flingy;
                    if f.flags & fl::MOVING != 0 {
                        if f.next_speed == 0 {
                            self.stop_movement_for_pathing(unit);
                        }
                        return;
                    }
                    self.unit_set_animation(unit, Animation::WalkingToIdle, true);
                    let d = match self.units[unit].unit_id.0 {
                        0x2e | 0x3a => 0x0b,
                        0x29 => 0x0d,
                        _ => 0x0c,
                    };
                    self.face_toward_direction32(unit, d);
                    self.units[unit].order_state = 2;
                }
                2 => {
                    if !self.aligned(unit) {
                        return;
                    }
                    self.unit_set_animation(unit, Animation::Burrow, true);
                    self.units[unit].order_state = 3;
                }
                _ => {
                    let f = &mut self.units[unit].flingy;
                    if f.order_signal & 4 == 0 {
                        return;
                    }
                    f.order_signal &= !4;
                    return self.go_under(unit);
                }
            }
        }
    }

    /// The list Burrow runs on its signal (`unit-modes.md` 1.9).
    fn go_under(&mut self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.hide_uncloakable_images(sprite);
            self.set_burrow_image_flag(sprite);
        }
        self.units[unit].status_flags |= status::NO_COLLIDE;
        self.reset_unit_movement(unit);
        self.units[unit].status_flags |= status::BURROWED | status::PASSIVELY_CLOAKED;
        if sprite.is_some() {
            let lurker = self.units[unit].unit_id.0 == LURKER;
            let s = &mut self.sprites[sprite];
            s.flags |= sprite_flags::BURROWED;
            s.id = SpriteId(if lurker { 0x1f8 } else { 0x12c });
            self.set_sprite_elevation(sprite, 1);
        }
        self.set_secondary_order(unit, order::CLOAK);
        self.units[unit].detection_status = NOT_COMPUTED;
        self.hide_status_overlays_for_burrow(unit);
        self.issue_immediate_order_without_target(unit, BURROWED);
        self.begin_next_clearing(unit);
    }

    /// `unit_hide_status_overlays_for_burrow`: a matrix absorbs its own remainder,
    /// which takes its images away, and then gets its absorb and timer back; one irradiate,
    /// ensnare and plague overlay each is removed. `unit_reapply_status_effects` puts them back
    /// at the unburrow.
    fn hide_status_overlays_for_burrow(&mut self, unit: Slot) {
        let e = self.units[unit].effects;
        if e.matrix_absorb != 0 {
            self.damage_defensive_matrix(unit, u32::from(e.matrix_absorb));
            let now = &mut self.units[unit].effects;
            now.matrix_absorb = e.matrix_absorb;
            now.matrix = e.matrix;
        }
        if self.units[unit].effects.irradiate != 0 {
            self.remove_unit_or_subunit_overlay(unit, 0x17c, 0x17e);
        }
        if self.units[unit].ensnare_timer != 0 {
            self.remove_unit_or_subunit_overlay(unit, 0x180, 0x182);
        }
        if self.units[unit].effects.plague != 0 {
            self.remove_unit_or_subunit_overlay(unit, 0x184, 0x186);
        }
    }

    /// 0x75 Burrowed (`order_burrowed`), gated. A unit other than a Lurker waits,
    /// unless it is a Hydralisk told to morph; one with AI retargets now and then.
    pub(super) fn order_burrowed(&mut self, unit: Slot) {
        let id = self.units[unit].unit_id.0;
        if id == LURKER {
            return self.begin_next_clearing(unit);
        }
        let head = self.order_queue(unit).next().map(|o| o.order);
        if id != HYDRALISK || head != Some(UNIT_MORPH) {
            self.ai_burrowed_turn(unit);
        } else {
            // Unburrow replaces the interruptible Morph (flag 0x1000 keeps it from starting),
            // the Morph goes back in behind it, and the clearing call starts the Unburrow.
            self.issue_immediate_order_without_target(unit, UNBURROW);
            let after = self.units[unit].order_queue.head();
            let morph = crate::orders::QueuedOrder {
                order: UNIT_MORPH,
                fow: NO_FOW,
                target: Target::default(),
            };
            self.append_order_after(unit, morph, after);
            self.begin_next_clearing(unit);
        }
    }

    /// 0x76 Unburrow, gated.
    pub(super) fn order_unburrow(&mut self, unit: Slot) {
        loop {
            match self.units[unit].order_state {
                0 => {
                    let sprite = self.units[unit].flingy.sprite;
                    let elevation = units::ELEVATION_LEVEL[self.units[unit].unit_id.index()];
                    if sprite.is_some() {
                        self.set_sprite_elevation(sprite, elevation);
                    }
                    self.units[unit].status_flags &= !status::NO_COLLIDE;
                    self.mark_overlapping_units(unit);
                    if sprite.is_some() {
                        self.sprites[sprite].flags &= !sprite_flags::BURROWED;
                    }
                    self.set_secondary_order(unit, order::NOTHING);
                    self.unit_set_animation(unit, Animation::UnBurrow, true);
                    self.units[unit].order_state = 1;
                    return;
                }
                1 => {
                    let u = &mut self.units[unit];
                    u.detection_status = NOT_COMPUTED;
                    u.secondary_order_wait = 0;
                    u.order_state = 2;
                }
                2 => {
                    let f = &mut self.units[unit].flingy;
                    if f.order_signal & 4 == 0 {
                        return;
                    }
                    f.order_signal &= !4;
                    self.reset_unit_movement(unit);
                    self.units[unit].status_flags &=
                        !(status::BURROWED | status::PASSIVELY_CLOAKED);
                    let fid = units::FLINGY[self.units[unit].unit_id.index()];
                    let sprite = self.units[unit].flingy.sprite;
                    if sprite.is_some() {
                        self.sprites[sprite].id =
                            broodling_rules::SpriteId(flingy::SPRITE[usize::from(fid)]);
                    }
                    self.reapply_status_effects(unit);
                    if sprite.is_some() {
                        self.clear_burrow_image_flag(sprite);
                        let facing = self.units[unit].flingy.facing;
                        self.sprite_set_facing_direction(sprite, facing);
                    }
                    self.units[unit].order_state = 3;
                    return;
                }
                _ => {
                    if self.units[unit].order_queue.is_empty() {
                        let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
                        self.append_queued_order(unit, idle, Target::default(), NO_FOW);
                    }
                    return self.begin_next_clearing(unit);
                }
            }
        }
    }

    /// `clear_burrow_image_flag`: image flag 0x40 off the first image with an id in
    /// 0x188..=0x194, else in 0x3be..=0x3bf.
    fn clear_burrow_image_flag(&mut self, sprite: Slot) {
        let in_range = |g: &Game, lo: u16, hi: u16| {
            g.sprite_images(sprite)
                .find(|&i| (lo..=hi).contains(&g.images[i].id.0))
        };
        let Some(i) = in_range(self, 0x188, 0x194).or_else(|| in_range(self, 0x3be, 0x3bf)) else {
            return;
        };
        self.images[i].flags &= !image_flags::HIDDEN;
    }
}
