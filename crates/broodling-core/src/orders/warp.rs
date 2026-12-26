//! Protoss construction (`construction.md` 1.4.1, 1.4.2): the Probe's Build order and the
//! building's warp-in, with the image replacements it is drawn through.

use super::build::position_in_range;
use crate::events::{Action, Phase, Refusal, point};
use crate::flingy::Target;
use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::sprite::Placement;
use crate::unit::status;
use broodling_rules::generated::{sprites, units};
use broodling_rules::iscript::Animation;
use broodling_rules::{ImageId, OrderId, UnitId};

const ASSIMILATOR: u16 = 0x9d;
const NO_UNIT: u16 = 0xe4;
/// The warp anchor image a placed building shows first.
const WARP_ANCHOR: ImageId = ImageId(0xd3);
/// The geyser image an Assimilator's anchor keeps under it.
const GEYSER: ImageId = ImageId(0x158);
/// Build Self (Protoss) and Wait for Gas.
const BUILD_SELF: OrderId = OrderId(0x30);
const WAIT_FOR_GAS: OrderId = OrderId(0x52);
/// The iscript the warp texture runs once (`image_run_iscript_c1_then_restore_header`).
const WARP_TEXTURE_SCRIPT: u32 = 0xc1;
/// The warp texture's draw function.
const WARP_TEXTURE: u8 = 0xc;

impl Game {
    /// 0x1F Probe Build (`order_probe_build`), every frame.
    pub(super) fn order_probe_build(&mut self, probe: Slot) {
        self.ai_builder_gathering(probe);
        let u = &self.units[probe];
        let ty = u.build_queue[usize::from(u.current_build_slot)];
        let range = if ty == ASSIMILATOR { 88 } else { 70 };
        let target = u.order_target.pos;
        let in_range = position_in_range(u.flingy.exact_position, target, range);
        match u.order_state {
            // A computer's Probe whose move is refused for a transport has Pick Up in front by
            // then, left in state 0.
            0 => {
                if self.set_unit_move_target_position(probe, target) {
                    self.units[probe].order_state = 1;
                }
            }
            1 => {
                if in_range {
                    self.stop_moving_and_reset_target_waypoint(probe);
                    self.units[probe].order_state = 2;
                } else if self.at_move_target(probe) {
                    self.set_unit_move_target_position(probe, target);
                }
            }
            2 => {
                if self.units[probe].flingy.flags & crate::flingy::flags::MOVING != 0 {
                } else if !in_range {
                    if self.at_move_target(probe) {
                        self.set_unit_move_target_position(probe, target);
                    }
                } else {
                    self.probe_places(probe, UnitId(ty));
                }
            }
            3 => {
                let b = self.units[probe].order_target.unit;
                if b.is_some()
                    && self.units[b].unit_id.0 == ASSIMILATOR
                    && self.units[probe].order_queue.is_empty()
                {
                    let pos = self.unit_pos(b);
                    self.issue_immediate_order(
                        probe,
                        WAIT_FOR_GAS,
                        Target { pos, unit: b },
                        NO_FOW,
                    );
                } else {
                    self.begin_next_queued_or_idle_order(probe);
                }
                self.unit_set_animation(probe, Animation::WalkingToIdle, true);
            }
            _ => {}
        }
    }

    /// State 2 in range: `try_start_probe_building`, then the building as a warp anchor.
    fn probe_places(&mut self, probe: Slot, ty: UnitId) {
        let player = self.units[probe].player;
        let target = self.units[probe].order_target.pos;
        if !self.can_afford_queued(player, ty) {
            self.event_unaffordable(probe, ty, point(target), Phase::Arrival);
            return self.begin_next_queued_or_idle_order(probe);
        }
        let [pw, ph] = units::PLACEBOX_SIZE[ty.index()].map(i32::from);
        let tx = ((i32::from(target.x) - pw / 2) >> 5) as i16;
        let ty_tile = ((i32::from(target.y) - ph / 2) >> 5) as i16;
        let code = self.placement_state(probe, player, tx, ty_tile, ty, true);
        if code != 0 {
            let reason = Refusal::Placement(code);
            let action = Action::Build(ty.0);
            self.event_refused(probe, action, point(target), Phase::Arrival, reason);
            return self.begin_next_queued_or_idle_order(probe);
        }
        self.spend_unit_cost(player, ty);
        let building = if ty.0 == ASSIMILATOR {
            self.build_refinery(probe, ty)
        } else {
            self.create_unit(ty, target.x, target.y, player)
        };
        let u = &mut self.units[probe];
        u.build_queue[usize::from(u.current_build_slot)] = NO_UNIT;
        let Some(b) = building else {
            return self.begin_next_queued_or_idle_order(probe);
        };
        self.event_construction(probe, b, ty);
        let sprite = self.units[b].flingy.sprite;
        self.replace_images(sprite, WARP_ANCHOR, 0);
        if ty.0 == ASSIMILATOR {
            // The geyser image stays under the anchor through the warp; its Init adds the shadow.
            self.create_image(sprite, GEYSER, (0, 0), Placement::AfterMain);
        }
        self.units[probe].order_target.unit = b;
        self.units.note_ref(b);
        self.add_building_ai(probe, b);
        self.issue_immediate_order_without_target(b, BUILD_SELF);
        self.units[probe].order_state = 3;
    }

    /// `clear_sprite_selection_indicators(sprite, image, facing)`: free every image
    /// in list order, create `image` (Init inline) as the only and main image, then set every
    /// image's facing.
    pub(crate) fn replace_images(&mut self, sprite: Slot, image: ImageId, facing: u8) {
        while let Some(i) = self.sprites[sprite].images.head().get() {
            self.end_image(i);
        }
        if let Some(new) = self.create_image(sprite, image, (0, 0), Placement::AfterMain)
            && self.images.is_live(new)
        {
            self.image_set_direction_index(new, 0);
        }
        self.sprite_set_facing_direction(sprite, facing);
    }

    /// 0x30 Build Self, Protoss, every frame before the disabled test.
    pub(crate) fn order_protoss_build_self(&mut self, b: Slot) {
        let signaled = self.units[b].flingy.order_signal & 1 != 0;
        match self.units[b].order_state {
            0 => {
                if self.units[b].remaining_build_time == 0 {
                    self.unit_set_animation(b, Animation::SpecialState1, true);
                    self.units[b].order_state = 1;
                }
                self.warp_grow(b);
            }
            1 if signaled => {
                self.units[b].flingy.order_signal &= !1;
                let sprite = self.units[b].flingy.sprite;
                let own = ImageId(sprites::IMAGE[self.sprites[sprite].id.index()]);
                self.replace_images(sprite, own, 0);
                self.run_warp_texture(sprite);
                self.units[b].order_state = 2;
            }
            2 if signaled => {
                self.units[b].flingy.order_signal &= !1;
                let sprite = self.units[b].flingy.sprite;
                let own = ImageId(sprites::IMAGE[self.sprites[sprite].id.index()]);
                self.replace_images(sprite, own, 0);
                self.unit_set_animation(b, Animation::WarpIn, true);
                self.units[b].order_state = 3;
            }
            3 if signaled => {
                self.units[b].flingy.order_signal &= !1;
                self.complete_unit_without_placement(b);
                self.mark_overlapping_units(b);
                if self.units[b].status_flags & status::DISABLED != 0 {
                    self.unit_set_animation(b, Animation::Disable, true);
                }
                self.warp_grow(b);
            }
            s if s > 3 => self.warp_grow(b),
            _ => {}
        }
    }

    /// "Grow": the build time, then hit points through `unit_add_hitpoints` (which
    /// moves a completed building's flames), then shields by their gain, clamped.
    fn warp_grow(&mut self, b: Slot) {
        let step = self.build_time_step();
        let u = &mut self.units[b];
        u.remaining_build_time = u.remaining_build_time.saturating_sub(step);
        let (hp_gain, shield_gain) = u.build_gain;
        let gain = i32::from(self.effective_build_gain(hp_gain));
        self.add_hitpoints(b, gain);
        let shields = i32::from(self.unit_shields(self.units[b].unit_id.index())) << 8;
        let shield_gain = i32::from(self.effective_build_gain(shield_gain));
        let u = &mut self.units[b];
        u.shields = shields.min(u.shields + shield_gain);
    }

    /// `image_run_iscript_c1_then_restore_header` on the main image: script 0xC1's
    /// Init stepped once, the image's own script restored (header only, position kept), draw
    /// function 0xC, and one more step.
    fn run_warp_texture(&mut self, sprite: Slot) {
        let Some(main) = self.sprites[sprite].main_image.get() else {
            return;
        };
        let Some(c1) = self.script_index(WARP_TEXTURE_SCRIPT) else {
            return self.mark_inexact(Inexact::NonStock("no warp texture script"));
        };
        self.touch_image(main);
        let own = self.images[main].iscript.script;
        self.images[main].iscript.script = c1;
        self.image_set_animation(main, Animation::Init);
        if !self.images.is_live(main) {
            return;
        }
        self.images[main].iscript.script = own;
        self.touch_image(main);
        self.images[main].draw_function = WARP_TEXTURE;
        self.step_iscript(main);
    }
}
