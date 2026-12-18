//! A Terran building lifting off (`construction.md` 1.7.1): the Lift Off command, 0x48 and
//! 0x4A, with the shadow freeze and the lift-off dust.

use crate::events::{Action, Phase, Refusal, point};
use crate::flingy::Target;
use crate::game::{Game, Inexact};
use crate::geom::{Point, xy_direction};
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::sprite::{draw, image_flags};
use crate::unit::status;
use broodling_rules::generated::{images, units};
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;
use broodling_rules::{OrderId, SpriteId};

pub(super) const LIFTOFF: OrderId = OrderId(0x48);
const LIFTING_OFF: OrderId = OrderId(0x4a);
/// The height a lifted building's shadow sits below it.
const LIFT_HEIGHT: i16 = 0x2a;
/// The first dust sprite; entry `i` of a pass creates `DUST + (i - first)`.
const DUST: u16 = 0x143;
/// The lift-off and landing speed: top, current and next.
pub(super) const LIFT_SPEED: i32 = 0x100;
/// The LO table kind of the lift-off dust.
const LIFT_OFF_DUST: u8 = 4;

/// The type's units.dat special ability flags.
pub(super) fn ability(g: &Game, unit: Slot) -> u32 {
    units::SPECIAL_ABILITY_FLAGS[g.units[unit].unit_id.index()]
}

impl Game {
    /// Lift Off (0x2f, `recv_lift_off`): a single selected landed flying building
    /// with nothing under construction, researched or upgraded, inside the map's right and
    /// bottom edges (no lower bound).
    pub(crate) fn command_lift_off(&mut self, player: u8, pos: Point) {
        let (sel, n) = self.command_selection();
        if n != 1 {
            return;
        }
        let unit = sel[0];
        let u = &self.units[unit];
        if self.has_active_or_queued_construction(unit)
            || u.building.tech != 0x2c
            || u.building.upgrade != 0x3d
        {
            let (action, at) = (Action::Order(LIFTOFF.0), point(pos));
            return self.event_refused(unit, action, at, Phase::Command, Refusal::Busy);
        }
        if u.status_flags & status::GROUNDED_BUILDING == 0
            || ability(self, unit) & special_ability::FLYING_BUILDING == 0
            || !self.command_may_order(LIFTOFF, player, unit, point(pos))
        {
            return;
        }
        let (w, h) = self.map_size_i32();
        if i32::from(pos.x) >= w || i32::from(pos.y) >= h {
            return;
        }
        let target = Target {
            pos,
            unit: Slot::NONE,
        };
        self.issue_immediate_order(unit, LIFTOFF, target, NO_FOW);
        let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
        let above = Target {
            pos: Point::new(pos.x, pos.y.wrapping_sub(LIFT_HEIGHT)),
            unit: Slot::NONE,
        };
        self.prepare_issue_order(unit, idle, above, NO_FOW, false);
    }

    /// `unit_has_active_or_queued_construction`: something in the current build
    /// slot, or an add-on or a Protoss building of its own still incomplete.
    pub(crate) fn has_active_or_queued_construction(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        let incomplete =
            |t: Slot| t.is_some() && self.units[t].status_flags & status::COMPLETED == 0;
        let landed = u.status_flags & status::GROUNDED_BUILDING != 0;
        u.build_queue[usize::from(u.current_build_slot) % 5] != 0xe4
            || (u.secondary_order.0 == 0x25 && landed && incomplete(u.secondary_order_target.unit))
            || (u.order.0 == 0x1f && landed && incomplete(u.order_target.unit))
    }

    /// 0x48 (`order_liftoff`), every frame. The order becomes 0x4A, whose gated
    /// body can run in the same frame.
    pub(super) fn order_liftoff(&mut self, unit: Slot) {
        let landed = self.units[unit].status_flags & status::GROUNDED_BUILDING != 0;
        if !landed || ability(self, unit) & special_ability::FLYING_BUILDING == 0 {
            if self.units[unit].order_queue.is_empty() {
                let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
                self.issue_order_without_target(unit, idle, false);
            }
            return self.begin_next_clearing(unit);
        }
        // The add-on is left behind to player 11 and plays its LiftOff; the sound, alert and
        // interface refresh are local.
        if self.units[unit].building.addon.is_some() {
            self.detach_addon(unit);
        }
        if crate::command::can_rally(self.units[unit].unit_id.0) {
            self.units[unit].rally.unit = unit;
            self.units.note_ref(unit);
        }
        self.end_collision_tracking(unit);
        let subunit = ability(self, unit) & special_ability::SUBUNIT != 0;
        let u = &mut self.units[unit];
        u.status_flags &= !(status::GROUNDED_BUILDING | status::CAN_MOVE);
        u.status_flags |= status::CAN_TURN;
        if let Some(s) = self.units[unit].flingy.sprite.get() {
            self.fog_reserve.lifted(s.index());
        }
        let u = &mut self.units[unit];
        if !subunit {
            u.status_flags |= status::CAN_MOVE;
        }
        self.reset_unit_movement(unit);
        let sprite = self.units[unit].flingy.sprite;
        self.set_sprite_elevation(sprite, 12);
        // `unit_set_air_flag(unit, 1)`: the flag, then the movement reset again.
        self.units[unit].status_flags |= status::FLYING;
        self.reset_unit_movement(unit);
        self.begin_collision_tracking(unit);
        self.freeze_shadow(sprite, true);
        let p = self.unit_pos(unit);
        self.set_facing_target(unit, Point::new(p.x, p.y.wrapping_sub(LIFT_HEIGHT)));
        if self.units[unit].unit_id.0 == 0x82 {
            // `update_creep_spread_for_unit`: an Infested Command Center's creep starts to
            // recede, its result unused.
            self.unit_recession(unit);
        }
        self.units[unit].order = LIFTING_OFF;
    }

    /// 0x4A (`order_lifting_off`), gated.
    pub(super) fn order_lifting_off(&mut self, unit: Slot) {
        let state = self.units[unit].order_state;
        if state == 0 && !self.facing_ready(unit) {
            return;
        }
        if state <= 1 {
            let k = self.lift_height(unit);
            let sprite = self.units[unit].flingy.sprite;
            let y_offset = self.last_image_y_offset(sprite).unwrap_or(0);
            let p = self.unit_pos(unit);
            let y = i16::from(y_offset).wrapping_sub(k).wrapping_add(p.y);
            self.set_unit_move_target_position(unit, Point::new(p.x, y));
            self.units[unit].order_state = 2;
            return;
        }
        let sprite = self.units[unit].flingy.sprite;
        if state == 2 {
            self.unit_set_animation(unit, Animation::LiftOff, true);
            self.units[unit].order_state = 3;
            self.lift_off_dust(sprite);
            let f = &mut self.units[unit].flingy;
            f.top_speed = LIFT_SPEED as u32;
            f.set_speed(LIFT_SPEED);
        } else if state != 3 {
            return;
        }
        if !self.at_move_target(unit) || self.units[unit].flingy.order_signal & 0x10 == 0 {
            return;
        }
        self.units[unit].flingy.order_signal &= !0x10;
        if ability(self, unit) & special_ability::BUILDING == 0 {
            // The game applies `unit_buffed_flingy_speed` to a lifting worker; not implemented.
            self.mark_inexact(Inexact::Unsupported("a non-building lifting off"));
        }
        let k = self.lift_height(unit) as i8;
        self.set_shadow_y_offset(sprite, k);
        self.freeze_shadow(sprite, false);
        self.begin_next_clearing(unit);
    }

    /// The facing test of lift-off and landing: the facing target is the position, or the
    /// movement direction points at it.
    pub(super) fn facing_ready(&self, unit: Slot) -> bool {
        let p = self.unit_pos(unit);
        let f = &self.units[unit].flingy;
        let t = f.facing_target;
        let dir = xy_direction(
            i32::from(t.x) - i32::from(p.x),
            i32::from(t.y) - i32::from(p.y),
        );
        t == p || f.movement_direction == dir
    }

    /// `k`: 7 for a worker, else 0x2A.
    pub(super) fn lift_height(&self, unit: Slot) -> i16 {
        if ability(self, unit) & special_ability::WORKER != 0 {
            7
        } else {
            LIFT_HEIGHT
        }
    }

    /// Freeze or unfreeze the shadow: flag 0x4 on the last image, if it is drawn
    /// as a shadow.
    pub(crate) fn freeze_shadow(&mut self, sprite: Slot, frozen: bool) {
        let Some(last) = self.sprites[sprite].images.tail().get() else {
            return;
        };
        let i = &mut self.images[last];
        if i.draw_function == draw::SHADOW {
            if frozen {
                i.flags |= image_flags::Y_FROZEN;
            } else {
                i.flags &= !image_flags::Y_FROZEN;
            }
        }
    }

    /// `resolve_unit_liftoff_dust_overlay`: if the main image has a lift-off dust
    /// table, entries 0..=8 then 0x10..=0x18 (flipped) each make a lone dust sprite.
    fn lift_off_dust(&mut self, sprite: Slot) {
        let Some(main) = self.sprites[sprite].main_image.get() else {
            return;
        };
        if images::LIFT_OFF_DUST_OVERLAY[self.images[main].id.index()] == 0 {
            return;
        }
        self.dust_pass(sprite, main, LIFT_OFF_DUST, 0, false);
        self.dust_pass(sprite, main, LIFT_OFF_DUST, 0x10, true);
    }

    /// One pass of `sprite_apply_image_overlay_offsets` over nine entries of LO
    /// table `kind` from `first`: an entry that is not (0x7F, 0x7F) after the flip gives dust
    /// sprite `0x143 + (i - first)` at the sprite's position plus the entry, one level above it.
    pub(super) fn dust_pass(&mut self, sprite: Slot, main: Slot, kind: u8, first: i8, flip: bool) {
        for i in first..=first + 8 {
            let Some((ox, oy)) = self.overlay_offset(main, kind, i) else {
                return;
            };
            if ox == 0x7f && oy == 0x7f {
                continue;
            }
            let s = &self.sprites[sprite];
            let (pos, elevation) = (s.pos, s.elevation);
            let id = SpriteId(DUST + (i - first) as u16);
            let x = i32::from(pos.x) + i32::from(ox);
            let y = i32::from(pos.y) + i32::from(oy);
            let Some(dust) = self.create_lone_sprite(id, x, y, 0) else {
                continue;
            };
            self.sprites[dust].elevation = elevation.wrapping_add(1);
            self.update_visibility_point(dust);
            if flip {
                self.flip_all_images(dust);
            }
        }
    }

    /// `sprite_set_all_images_horizontal_flip(sprite, 1)`: every image not yet
    /// flipped is, with its special offset refreshed; the frame is not recomputed.
    fn flip_all_images(&mut self, sprite: Slot) {
        self.touch_sprite(sprite);
        let mut cur = self.sprites[sprite].images.head();
        while let Some(image) = cur.get() {
            cur = self.image_links[image.index()].next;
            self.assert_caught_up(image);
            let i = &mut self.images[image];
            if i.flipped() {
                continue;
            }
            i.flags |= image_flags::FLIPPED;
            if i.draw_function == 0x11 {
                // The game sets the draw parameter's low word to 0x230; not implemented.
                self.mark_inexact(Inexact::Unsupported("flipping a draw function 0x11 image"));
            }
            if self.images[image].flags & image_flags::SPECIAL_OFFSET != 0 {
                self.update_special_offset(image);
            }
        }
    }
}
