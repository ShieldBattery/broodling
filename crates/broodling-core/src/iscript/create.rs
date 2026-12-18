//! The instructions that create images and lone sprites (iscript spec 5.3; sprites spec 3.3
//! steps 4 and 5, 7.1). Details are the binary's (`add_overlay_iscript`,
//! `create_unit_attached_lone_sprite` and the opcode handlers).

use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::sprite::{Placement, draw, image_flags};
use crate::unit::status;
use broodling_rules::generated::{images, sprites, units};
use broodling_rules::iscript::Instr;
use broodling_rules::lo::LoKind;
use broodling_rules::special_ability;
use broodling_rules::{ImageId, SpriteId};

/// Goliath and Alan Schezar, whose missiles' trail becomes [`HALO_TRAIL`].
const GOLIATH_FAMILY: [u16; 2] = [0x03, 0x11];
/// The sprite `SpriteOverlay` creates instead, for those units' bullets.
const HALO_TRAIL: SpriteId = SpriteId(0x1f9);
/// Charon Boosters.
const CHARON_BOOSTERS: u8 = 0x36;
/// `CreateGasOverlays`' first smoke image, and the depleted one.
const GAS_SMOKE: u16 = 0x1ae;
const GAS_SMOKE_DEPLETED: u16 = 0x1b3;

/// How an iscript lone sprite treats the creator.
#[derive(Clone, Copy)]
struct LoneRule {
    elevation: u8,
    /// The new sprite's images take the creator's direction.
    copy_direction: bool,
    /// Skipped when the context unit is invisible and the sprite's image is not drawn cloaked.
    cloak_skip: bool,
}

/// `a + b` wrapping at 8 bits, as image offsets are stored.
const fn add8(a: i8, b: i8) -> i8 {
    a.wrapping_add(b)
}

impl Game {
    #[inline(never)]
    pub(super) fn execute_create(&mut self, image: Slot, instr: Instr) {
        use Instr as I;
        let (ox, oy) = self.images[image].offset;
        let parent_elevation = self.sprites[self.images[image].parent].elevation;
        let lone = |elevation, copy_direction, cloak_skip| LoneRule {
            elevation,
            copy_direction,
            cloak_skip,
        };
        match instr {
            I::ImageOverlay { image: id, x, y } => {
                self.add_overlay(image, id, (add8(ox, x), add8(oy, y)), true);
            }
            I::ImageUnderlay { image: id, x, y } => {
                self.add_overlay(image, id, (add8(ox, x), add8(oy, y)), false);
            }
            I::ImageUnderlayNextId { x, y } => {
                let id = ImageId(self.images[image].id.0.wrapping_add(1));
                self.add_overlay(image, id, (add8(ox, x), add8(oy, y)), false);
            }
            I::ImageOverlayOriginal(id) | I::SwitchUnderlay(id) => {
                let above = matches!(instr, I::ImageOverlayOriginal(_));
                if let Some(new) = self.add_overlay(image, id, (0, 0), above)
                    && self.images.is_live(new)
                    && self.images[new].flags & image_flags::SPECIAL_OFFSET == 0
                {
                    let sprite = self.images[new].parent;
                    self.clear_held_facing(sprite);
                    self.images[new].flags |= image_flags::SPECIAL_OFFSET;
                    self.update_special_offset(new);
                }
            }
            I::ImageOverlayUseLo {
                image: id,
                lo_table,
                index,
            }
            | I::ImageUnderlayUseLo {
                image: id,
                lo_table,
                index,
            } => {
                let above = matches!(instr, I::ImageOverlayUseLo { .. });
                if let Some((x, y)) = self.overlay_offset(image, lo_table, index) {
                    self.add_overlay(image, id, (add8(ox, x), add8(oy, y)), above);
                }
            }
            I::SpriteOverlay { sprite, x, y } => {
                let sprite = if self.bullet_trail_swapped() {
                    HALO_TRAIL
                } else {
                    sprite
                };
                let rule = lone(parent_elevation.wrapping_add(1), false, false);
                self.iscript_lone_sprite(image, sprite, i32::from(x), i32::from(y), rule);
            }
            I::HighSpriteOverlay { sprite, x, y } => {
                let rule = lone(parent_elevation.wrapping_sub(1), false, false);
                self.iscript_lone_sprite(image, sprite, i32::from(x), i32::from(y), rule);
            }
            I::LowSpriteUnderlay { sprite, x, y } => {
                let rule = lone(1, false, false);
                self.iscript_lone_sprite(image, sprite, i32::from(x), i32::from(y), rule);
            }
            I::SpriteUnderlayUseLo { sprite, x, y } => {
                let elevation = if self.images[image].direction >= 8 {
                    parent_elevation.saturating_sub(1)
                } else {
                    parent_elevation
                };
                let rule = lone(elevation, true, true);
                self.iscript_lone_sprite(image, sprite, i32::from(x), i32::from(y), rule);
            }
            I::SpriteUnderlay { sprite, x, y } => {
                let rule = lone(parent_elevation.wrapping_sub(1), true, true);
                self.iscript_lone_sprite(image, sprite, i32::from(x), i32::from(y), rule);
            }
            I::SpriteOverlayUseLo { sprite, lo_table } => {
                if let Some((x, y)) = self.overlay_offset(image, lo_table, 0) {
                    let rule = lone(parent_elevation.wrapping_add(1), true, false);
                    self.iscript_lone_sprite(image, sprite, i32::from(x), i32::from(y), rule);
                }
            }
            I::GroundSpriteOverlay { sprite, x, y } => {
                let pos = self.sprites[self.images[image].parent].pos;
                let at_x = pos.x.wrapping_add(i16::from(ox)).wrapping_add(i16::from(x));
                let at_y = pos.y.wrapping_add(i16::from(oy)).wrapping_add(i16::from(y));
                if self.unit_type_fits_at(broodling_rules::UnitId(0), at_x, at_y) {
                    let rule = lone(parent_elevation.wrapping_add(1), false, false);
                    self.iscript_lone_sprite(image, sprite, i32::from(x), i32::from(y), rule);
                }
            }
            I::CreateGasOverlays(n) => self.create_gas_overlay(image, n),
            other => {
                // Every other instruction is handled before reaching here.
                debug_assert!(false, "unhandled instruction {other:?}");
            }
        }
    }

    /// `add_overlay_iscript`: create an image directly before (overlay) or after (underlay) its
    /// creator, then copy the creator's direction and apply the hallucination and cloak fix-ups
    /// with the context unit (sprites spec 3.3 steps 4 and 5).
    fn add_overlay(
        &mut self,
        creator: Slot,
        id: ImageId,
        offset: (i8, i8),
        above: bool,
    ) -> Option<Slot> {
        let sprite = self.images[creator].parent;
        let place = if above {
            Placement::Before(creator)
        } else {
            Placement::After(creator)
        };
        let new = self.create_image(sprite, id, offset, place)?;
        if !self.images.is_live(new) {
            return Some(new);
        }
        if self.images[new].flags & image_flags::DIRECTIONAL != 0 {
            // Whether the game's copy re-applies a warp flash's parameter was not read from the
            // binary; it is not re-applied here.
            self.assert_caught_up(creator);
            let (direction, flipped) = (
                self.images[creator].direction,
                self.images[creator].flipped(),
            );
            let i = &mut self.images[new];
            i.direction = direction;
            i.flags =
                (i.flags & !image_flags::FLIPPED) | if flipped { image_flags::FLIPPED } else { 0 };
            if i.flags & image_flags::SPECIAL_OFFSET != 0 {
                self.update_special_offset(new);
            }
        }
        self.refresh_frame(new);
        if let Some(unit) = self.context_unit() {
            self.overlay_fixups(unit, sprite, new);
        }
        Some(new)
    }

    /// Step 5 of sprites spec 3.3. The hallucination draw function is given only when the
    /// local player owns the hallucination, observes, or plays back a replay; the engine always
    /// gives it (replay playback), and it is drawing only.
    fn overlay_fixups(&mut self, unit: Slot, sprite: Slot, new: Slot) {
        self.touch_sprite(sprite);
        let flags = self.units[unit].status_flags;
        if flags & status::HALLUCINATION != 0 && self.images[new].draw_function == draw::NORMAL {
            let i = &mut self.images[new];
            i.draw_function = draw::HALLUCINATION;
            i.draw_param = Default::default();
        }
        if flags & status::INVISIBILITY == 0 {
            return;
        }
        let id = self.images[new].id;
        if images::ALWAYS_VISIBLE[id.index()] == 0 {
            self.images[new].flags |= image_flags::HIDDEN;
        } else if self.images[new].draw_function == draw::NORMAL
            && let Some((function, param)) = self.main_draw_state(sprite)
            && (draw::CLOAKING..=draw::DECLOAKING_LOCAL).contains(&function)
        {
            self.images[new].draw_function = function;
            self.images[new].draw_param = param;
        }
    }

    /// `SpriteOverlay`'s swap: the context bullet's parent is a Goliath or Alan Schezar, and
    /// either is a hero in a Brood War game or its player has Charon Boosters.
    fn bullet_trail_swapped(&mut self) -> bool {
        let Some(bullet) = self.context.bullet.get() else {
            return false;
        };
        let parent = self.bullets[bullet].parent;
        if parent.is_none() {
            return false;
        }
        let u = &self.units[parent];
        if !GOLIATH_FAMILY.contains(&u.unit_id.0) {
            return false;
        }
        let hero = units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::HERO != 0;
        if hero && self.brood_war {
            return true;
        }
        let player = u.player;
        self.players.upgrade_level(player, CHARON_BOOSTERS) != 0
    }

    /// A lone sprite created by an instruction: at the creator's sprite position plus its image
    /// offset plus `(dx, dy)`, player 0, then the rule's elevation and direction.
    fn iscript_lone_sprite(
        &mut self,
        creator: Slot,
        id: SpriteId,
        dx: i32,
        dy: i32,
        rule: LoneRule,
    ) {
        if id.index() >= sprites::COUNT {
            self.mark_inexact(Inexact::NonStock("sprite id out of range"));
            return;
        }
        if rule.cloak_skip
            && self
                .context_unit()
                .is_some_and(|u| self.units[u].status_flags & status::INVISIBILITY != 0)
            && images::ALWAYS_VISIBLE[usize::from(sprites::IMAGE[id.index()])] == 0
        {
            return;
        }
        let Some(sprite) = self.create_attached_lone_sprite(creator, id, dx, dy, rule.elevation)
        else {
            return;
        };
        if rule.copy_direction {
            let c = &self.images[creator];
            let index = if c.flipped() {
                32u8.wrapping_sub(c.direction)
            } else {
                c.direction
            };
            self.sprite_set_direction_index(sprite, index);
        }
    }

    /// `CreateGasOverlays(n)`: smoke image 0x1ae + n, or 0x1b3 + n once the context unit's
    /// resources are gone, before the creator, at the creator's offset plus its special LO entry
    /// `n`. Only image creation steps 1 to 3: no direction, no fix-ups.
    fn create_gas_overlay(&mut self, creator: Slot, n: u8) {
        let Some(unit) = self.unit_or_mark("CreateGasOverlays") else {
            return;
        };
        let base = if self.units[unit].resource.amount == 0 {
            GAS_SMOKE_DEPLETED
        } else {
            GAS_SMOKE
        };
        let id = ImageId(base.wrapping_add_signed(i16::from(n as i8)));
        let Some((x, y)) = self.overlay_offset(creator, LoKind::Special as u8, n as i8) else {
            return;
        };
        let (ox, oy) = self.images[creator].offset;
        let sprite = self.images[creator].parent;
        self.create_image(
            sprite,
            id,
            (add8(ox, x), add8(oy, y)),
            Placement::Before(creator),
        );
    }
}
