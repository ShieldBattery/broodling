//! LO overlay offset tables: for an image, a small `(x, y)` offset per frame and index, used to
//! place attack, damage, special, dust and shield overlays.

use crate::generated::lo;
use crate::ids::ImageId;

/// One LO file. `offsets` is laid out `[frame][index]`, `per_frame` entries to a frame, so the
/// game's lookup (`file + frame_offset[frame] + 2 * index`) is `offsets[frame * per_frame + index]`.
/// Files whose frames share data in the original are stored expanded.
#[derive(Debug, PartialEq, Eq)]
pub struct Lo {
    pub frames: u32,
    pub per_frame: u32,
    pub offsets: &'static [(i8, i8)],
}

impl Lo {
    /// The offset for `frame` and `index`, or `None` when either is out of range.
    #[must_use]
    pub fn get(&self, frame: u16, index: u8) -> Option<(i8, i8)> {
        let (frame, index) = (u32::from(frame), u32::from(index));
        if frame >= self.frames || index >= self.per_frame {
            return None;
        }
        self.offsets
            .get((frame * self.per_frame + index) as usize)
            .copied()
    }
}

/// The overlay kinds the game numbers 0 to 4. The shield overlay is looked up separately.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum LoKind {
    Attack = 0,
    Damage = 1,
    Special = 2,
    LandingDust = 3,
    LiftOffDust = 4,
}

/// The LO file for `kind` of `image`, if the image has one.
#[must_use]
pub fn overlay_table(image: ImageId, kind: LoKind) -> Option<&'static Lo> {
    let column = match kind {
        LoKind::Attack => &lo::ATTACK,
        LoKind::Damage => &lo::DAMAGE,
        LoKind::Special => &lo::SPECIAL,
        LoKind::LandingDust => &lo::LANDING_DUST,
        LoKind::LiftOffDust => &lo::LIFT_OFF_DUST,
    };
    column.get(image.index()).copied().flatten()
}

/// The LO file of an image's shield overlay, if it has one.
#[must_use]
pub fn shield_table(image: ImageId) -> Option<&'static Lo> {
    lo::SHIELD.get(image.index()).copied().flatten()
}

/// The `(x, y)` offset of an overlay of `kind` for `image` at `frame` and `index`.
///
/// `None` when the image has no such table or the lookup is out of range (where the game has no
/// defined result).
#[must_use]
pub fn overlay_offset(image: ImageId, kind: LoKind, frame: u16, index: u8) -> Option<(i8, i8)> {
    overlay_table(image, kind)?.get(frame, index)
}

/// Like [`overlay_offset`] for the shield overlay.
#[must_use]
pub fn shield_offset(image: ImageId, frame: u16, index: u8) -> Option<(i8, i8)> {
    shield_table(image)?.get(frame, index)
}

#[cfg(test)]
mod tests;
