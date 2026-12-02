//! Building damage flames (`unit-timers.md` 3.8): the flame images a completed building shows
//! as its hit points fall, and takes away as they rise.

use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::sprite::Placement;
use crate::unit::status;
use broodling_rules::ImageId;
use broodling_rules::generated::images;
use broodling_rules::lo::{LoKind, overlay_table};

/// Flame slots per building, and the first small and large flame images.
const SLOTS: u16 = 22;
const SMALL: u16 = 0x1c2;
const LARGE: u16 = 0x1d8;
/// An unused slot of a damage table.
const NO_SLOT: (i8, i8) = (0x7f, 0x7f);

const fn is_small(id: ImageId) -> bool {
    id.0.wrapping_sub(SMALL) < SLOTS
}

const fn is_large(id: ImageId) -> bool {
    id.0.wrapping_sub(LARGE) < SLOTS
}

/// `fire_overlay_max` (built by `initialize_fire_overlay_max_table`): twice the used slots among
/// the first 22 entries of frame 0 of the image's damage table, 0 without one. The game reads the
/// 22 entries straight through, so a table with fewer per frame has no defined result here; every
/// stock damage table has at least 22 (tested below).
pub(crate) fn flame_states(image: ImageId) -> u8 {
    overlay_table(image, LoKind::Damage).map_or(0, |lo| {
        let used = lo
            .offsets
            .iter()
            .take(usize::from(SLOTS))
            .filter(|&&e| e != NO_SLOT)
            .count();
        (used * 2) as u8
    })
}

/// The state hit points call for (`unit_update_building_overlay_state_from_hitpoints`): with `M`
/// the rules maximum and `F` the flame states, `(hp - r - M/3 - 1) / step`, at least 0, where
/// `step = (M - M/3) / (F + 1)` and `r = (M - M/3) % step`. `None` for a step of 0, which has no
/// defined result (no stock type is that small).
pub(crate) fn target_state(max: i32, states: u8, hp: i32) -> Option<u8> {
    let third = max / 3;
    let span = (max - third) as u32;
    let step = span / (u32::from(states) + 1);
    if step == 0 {
        return None;
    }
    let r = span % step;
    let t = (hp
        .wrapping_sub(r as i32)
        .wrapping_sub(third)
        .wrapping_sub(1))
        / step as i32;
    Some(t.max(0) as u8)
}

impl Game {
    /// The main image of a unit's sprite, if it has one.
    fn main_image_of(&self, unit: Slot) -> Option<Slot> {
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_none() {
            return None;
        }
        self.sprites[sprite].main_image.get()
    }

    /// The flame states of a unit's main image (`get_unit_fire_overlay_max`).
    pub(crate) fn unit_flame_states(&self, unit: Slot) -> u8 {
        self.main_image_of(unit)
            .map_or(0, |m| flame_states(self.images[m].id))
    }

    /// After a hit point change: a completed unit whose main image has damage overlays moves
    /// its flame state toward what its hit points call for, one step at a time.
    pub(crate) fn update_flames(&mut self, unit: Slot) {
        let Some(main) = self.main_image_of(unit) else {
            return;
        };
        let u = &self.units[unit];
        if u.status_flags & status::COMPLETED == 0
            || images::DAMAGE_OVERLAY[self.images[main].id.index()] == 0
        {
            return;
        }
        let max = self.unit_hit_points(u.unit_id.index());
        let sprite = u.flingy.sprite;
        let Some(t) = target_state(max, self.unit_flame_states(unit), u.flingy.hp) else {
            return self.mark_inexact(Inexact::NonStock("a flame step of zero"));
        };
        while self.units[unit].overlay_state < t {
            self.flames_shrink(sprite);
            self.units[unit].overlay_state += 1;
        }
        while self.units[unit].overlay_state > t {
            self.flames_grow(sprite);
            self.units[unit].overlay_state -= 1;
        }
    }

    /// The small and large flames on a sprite, and the first small one.
    fn count_flames(&self, sprite: Slot) -> (i32, i32, Option<Slot>) {
        let (mut small, mut large, mut first_small) = (0, 0, None);
        for i in self.sprite_images(sprite) {
            let id = self.images[i].id;
            if is_small(id) {
                small += 1;
                first_small = first_small.or(Some(i));
            } else if is_large(id) {
                large += 1;
            }
        }
        (small, large, first_small)
    }

    /// `building_overlay_state_increment`, hit points rose: a large flame becomes
    /// small, else the first small flame goes.
    fn flames_shrink(&mut self, sprite: Slot) {
        let Some(main) = self.sprites[sprite].main_image.get() else {
            return;
        };
        if images::DAMAGE_OVERLAY[self.images[main].id.index()] == 0 {
            return;
        }
        let large = self
            .sprite_images(sprite)
            .find(|&i| is_large(self.images[i].id));
        let Some(large) = large else {
            let (_, _, small) = self.count_flames(sprite);
            if let Some(s) = small {
                self.end_image(s);
            }
            return;
        };
        let slot = self.images[large].id.0 - LARGE;
        let offset = self.overlay_offset(main, LoKind::Damage as u8, slot as i8);
        self.end_image(large);
        let (small, large_count, _) = self.count_flames(sprite);
        if let Some(offset) = offset {
            self.add_flame(sprite, false, slot, offset, (small, large_count));
        }
    }

    /// `building_overlay_state_decrement`, hit points fell: a small flame grows
    /// large, else a small flame starts at a random free slot (one draw, source 8).
    fn flames_grow(&mut self, sprite: Slot) {
        let Some(main) = self.sprites[sprite].main_image.get() else {
            return;
        };
        let main_id = self.images[main].id;
        if images::DAMAGE_OVERLAY[main_id.index()] == 0 {
            return;
        }
        let counts @ (_, _, first_small) = self.count_flames(sprite);
        if let Some(small) = first_small {
            let slot = self.images[small].id.0 - SMALL;
            let offset = self.overlay_offset(main, LoKind::Damage as u8, slot as i8);
            self.end_image(small);
            if let Some(offset) = offset {
                self.add_flame(sprite, true, slot, offset, (counts.0, counts.1));
            }
            return;
        }
        let half = u32::from(flame_states(main_id) >> 1);
        if half == 0 {
            // The game draws first; what follows has no defined result.
            return self.mark_inexact(Inexact::NonStock("a flame slot drawn from no states"));
        }
        let n = u32::from(self.rng.draw()) % half + 1;
        let (mut counted, mut i) = (0, 0u16);
        let (slot, offset) = loop {
            let slot = if i < SLOTS { i } else { 0 };
            let Some(offset) = self.overlay_offset(main, LoKind::Damage as u8, slot as i8) else {
                return;
            };
            if offset != NO_SLOT {
                counted += 1;
                let taken = self
                    .sprite_images(sprite)
                    .any(|im| self.images[im].id.0 == LARGE + slot);
                if !taken && counted >= n {
                    break (slot, offset);
                }
            }
            i = slot + 1;
        };
        self.add_flame(sprite, false, slot, offset, (counts.0, counts.1));
    }

    /// `sprite_add_damage_overlay_image`, with the flame counts taken before the
    /// change: with none, the small flame goes in front of every image; otherwise before the
    /// first of the leading `large` images whose y offset is above the flame's, or after them.
    fn add_flame(&mut self, sprite: Slot, large: bool, slot: u16, offset: (i8, i8), n: (i32, i32)) {
        let (small_count, large_count) = n;
        let head = self.sprites[sprite].images.head();
        if small_count == -large_count {
            let id = ImageId(SMALL + slot);
            self.add_image_relative(sprite, id, offset, Placement::Before(head), 0);
            return;
        }
        let id = ImageId(if large { LARGE } else { SMALL } + slot);
        let mut anchor = head;
        for _ in 0..large_count {
            if i32::from(offset.1) > i32::from(self.images[anchor].offset.1) {
                break;
            }
            anchor = self.image_links[anchor.index()].next;
        }
        self.add_image_relative(sprite, id, offset, Placement::Before(anchor), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use broodling_rules::generated::units;

    #[test]
    fn full_hit_points_call_for_every_state() {
        // A Hatchery's image, through its flingy and sprite.
        let sprite = broodling_rules::generated::flingy::SPRITE[usize::from(units::FLINGY[0x83])];
        let image = broodling_rules::generated::sprites::IMAGE[usize::from(sprite)];
        let f = flame_states(ImageId(image));
        let max = 1250 << 8;
        assert!(f > 0);
        assert_eq!(target_state(max, f, max), Some(f));
        assert_eq!(target_state(max, f, max / 3), Some(0));
        assert_eq!(target_state(2, 4, 2), None, "a step of 0");
    }

    #[test]
    fn stock_flame_images_have_a_used_slot() {
        for i in 0..images::COUNT {
            if images::DAMAGE_OVERLAY[i] != 0 {
                let f = flame_states(ImageId(i as u16));
                assert!(f >= 2, "image {i:#x}: {f}");
            }
        }
    }

    #[test]
    fn stock_damage_tables_have_22_slots_a_frame() {
        for i in 0..images::COUNT {
            if let Some(lo) = overlay_table(ImageId(i as u16), LoKind::Damage) {
                assert!(lo.per_frame >= 22, "image {i:#x}: {}", lo.per_frame);
            }
        }
    }
}
