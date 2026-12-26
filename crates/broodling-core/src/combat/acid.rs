//! Corrosive Acid (`spells.md` 3.8): the Devourer's effect 0x12 puts acid spores on air units
//! around the hit, and the status tick wears them off (`unit-timers.md` 3.3 row 10, 3.4). The
//! spores' weight on cooldowns and damage is read where those are computed.

use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::ImageId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// The first acid spore overlay; four per size, by `min(count / 2, 3)`.
const ACID_SPORE_OVERLAY: u16 = 0x3da;
const ACID_SPORE_LAST: u16 = 0x3e5;
/// Half the side of the square splashed around the bullet.
const ACID_REACH: i16 = 0x40;
/// The count stops growing here.
const MAX_SPORES: u8 = 9;
/// Status ticks a new spore lasts.
const SPORE_TIMER: u8 = 0x96;

impl Game {
    /// Effect 0x12, after the hit on an unmissed target and unless the bullet is a
    /// hallucination's: `apply_corrosive_acid_at_position(bullet position, bullet player)`,
    /// every unit of the border query `± 64` passed to
    /// `corrosive_acid_area_callback`.
    pub(super) fn corrosive_acid_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        // `unit_position_x(bullet)`: the bullet sprite's position.
        let p = self.sprites[b.flingy.sprite].pos;
        let rect = Rect::new(
            p.x.wrapping_sub(ACID_REACH),
            p.y.wrapping_sub(ACID_REACH),
            p.x.wrapping_add(ACID_REACH),
            p.y.wrapping_add(ACID_REACH),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        for &u in &found {
            let r = &self.units[u];
            if r.player == b.player
                || units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()] & special_ability::BUILDING != 0
                || r.status_flags & status::FLYING == 0
                || r.status_flags & status::INVINCIBLE != 0
                || self.invisible_to(u, b.player)
            {
                continue;
            }
            self.event_spell_hit(u, bullet);
            self.add_acid_spore(u);
        }
        found.clear();
        self.query.give(found);
    }

    /// One more spore (up to 9), the overlay for the new count, and a timer: the first free
    /// one, else the first holding the least.
    fn add_acid_spore(&mut self, unit: Slot) {
        self.wake_unit(unit);
        let e = &mut self.units[unit].effects;
        if e.acid_spore_count < MAX_SPORES {
            e.acid_spore_count += 1;
        }
        self.refresh_acid_spore_overlay(unit);
        let timers = &mut self.units[unit].effects.acid_spores;
        let i = timers.iter().position(|&t| t == 0).unwrap_or_else(|| {
            let least = timers.iter().copied().min().unwrap_or(0);
            timers.iter().position(|&t| t == least).unwrap_or(0)
        });
        timers[i] = SPORE_TIMER;
    }

    /// Unless the unit or its subunit carries exactly the overlay for the count, one overlay in
    /// the acid range goes and that one is added.
    fn refresh_acid_spore_overlay(&mut self, unit: Slot) {
        let id = self.acid_spore_overlay(unit);
        let sprite = self.units[unit].flingy.sprite;
        let sub = self.units[unit].subunit;
        let carried = self.first_image_in_range(sprite, id.0, id.0).is_some()
            || (sub.is_some()
                && self
                    .first_image_in_range(self.units[sub].flingy.sprite, id.0, id.0)
                    .is_some());
        if !carried {
            self.remove_unit_or_subunit_overlay(unit, ACID_SPORE_OVERLAY, ACID_SPORE_LAST);
            self.add_top_overlay_to_subunit_or_self(unit, id);
        }
    }

    /// `step_unit_acid_spore_timers`, the status tick's last row: each running
    /// timer counts down and takes a spore with it as it ends; then the overlay follows the
    /// count, or goes when the last spore did.
    pub(crate) fn acid_spore_tick(&mut self, unit: Slot) {
        let e = &mut self.units[unit].effects;
        let before = e.acid_spore_count;
        for t in &mut e.acid_spores {
            if *t != 0 {
                *t -= 1;
                if *t == 0 {
                    e.acid_spore_count = e.acid_spore_count.wrapping_sub(1);
                }
            }
        }
        if e.acid_spore_count != 0 {
            self.refresh_acid_spore_overlay(unit);
        } else if before != 0 {
            self.remove_unit_or_subunit_overlay(unit, ACID_SPORE_OVERLAY, ACID_SPORE_LAST);
        }
    }

    /// `unit_clear_acid_spores`: with any spores, the count and the nine timers
    /// cleared and the overlay removed.
    pub(super) fn clear_acid_spores(&mut self, unit: Slot) {
        let e = &mut self.units[unit].effects;
        if e.acid_spore_count == 0 {
            return;
        }
        e.acid_spore_count = 0;
        e.acid_spores = [0; 9];
        self.remove_unit_or_subunit_overlay(unit, ACID_SPORE_OVERLAY, ACID_SPORE_LAST);
    }

    /// `unit_reapply_acid_spores`: the overlay for the count, burrowed or not.
    pub(crate) fn reapply_acid_spores(&mut self, unit: Slot) {
        let id = self.acid_spore_overlay(unit);
        self.add_top_overlay_to_subunit_or_self(unit, id);
    }

    /// The overlay for the unit's size and count: `0x3DA + 4 * size + min(count / 2, 3)`.
    fn acid_spore_overlay(&self, unit: Slot) -> ImageId {
        let n = u16::from(self.units[unit].effects.acid_spore_count >> 1).min(3);
        ImageId(ACID_SPORE_OVERLAY + 4 * self.overlay_size_index(unit) + n)
    }
}
