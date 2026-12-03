//! Defensive Matrix (`spells.md` 2.4, `unit-timers.md` 3.4): the Science Vessel's order 0x8D,
//! the matrix it applies and the matrix absorbing damage, with the status overlay helpers they
//! share with the other status effects.

use crate::game::Game;
use crate::list::Slot;
use crate::sprite::Placement;
use crate::unit::status;
use broodling_rules::ImageId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

const DEFENSIVE_MATRIX: u8 = 6;
/// The front image, top overlay, by size (`+ size index`).
const FRONT: u16 = 0x173;
/// The back image, directly after the main image of the unit's own sprite.
const BACK: u16 = 0x176;
/// The flash when the matrix absorbs a hit and holds.
const HIT: u16 = 0x179;
/// The flash over the casting vessel.
const CAST: ImageId = ImageId(0x21b);
/// Matrix duration in status ticks, and the hit points it absorbs (1/256).
const TIMER: u8 = 0xa8;
const ABSORB: u16 = 0xfa00;

impl Game {
    /// 0x8D Defensive Matrix (`order_defensive_matrix`), gated: in sight range
    /// (ignoring blindness) and facing the target, the matrix for its energy cost.
    pub(super) fn order_defensive_matrix(&mut self, unit: Slot) {
        let range = u32::from(self.get_sight_range(unit, true)) << 5;
        if !self.prepare_targeted_tech_cast(unit, DEFENSIVE_MATRIX, range) {
            return;
        }
        // `unit_spend_energy`; prepare checked the energy.
        self.spend_energy(unit, self.tech_energy(usize::from(DEFENSIVE_MATRIX)) << 8);
        let t = self.units[unit].order_target.unit;
        self.apply_defensive_matrix(t);
        // The sound has a fixed id and draws nothing.
        let sprite = self.units[unit].flingy.sprite;
        self.add_overlay_above_main_image(sprite, CAST);
        self.begin_next_queued_or_idle_order(unit);
    }

    /// `apply_defensive_matrix`: the images only on a fresh, unburrowed target;
    /// the timer and absorb always reset.
    fn apply_defensive_matrix(&mut self, t: Slot) {
        let u = &self.units[t];
        if u.effects.matrix == 0 && u.status_flags & status::BURROWED == 0 {
            let s = self.overlay_size_index(t);
            self.add_top_overlay_to_subunit_or_self(t, ImageId(FRONT + s));
            let sprite = self.units[t].flingy.sprite;
            self.add_image_relative(sprite, ImageId(BACK + s), (0, 0), Placement::AfterMain, 0);
        }
        let e = &mut self.units[t].effects;
        e.matrix = TIMER;
        e.matrix_absorb = ABSORB;
    }

    /// `unit_reapply_defensive_matrix`: a unit the matrix can no longer target
    /// loses it (its images stay); otherwise it is applied afresh with the timer and absorb kept.
    pub(crate) fn reapply_defensive_matrix(&mut self, unit: Slot) {
        let p = self.unit_pos(unit);
        if !self.check_tech_targeting(unit, DEFENSIVE_MATRIX, unit, p) {
            let e = &mut self.units[unit].effects;
            e.matrix = 0;
            e.matrix_absorb = 0;
            return;
        }
        let e = self.units[unit].effects;
        let m = &mut self.units[unit].effects;
        m.matrix = 0;
        m.matrix_absorb = 0;
        self.apply_defensive_matrix(unit);
        let m = &mut self.units[unit].effects;
        m.matrix = e.matrix;
        m.matrix_absorb = e.matrix_absorb;
    }

    /// `damage_defensive_matrix(unit, a)`: absorb `a`, or end the matrix if it is
    /// not less than what is left; a matrix that holds flashes.
    pub(crate) fn damage_defensive_matrix(&mut self, unit: Slot, a: u32) {
        let e = &mut self.units[unit].effects;
        if (a as i32) < i32::from(e.matrix_absorb) {
            e.matrix_absorb -= a as u16;
        } else {
            e.matrix_absorb = 0;
            e.matrix = 0;
            self.remove_unit_or_subunit_overlay(unit, FRONT, FRONT + 2);
            let sprite = self.units[unit].flingy.sprite;
            if let Some(i) = self.first_image_in_range(sprite, BACK, BACK + 2) {
                self.end_image(i);
            }
        }
        let u = &self.units[unit];
        if u.effects.matrix != 0 && u.status_flags & status::BURROWED == 0 {
            let s = self.overlay_size_index(unit);
            self.add_top_overlay_to_subunit_or_self(unit, ImageId(HIT + s));
        }
    }

    /// `unit_overlay_size_index`: the status overlay size from units.dat flags
    /// 0x200_0000 (medium) and 0x400_0000 (large).
    pub(crate) fn overlay_size_index(&self, unit: Slot) -> u16 {
        let flags = units::SPECIAL_ABILITY_FLAGS[self.units[unit].unit_id.index()];
        if flags & special_ability::USE_MEDIUM_OVERLAYS != 0 {
            1
        } else if flags & special_ability::USE_LARGE_OVERLAYS != 0 {
            2
        } else {
            0
        }
    }

    /// `unit_add_top_overlay_to_subunit_or_self`: at the head of the subunit's
    /// sprite if there is one, else the unit's, at offset (0, 0) and direction index 0.
    pub(crate) fn add_top_overlay_to_subunit_or_self(&mut self, unit: Slot, id: ImageId) {
        let sub = self.units[unit].subunit;
        let owner = if sub.is_some() { sub } else { unit };
        let sprite = self.units[owner].flingy.sprite;
        let head = self.sprites[sprite].images.head();
        self.add_image_relative(sprite, id, (0, 0), Placement::Before(head), 0);
    }

    /// `remove_unit_or_subunit_overlay_image`: free the first image with an id in
    /// `lo..=hi` on the unit's sprite, else the first on its subunit's.
    pub(crate) fn remove_unit_or_subunit_overlay(&mut self, unit: Slot, lo: u16, hi: u16) {
        let sprite = self.units[unit].flingy.sprite;
        let sub = self.units[unit].subunit;
        let found = self.first_image_in_range(sprite, lo, hi).or_else(|| {
            sub.is_some()
                .then(|| self.first_image_in_range(self.units[sub].flingy.sprite, lo, hi))
                .flatten()
        });
        if let Some(i) = found {
            self.end_image(i);
        }
    }

    /// The first image of the sprite, from its head, with an id in `lo..=hi`.
    pub(crate) fn first_image_in_range(&self, sprite: Slot, lo: u16, hi: u16) -> Option<Slot> {
        if sprite.is_none() {
            return None;
        }
        self.sprite_images(sprite)
            .find(|&i| (lo..=hi).contains(&self.images[i].id.0))
    }
}
