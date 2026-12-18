//! Cloaking and detection (`vision.md` 1.8, 1.9; `sprites.md` 6.3, 6.4, 8.3): the invisibility
//! effects and the invisible list, cloaking and decloaking a unit, the per-player detection
//! status and what losing detection clears.

use crate::finder::Rect;
use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::orders::id as order;
use crate::unit::{NOT_COMPUTED, status};
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// Half the side of the square searched for detectors.
const DETECTOR_SEARCH: i16 = 0x160;
/// A landed building's detection range.
const BUILDING_DETECTION_RANGE: i32 = 224;
/// The secondary order wait set after each detection recompute.
const DETECTION_PERIOD: u8 = 30;

impl Game {
    /// `unit_add_invisibility_effect`: one more effect this frame; a unit not yet
    /// cloaked that had none joins the head of the invisible list. The game tests only the
    /// `next` link for "already listed", so it would relink a listed tail; no stock path gets a
    /// listed unit here without the cloak flag, and that case is reported.
    pub(crate) fn add_invisibility_effect(&mut self, unit: Slot) {
        self.wake_unit(unit);
        self.units.wake_mover(unit);
        let u = &mut self.units[unit];
        let old = u.invisibility_effects;
        u.invisibility_effects = old.wrapping_add(1);
        if old != 0 || u.status_flags & status::REQUIRES_DETECTOR != 0 {
            return;
        }
        if self.units.invisible_links[unit.index()].next.is_some() {
            return;
        }
        if self.on_invisible_list(unit) {
            return self.mark_inexact(Inexact::Unsupported("relinking a listed invisible unit"));
        }
        let u = &mut self.units;
        u.invisible.push_head(&mut u.invisible_links, unit);
    }

    fn on_invisible_list(&self, unit: Slot) -> bool {
        self.units.invisible.head() == unit
            || self.units.invisible_links[unit.index()].prev.is_some()
    }

    /// `unit_leave_invisible_list_if_uncounted`: with no effect this frame the
    /// unit leaves the list (if on it) and loses the passive cloak flag. True if it had none.
    pub(crate) fn leave_invisible_list_if_uncounted(&mut self, unit: Slot) -> bool {
        if self.units[unit].invisibility_effects != 0 {
            return false;
        }
        if self.on_invisible_list(unit) {
            let u = &mut self.units;
            u.invisible.unlink(&mut u.invisible_links, unit);
        }
        self.units[unit].status_flags &= !status::PASSIVELY_CLOAKED;
        true
    }

    /// `refresh_invisible_unit_cloak_states` (kernel pass 11): the invisible list
    /// from the head, the next unit read before each step.
    pub(crate) fn refresh_invisible_units(&mut self) {
        let mut cur = self.units.invisible.head();
        while let Some(unit) = cur.get() {
            cur = self.units.invisible_links[unit.index()].next;
            // Its cloak flags may change here.
            self.wake_unit(unit);
            if self.leave_invisible_list_if_uncounted(unit) {
                self.decloak_unit(unit);
                continue;
            }
            let u = &mut self.units[unit];
            if u.status_flags & status::BURROWED == 0
                && u.secondary_order == order::CLOAK
                && u.invisibility_effects == 1
                && u.status_flags & status::PASSIVELY_CLOAKED != 0
            {
                u.status_flags &= !status::PASSIVELY_CLOAKED;
            }
            if self.units[unit].status_flags & status::REQUIRES_DETECTOR == 0 {
                self.cloak_unit(unit);
            }
        }
    }

    /// `unit_set_cloaked`: cloaked at once, with no fade, unless it already
    /// is: the Cloak secondary order and its detection to be computed, `update_cloak_state` not
    /// called. For a map unit placed cloaked or burrowed (`map-settings.md` 3), and a unit the
    /// computer AI creates with a cloaking tech its owner may use.
    pub(crate) fn unit_set_cloaked(&mut self, unit: Slot) {
        self.units.wake_mover(unit);
        if self.units[unit].status_flags & status::REQUIRES_DETECTOR != 0 {
            return;
        }
        self.add_invisibility_effect(unit);
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.set_unit_images_draw_function(sprite, 3, 0, 0);
        }
        self.units[unit].status_flags |= status::INVISIBILITY;
        self.set_secondary_order(unit, order::CLOAK);
        self.units[unit].detection_status = NOT_COMPUTED;
    }

    /// `cloak_unit`. A unit above ground starts its images' cloak and needs
    /// detection at once (its second flag comes when the images finish, `sprites.md` 6.3); a
    /// burrowed one is cloaked outright and takes the Cloak secondary order. Either way its
    /// detection is recomputed and the next recompute is 30 frames away.
    pub(crate) fn cloak_unit(&mut self, unit: Slot) {
        self.units.wake_mover(unit);
        let flags = self.units[unit].status_flags;
        if flags & status::BURROWED == 0 {
            self.start_cloak(unit);
            let sub = self.units[unit].subunit;
            if sub.is_some() {
                self.start_cloak(sub);
            }
        } else if flags & status::REQUIRES_DETECTOR == 0 {
            self.add_invisibility_effect(unit);
            let sprite = self.units[unit].flingy.sprite;
            if sprite.is_some() {
                self.set_unit_images_draw_function(sprite, 3, 0, 0);
            }
            self.units[unit].status_flags |= status::INVISIBILITY;
            self.set_secondary_order(unit, order::CLOAK);
            self.units[unit].detection_status = NOT_COMPUTED;
        }
        self.update_cloak_state(unit, false);
        self.units[unit].secondary_order_wait = DETECTION_PERIOD;
    }

    fn start_cloak(&mut self, unit: Slot) {
        self.units.wake_mover(unit);
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.start_cloak_images(sprite);
        }
        let u = &mut self.units[unit];
        u.status_flags = (u.status_flags & !status::CLOAKED) | status::REQUIRES_DETECTOR;
        u.detection_status = NOT_COMPUTED;
    }

    /// `decloak_unit`. A burrowed unit is shown at once; any other starts its
    /// images' decloak and stays invisible until they finish. Detection is left as it was.
    pub(crate) fn decloak_unit(&mut self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        if self.units[unit].status_flags & status::BURROWED != 0 {
            if sprite.is_some() {
                self.reset_image_draw_functions(sprite);
                self.show_uncloakable_images(sprite);
            }
            self.units[unit].status_flags &= !status::INVISIBILITY;
            return;
        }
        self.start_decloak(unit);
        let sub = self.units[unit].subunit;
        if sub.is_some() {
            self.start_decloak(sub);
        }
    }

    fn start_decloak(&mut self, unit: Slot) {
        self.units.wake_mover(unit);
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.start_decloak_images(sprite);
        }
        let u = &mut self.units[unit];
        u.status_flags = (u.status_flags & !status::REQUIRES_DETECTOR) | status::CLOAKED;
    }

    /// Pass 8's detection cadence for a unit with invisibility flags: the effect count is
    /// zeroed, then the secondary order wait counts down, recomputing detection at 0.
    pub(crate) fn step_cloak_wait(&mut self, unit: Slot) {
        let u = &mut self.units[unit];
        u.invisibility_effects = 0;
        if u.secondary_order_wait == 0 {
            self.update_cloak_state(unit, false);
            self.units[unit].secondary_order_wait = DETECTION_PERIOD;
        } else {
            u.secondary_order_wait -= 1;
        }
    }

    /// `update_cloak_state(unit, force)`: recompute which players detect the
    /// unit. Players who lost it forget it; the local view's draw functions follow.
    pub(crate) fn update_cloak_state(&mut self, unit: Slot, force: bool) {
        let new = self.detection_mask(unit);
        let old = self.units[unit].detection_status;
        if old == new && !force {
            return;
        }
        let old = if old == NOT_COMPUTED {
            !new & 0xff
        } else {
            old
        };
        let changed = old ^ new;
        self.units[unit].detection_status = new;
        let lost = !new & changed;
        if lost != 0 {
            self.clear_references_for_players(unit, lost);
        }
        let local = u32::from(self.local_visions);
        if changed & local == 0 && !force {
            return;
        }
        if self.viewer_start_unknown {
            self.mark_inexact(crate::game::Inexact::Unsupported(
                "a cloaked unit placed while the replay's local player is unknown",
            ));
        }
        let detected = self.units[unit].detection_status & local != 0;
        let sub = self.units[unit].subunit;
        for u in [unit, sub] {
            if u.is_none() {
                continue;
            }
            let sprite = self.units[u].flingy.sprite;
            if sprite.is_none() {
                continue;
            }
            if detected {
                self.draw_detected(sprite);
            } else {
                // Leaving the local selection and losing the selection circle are local.
                self.draw_undetected(sprite);
            }
        }
    }

    /// The players that detect the unit now (vision.md 1.8 steps 1 to 3).
    fn detection_mask(&mut self, unit: Slot) -> u32 {
        let u = &self.units[unit];
        let e = &u.effects;
        // `unit_has_revealing_status_effect`, and a flag carrier.
        if e.matrix_absorb != 0
            || e.lockdown != 0
            || e.maelstrom != 0
            || e.irradiate != 0
            || u.ensnare_timer != 0
            || e.stasis != 0
            || e.plague != 0
            || e.acid_spore_count != 0
            || self.carries_flag(unit)
        {
            return 0xff;
        }
        let p = u.flingy.position;
        let rect = Rect::new(
            p.x.wrapping_sub(DETECTOR_SEARCH),
            p.y.wrapping_sub(DETECTOR_SEARCH),
            p.x.wrapping_add(DETECTOR_SEARCH),
            p.y.wrapping_add(DETECTOR_SEARCH),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let mut mask = 0;
        for &d in &found {
            mask |= self.detected_by(d, unit);
        }
        found.clear();
        self.query.give(found);
        let mut cur = self.units.revealers.head();
        while let Some(d) = cur.get() {
            cur = self.units.links[d.index()].next;
            mask |= self.detected_by(d, unit);
        }
        let u = &self.units[unit];
        let vision = &self.players.shared_vision;
        let parasites = u32::from(u.parasites);
        mask |= 1 << u.player | vision[usize::from(u.player)] | parasites;
        for (k, v) in vision.iter().enumerate() {
            if parasites & 1 << k != 0 {
                mask |= v;
            }
        }
        mask
    }

    /// `detector_reveal_unit_callback`: the players `d` makes detect `unit`, or 0.
    fn detected_by(&self, d: Slot, unit: Slot) -> u32 {
        let du = &self.units[d];
        if d == unit || du.status_flags & status::HALLUCINATION != 0 || !self.active_detector(d) {
            return 0;
        }
        let sprite = self.units[unit].flingy.sprite;
        let seen = sprite.is_some()
            && du.player < 8
            && self.sprites[sprite].visibility & 1 << du.player != 0;
        if !seen {
            return 0;
        }
        let range = if du.status_flags & status::GROUNDED_BUILDING != 0 {
            BUILDING_DETECTION_RANGE
        } else {
            i32::from(self.unit_sight_range(d)) << 5
        };
        if !self.units_within(d, unit, range) {
            return 0;
        }
        self.players.shared_vision[usize::from(du.player)]
            | u32::from(du.parasites)
            | 1 << du.player
    }

    /// `unit_is_active_detector`.
    pub(crate) fn active_detector(&self, d: Slot) -> bool {
        let u = &self.units[d];
        units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::DETECTOR != 0
            && u.status_flags & status::COMPLETED != 0
            && u.status_flags & status::DISABLED == 0
            && u.effects.lockdown == 0
            && u.effects.stasis == 0
            && u.effects.maelstrom == 0
            && u.blind == 0
    }

    /// `clear_unit_references_for_player_mask`: each player in `mask`, in
    /// increasing order, has every unit of its list forget `unit`.
    fn clear_references_for_players(&mut self, unit: Slot, mask: u32) {
        for p in 0..12u8 {
            if mask & 1 << p == 0 {
                continue;
            }
            let mut cur = self.units.players[usize::from(p)].head();
            while let Some(u) = cur.get() {
                cur = self.units.player_links[u.index()].next;
                self.clear_references_to(u, unit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::list::Slot;
    use crate::unit::status;

    #[test]
    fn effects_link_at_the_head_and_an_uncounted_unit_leaves() {
        let mut g = crate::testkit::game();
        let (a, b) = (Slot::new(3), Slot::new(5));
        g.add_invisibility_effect(a);
        g.add_invisibility_effect(b);
        g.add_invisibility_effect(b);
        let listed: Vec<_> = g.units.invisible.iter(&g.units.invisible_links).collect();
        assert_eq!(listed, [b, a], "newest at the head, each once");
        assert_eq!(g.units[b].invisibility_effects, 2);

        g.units[a].status_flags |= status::PASSIVELY_CLOAKED;
        assert!(!g.leave_invisible_list_if_uncounted(a), "still counted");
        g.units[a].invisibility_effects = 0;
        assert!(g.leave_invisible_list_if_uncounted(a));
        assert_eq!(g.units[a].status_flags & status::PASSIVELY_CLOAKED, 0);
        let listed: Vec<_> = g.units.invisible.iter(&g.units.invisible_links).collect();
        assert_eq!(listed, [b]);
    }

    #[test]
    fn a_cloaked_unit_is_counted_but_not_listed() {
        let mut g = crate::testkit::game();
        let a = Slot::new(2);
        g.units[a].status_flags |= status::REQUIRES_DETECTOR;
        g.add_invisibility_effect(a);
        assert_eq!(g.units[a].invisibility_effects, 1);
        assert!(g.units.invisible.is_empty());
    }
}
