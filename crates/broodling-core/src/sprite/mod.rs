//! Sprites, images and lone sprites (`docs/spec/sprites.md`): the records, their creation and
//! removal, list placement, the per-frame walk, frame and direction arithmetic, overlay-offset
//! lookups, draw-function updates and the sprite-level operations.
//!
//! Records keep the simulation fields of sprites spec 9 and the cheap drawing-adjacent ones
//! (frames, directions, offsets, drawing flags) that reach the simulation through 5.3 or are
//! compared against real dumps. Screen positions, bounds, selection fields and the tile-row lists
//! are dropped: nothing in the simulation reads them. Sprite width and height are not stored but
//! derived from the sprite id when read (`created_size`).

mod create;
mod dangling;
mod defer;
mod draw_runs;
mod fog_reserve;
mod frame;
mod lone;
mod ops;
mod sleep;
mod walk;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod walk_tests;

pub use dangling::{DanglingMains, MainRecord};
pub use draw_runs::DrawRuns;
pub use fog_reserve::FogReserve;
pub use sleep::Sleep;
pub use walk::SpriteStep;

use crate::geom::Point;
use crate::list::{List, Slot};
use broodling_rules::{ImageId, SpriteId};

/// Image flag bits (sprites spec 2.1). The redraw bit 0x1 is not kept.
pub mod image_flags {
    pub const FLIPPED: u16 = 0x2;
    pub const Y_FROZEN: u16 = 0x4;
    pub const DIRECTIONAL: u16 = 0x8;
    /// Accepts animations above Death.
    pub const FULL_ISCRIPT: u16 = 0x10;
    pub const CLICKABLE: u16 = 0x20;
    pub const HIDDEN: u16 = 0x40;
    /// Follows the main image's special overlay offset.
    pub const SPECIAL_OFFSET: u16 = 0x80;
}

/// Sprite flag bits (sprites spec 2.2). The selection-circle bit 0x1 is not kept.
pub mod sprite_flags {
    pub const TURRET: u8 = 0x10;
    /// The unit's hidden state.
    pub const HIDDEN: u8 = 0x20;
    pub const BURROWED: u8 = 0x40;
    /// Not interruptible (`NoBreakCodeStart`).
    pub const NO_BREAK: u8 = 0x80;
}

/// Draw function ids the simulation cares about (sprites spec 6.3).
pub mod draw {
    use super::DrawParam;

    pub const NORMAL: u8 = 0;
    pub const CLOAKING: u8 = 2;
    pub const CLOAKED: u8 = 3;
    pub const DECLOAKING: u8 = 4;
    pub const CLOAKING_LOCAL: u8 = 5;
    pub const DECLOAKING_LOCAL: u8 = 7;
    pub const REMAP: u8 = 9;
    pub const SHADOW: u8 = 0xa;
    pub const PLAYER_COLOR: u8 = 0xe;
    pub const HALLUCINATION: u8 = 0x10;
    pub const WARP_FLASH: u8 = 0x11;
    /// The warp flash's starting parameter: level 0x30, timer 2.
    pub const WARP_FLASH_PARAM: DrawParam = DrawParam {
        level: 0x30,
        timer: 2,
    };
}

/// The draw-function parameter's two low bytes, which the transitions count with (sprites
/// spec 6.3). The game stores four bytes; the upper two are never written by the simulation.
/// For draw function 0xe the level byte is the sprite's player; for 9 it stands in for the
/// game's remap-table pointer with the images table's remapping id (drawing only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawParam {
    pub level: u8,
    pub timer: u8,
}

impl DrawParam {
    /// The parameter as the game's low 16 bits: level low, timer high.
    pub const fn raw(self) -> u16 {
        self.level as u16 | (self.timer as u16) << 8
    }

    pub const fn from_raw(raw: u16) -> Self {
        Self {
            level: raw as u8,
            timer: (raw >> 8) as u8,
        }
    }
}

/// No return position stored (the game's 0).
pub const NO_RETURN: u16 = u16::MAX;

/// A sprite's width and height bytes (+0x1a/+0x1b): the GRP size of the sprites.dat image of
/// the id the sprite was created with, each at most 255, written by `initialize_sprite_from_dat`
/// and never again (`sprites.md` 2). Burrowing changes a unit's sprite id
/// (`set_sprite_id`) but not its size, and a unit type change creates the sprite
/// again, so a unit's sprite has [`unit_sprite_size`] and any other sprite the size of its id.
pub fn created_size(created_as: SpriteId) -> (u8, u8) {
    use broodling_rules::generated::{images, sprites};
    let image = usize::from(sprites::IMAGE[created_as.index()]);
    (
        images::GRP_WIDTH[image].min(0xff) as u8,
        images::GRP_HEIGHT[image].min(0xff) as u8,
    )
}

/// The size of a unit's sprite: created as its type's flingy.dat sprite.
pub fn unit_sprite_size(unit: broodling_rules::UnitId) -> (u8, u8) {
    use broodling_rules::generated::{flingy, units};
    let f = usize::from(units::FLINGY[unit.index()]);
    created_size(SpriteId(flingy::SPRITE[f]))
}

/// An image's interpreter state (iscript spec 2): eight bytes in the game.
///
/// The game addresses scripts by byte offset into `iscript.bin`; here the script is an index
/// into `SCRIPTS` and positions are indices into `INSTRS`. The rules crate maps between them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IscriptState {
    /// Index into `broodling_rules::generated::iscript::SCRIPTS`.
    pub script: u16,
    /// Index into `INSTRS` of the next instruction.
    pub pos: u16,
    /// Index into `INSTRS` saved by `Call`, or [`NO_RETURN`].
    pub return_pos: u16,
    /// The current animation (an `Animation` as `u8`).
    pub animation: u8,
    pub wait: u8,
}

/// One image (sprites spec 2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    pub id: ImageId,
    /// See [`image_flags`].
    pub flags: u16,
    pub draw_function: u8,
    pub draw_param: DrawParam,
    /// Folded direction 0..=16; flip is in the flags.
    pub direction: u8,
    pub offset: (i8, i8),
    pub frameset: u16,
    /// `frameset + direction`, 16-bit, unchecked.
    pub frame: u16,
    pub iscript: IscriptState,
    /// The sprite whose list holds this image.
    pub parent: Slot,
}

impl Default for Image {
    fn default() -> Self {
        Self {
            id: ImageId(0),
            flags: 0,
            draw_function: 0,
            draw_param: DrawParam::default(),
            direction: 0,
            offset: (0, 0),
            frameset: 0,
            frame: 0,
            iscript: IscriptState::default(),
            parent: Slot::NONE,
        }
    }
}

impl Image {
    pub const fn flipped(&self) -> bool {
        self.flags & image_flags::FLIPPED != 0
    }
}

/// One sprite (sprites spec 2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub id: SpriteId,
    pub player: u8,
    /// Which players see it, one bit each.
    pub visibility: u8,
    pub elevation: u8,
    /// See [`sprite_flags`].
    pub flags: u8,
    pub pos: Point,
    /// The main image. Never reassigned once set (sprites spec 3.4).
    pub main_image: Slot,
    /// True once the main image ended while the sprite lives: the game's pointer then dangles
    /// into the image free list, followed by [`DanglingMains`].
    pub main_image_ended: bool,
    /// The images, first (drawn on top, stepped first) to last.
    pub images: List,
}

impl Default for Sprite {
    fn default() -> Self {
        Self {
            id: SpriteId(0),
            player: 0,
            visibility: 0,
            elevation: 0,
            flags: 0,
            pos: Point::default(),
            main_image: Slot::NONE,
            main_image_ended: false,
            images: List::EMPTY,
        }
    }
}

/// Where a new image goes in its sprite's list (sprites spec 2.4). Into an empty list any of
/// these makes the image the sole element and the main image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// Directly before `anchor`: iscript overlays, gas overlays, `sprite_add_image_relative`.
    Before(Slot),
    /// Directly after `anchor`: iscript underlays.
    After(Slot),
    /// Directly after the main image (`sprite_insert_image_into_list`).
    AfterMain,
}
