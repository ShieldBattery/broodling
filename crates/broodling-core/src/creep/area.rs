//! The pure parts of creep: which types spread or need it, the area a type covers at a position
//! and the ellipse test (creep.md 1.1, 1.2).

use broodling_rules::UnitId;
use broodling_rules::generated::units::{PLACEBOX_SIZE, SPECIAL_ABILITY_FLAGS};

/// The cv5 group of creep tiles, as it sits in a tile id (`group << 4`).
const CREEP_GROUP: u16 = 0x10;

/// Whether a tile id is a creep tile: cv5 group 1 (`map_tile_has_creep`). This is how the creep
/// module itself decides creep; bit 15 and the subtile are ignored. Every other reader uses
/// [`crate::terrain::flags::bit::CREEP`] instead.
pub const fn tile_has_creep(tile_id: u16) -> bool {
    tile_id & 0x7ff0 == CREEP_GROUP
}

/// units.dat flag: the type must be placed on creep.
const REQUIRES_CREEP: u32 = 0x0002_0000;
/// units.dat flag the completion creep tests for the widened rectangle (Hatchery, Lair, Hive).
const WIDE_COMPLETION_CREEP: u32 = 0x8000_0000;

const HATCHERY: u16 = 0x83;
const LAIR: u16 = 0x84;
const HIVE: u16 = 0x85;
const CREEP_COLONY: u16 = 0x8f;
const SPORE_COLONY: u16 = 0x90;
const SUNKEN_COLONY: u16 = 0x92;

/// Whether a unit of this type spreads creep (`unit_spreads_creep_on_creation`, 1.1): Hatchery
/// and Creep Colony only once completed; Lair, Hive, Spore and Sunken Colony always.
pub const fn spreads_creep(unit_type: UnitId, completed: bool) -> bool {
    match unit_type.0 {
        HATCHERY | CREEP_COLONY => completed,
        LAIR | HIVE | SPORE_COLONY | SUNKEN_COLONY => true,
        _ => false,
    }
}

/// Whether the type must be placed on creep (units.dat flag 0x20000).
pub fn requires_creep(unit_type: UnitId) -> bool {
    SPECIAL_ABILITY_FLAGS[unit_type.index()] & REQUIRES_CREEP != 0
}

/// Whether the type's completion creep covers the widened rectangle (units.dat flag
/// 0x80000000).
pub(super) fn wide_completion_creep(unit_type: UnitId) -> bool {
    SPECIAL_ABILITY_FLAGS[unit_type.index()] & WIDE_COMPLETION_CREEP != 0
}

/// The rules' placement size in pixels, signed as the game divides it.
pub(super) fn placement_size(unit_type: UnitId) -> (i32, i32) {
    let [w, h] = PLACEBOX_SIZE[unit_type.index()];
    (i32::from(w), i32::from(h))
}

/// An inclusive rectangle of tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The tiles a type's creep covers at a position (`get_creep_spread_area`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CreepArea {
    pub rect: TileRect,
    /// The type spreads (1.1): the area is the 320 by 200 pixel ellipse's bounding box and its
    /// tiles must also pass [`in_creep_ellipse`]. Otherwise it is the placement footprint.
    pub ellipse: bool,
}

/// The creep area of `unit_type` at pixel `(x, y)` on a `width` by `height` tile map (1.2).
///
/// The clamp is the game's: each axis clamps its low edge if negative and only **otherwise** its
/// high edge, so a rectangle hanging off both sides of a map narrower than about 20 tiles (or
/// shorter than 13) keeps its high edge past the map.
pub fn creep_area(
    unit_type: UnitId,
    x: i32,
    y: i32,
    completed: bool,
    width: u16,
    height: u16,
) -> CreepArea {
    let ellipse = spreads_creep(unit_type, completed);
    let (mut rect, ellipse) = if ellipse {
        let rect = TileRect {
            left: (x - 320) / 32,
            right: (x + 320) / 32,
            top: (y - 200) / 32,
            bottom: (y + 200) / 32,
        };
        (rect, true)
    } else {
        let (pw, ph) = placement_size(unit_type);
        let (left, top) = (x / 32 - (pw / 32) / 2, y / 32 - (ph / 32) / 2);
        let rect = TileRect {
            left,
            top,
            right: left + pw / 32 - 1,
            bottom: top + ph / 32 - 1,
        };
        (rect, false)
    };
    if rect.left < 0 {
        rect.left = 0;
    } else if rect.right >= i32::from(width) {
        rect.right = i32::from(width) - 1;
    }
    if rect.top < 0 {
        rect.top = 0;
    } else if rect.bottom >= i32::from(height) {
        rect.bottom = i32::from(height) - 1;
    }
    CreepArea { rect, ellipse }
}

/// Whether tile `(tx, ty)` is inside the creep ellipse around pixel `(x, y)`: its centre
/// satisfies `25 dx² + 64 dy² <= 25 * 320²`, computed as the game does in wrapping 32-bit
/// arithmetic, `(dy² << 8) + dx² * 100 <= 0x9C4000` (the negation of
/// `point_is_outside_creep_spread_ellipse`).
pub const fn in_creep_ellipse(tx: i32, ty: i32, x: i32, y: i32) -> bool {
    let dx = tx.wrapping_mul(32).wrapping_add(16).wrapping_sub(x);
    let dy = ty.wrapping_mul(32).wrapping_add(16).wrapping_sub(y);
    let d = (dy.wrapping_mul(dy) << 8).wrapping_add(dx.wrapping_mul(dx).wrapping_mul(100));
    d <= 0x009c_4000
}
