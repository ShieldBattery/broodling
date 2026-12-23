//! Spell explosions of `do_missile_damage` (`weapons.md` 5.2) and the status effects they leave:
//! Irradiate (`spells.md` 2.3, `unit-timers.md` 3.3 to 3.5), EMP Shockwave, Dark Swarm
//! (`spells.md` 3.1), Disruption Web, Plague (`spells.md` 3.2), Consume (`spells.md` 3.4),
//! Parasite, Spawn Broodlings, Restoration (`spells.md` 2.8) and Optical Flare (`spells.md` 2.9);
//! and Feedback's hit.

use super::fire::Hit;
use crate::events::DamageCause;
use crate::finder::Rect;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::unit::{max_energy, status};
use broodling_rules::generated::{units, weapons};
use broodling_rules::special_ability;
use broodling_rules::{ImageId, UnitId};

/// The irradiate weapon: its damage and cooldown give the tick damage and the duration.
const IRRADIATE: usize = 0x22;
const IRRADIATE_OVERLAY: u16 = 0x17c;
/// Half the side of the square searched around an irradiated unit.
const IRRADIATE_SEARCH: i16 = 0xa0;
/// How close (box to box) a unit must be to an irradiated unit to take its damage.
const IRRADIATE_REACH: i32 = 0x20;
const DARK_SWARM: UnitId = UnitId(0xca);
/// The swarm's lifetime in frames.
const DARK_SWARM_TIMER: u16 = 0x384;
const DISRUPTION_WEB: UnitId = UnitId(0x69);
/// The web's lifetime in frames.
const DISRUPTION_WEB_TIMER: u16 = 0x168;
const CONSUME: u8 = 0x10;
/// The EMP weapon: its inner splash radius is the shockwave's reach.
const EMP: usize = 0x21;
/// Feedback's weapon.
const FEEDBACK: u8 = 0x6a;
const OPTICAL_FLARE_OVERLAY: u16 = 0x3d0;
/// The restoration overlays, small to large.
const RESTORATION_OVERLAY: u16 = 0x3c7;
/// The plague weapon: its damage gives the tick damage.
const PLAGUE: usize = 0x3c;
const PLAGUE_OVERLAY: u16 = 0x184;
/// Half the side of the square plagued around the target position.
const PLAGUE_SEARCH: i16 = 0x40;
/// The plague timer, in status ticks.
const PLAGUE_TIMER: u8 = 0x4b;
/// The tick damage's divisor: one more than the timer, so a whole plague deals a little less
/// than the weapon's damage.
const PLAGUE_DIVISOR: u32 = 0x4c;
const BROODLING: UnitId = UnitId(0x28);
/// A Broodling's default death timer (`unit_get_default_death_timer`).
const BROODLING_TIMER: u16 = 0x708;

impl Game {
    /// `unit_is_removed_or_dying`: no sprite, or running Die.
    pub(crate) fn removed_or_dying(&self, u: Slot) -> bool {
        self.units[u].flingy.sprite.is_none() || self.units[u].order.0 == 0
    }

    /// Feedback's hit (`order_feedback`): `do_weapon_damage(t, energy, weapon
    /// 0x6A, divisor 1, direction 1, caster, caster's player)`.
    pub(crate) fn feedback_damage(&mut self, t: Slot, energy: u16, caster: Slot) {
        let hit = Hit {
            weapon: FEEDBACK,
            divisor: 1,
            facing: 1,
            attacker: caster,
            player: self.units[caster].player,
        };
        self.do_weapon_damage(t, u32::from(energy), hit);
    }

    /// Effect 0x15, `apply_optical_flare(target, player)` when the target is
    /// alive: a hallucination dies; anything else is blinded by the bullet's player, takes the
    /// flare overlay, and vision is recomputed on the next object step.
    pub(super) fn optical_flare_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        let t = b.target.unit;
        if t.is_none() || self.removed_or_dying(t) {
            return;
        }
        self.event_spell_hit(t, bullet);
        if self.units[t].status_flags & status::HALLUCINATION != 0 {
            return self.kill_unit(t);
        }
        // `unit_add_blinding_player`; the sound is local.
        self.units[t].blind |= (1u32 << (u32::from(b.player) % 32)) as u8;
        let s = self.overlay_size_index(t);
        self.add_top_overlay_to_subunit_or_self(t, ImageId(OPTICAL_FLARE_OVERLAY + s));
        self.countdowns.vision.force_refresh();
    }

    /// Effect 6 when the target is alive: `unit_add_parasiting_player`, the
    /// bullet's player joins the target's parasite mask; then, with a parent, the computer AI
    /// hook `ai_unit_was_hit(target, parent, 0, 0)`, which does nothing for a human's unit. The
    /// sound is local.
    pub(super) fn parasite_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        let t = b.target.unit;
        if t.is_none() || self.removed_or_dying(t) {
            return;
        }
        self.event_spell_hit(t, bullet);
        self.units[t].parasites |= (1u32 << (u32::from(b.player) % 32)) as u8;
        if b.parent.is_some() {
            self.ai_unit_was_hit(t, b.parent, false, false);
        }
    }

    /// Effect 9: the target, if alive, is irradiated (the sound draws nothing).
    pub(super) fn irradiate_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        let t = b.target.unit;
        if t.is_none() || self.removed_or_dying(t) {
            return;
        }
        self.event_spell_hit(t, bullet);
        self.apply_irradiate(t, b.parent, b.player);
    }

    /// `apply_irradiate`: the overlay only on a fresh, unburrowed target; the
    /// credit and the timer always.
    fn apply_irradiate(&mut self, t: Slot, source: Slot, player: u8) {
        self.wake_unit(t);
        let u = &self.units[t];
        if u.effects.irradiate == 0 && u.status_flags & status::BURROWED == 0 {
            let s = self.overlay_size_index(t);
            self.add_top_overlay_to_subunit_or_self(t, ImageId(IRRADIATE_OVERLAY + s));
        }
        let e = &mut self.units[t].effects;
        e.irradiated_by = source;
        e.irradiate = weapons::WEAPON_COOLDOWN[IRRADIATE];
        e.irradiate_player = player;
        self.units.note_ref(source);
    }

    /// `unit_reapply_irradiate`: a unit weapon 0x22 can no longer target loses
    /// the timer and the credit (not the player); otherwise the overlay is added again unless
    /// burrowed.
    pub(crate) fn reapply_irradiate(&mut self, unit: Slot) {
        if !self.weapon_can_target(IRRADIATE, unit) {
            let e = &mut self.units[unit].effects;
            e.irradiate = 0;
            e.irradiated_by = Slot::NONE;
            return;
        }
        if self.units[unit].status_flags & status::BURROWED == 0 {
            let s = self.overlay_size_index(unit);
            self.add_top_overlay_to_subunit_or_self(unit, ImageId(IRRADIATE_OVERLAY + s));
        }
    }

    /// The irradiate row of the status tick: decrement, damage, then expire at 0.
    pub(crate) fn irradiate_tick(&mut self, unit: Slot) {
        if self.units[unit].effects.irradiate == 0 {
            return;
        }
        self.units[unit].effects.irradiate -= 1;
        self.irradiate_damage_tick(unit);
        if self.units[unit].effects.irradiate == 0 {
            // `unit_expire_irradiate`.
            self.remove_unit_or_subunit_overlay(unit, IRRADIATE_OVERLAY, IRRADIATE_OVERLAY + 2);
            let e = &mut self.units[unit].effects;
            e.irradiated_by = Slot::NONE;
            e.irradiate_player = 8;
        }
    }

    /// `apply_irradiate_damage_tick`: a burrowed unit hurts only itself; a loaded
    /// one every passenger of its transport, slot by slot (`unit_has_loaded_unit_matching`),
    /// with no distance; otherwise the border query of half-size 160 around it, in
    /// its order.
    fn irradiate_damage_tick(&mut self, unit: Slot) {
        if self.units[unit].status_flags & status::BURROWED != 0 {
            return self.irradiate_damage(unit, unit);
        }
        if self.units[unit].status_flags & status::LOADED != 0 {
            let t = self.units[unit].connected;
            if t.is_none() {
                return;
            }
            let n = usize::from(units::SPACE_PROVIDED[self.units[t].unit_id.index()]);
            for i in 0..n {
                // Each slot read as it is reached: a passenger killed by an earlier one is gone.
                let p = self.passenger(t, i);
                if p.is_some() {
                    self.irradiate_damage(p, unit);
                }
            }
            return;
        }
        let p = self.unit_pos(unit);
        let rect = Rect::new(
            p.x.wrapping_sub(IRRADIATE_SEARCH),
            p.y.wrapping_sub(IRRADIATE_SEARCH),
            p.x.wrapping_add(IRRADIATE_SEARCH),
            p.y.wrapping_add(IRRADIATE_SEARCH),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        for &u in &found {
            self.irradiate_damage(u, unit);
        }
        found.clear();
        self.query.give(found);
    }

    /// `irradiate_damage_callback(u, irradiated)`: an organic non-building that is
    /// not a Larva, Egg or Lurker Egg, not burrowed unless it is the irradiated unit, and within
    /// 32 of it unless that is loaded, takes `(damage << 8) / cooldown` of weapon 0x22, credited
    /// as the irradiate was.
    fn irradiate_damage(&mut self, u: Slot, irradiated: Slot) {
        let t = &self.units[u];
        let flags = units::SPECIAL_ABILITY_FLAGS[t.unit_id.index()];
        if flags & special_ability::ORGANIC_UNIT == 0
            || flags & special_ability::BUILDING != 0
            || matches!(t.unit_id.0, 0x23 | 0x24 | 0x61)
            || (t.status_flags & status::BURROWED != 0 && u != irradiated)
            || (self.units[irradiated].status_flags & status::LOADED == 0
                && !self.units_within(irradiated, u, IRRADIATE_REACH))
        {
            return;
        }
        let e = self.units[irradiated].effects;
        let amount = (u32::from(self.weapon_damage(IRRADIATE)) << 8)
            / u32::from(weapons::WEAPON_COOLDOWN[IRRADIATE]);
        let hit = Hit {
            weapon: IRRADIATE as u8,
            divisor: 1,
            facing: 0,
            attacker: e.irradiated_by,
            player: e.irradiate_player,
        };
        self.do_weapon_damage(u, amount, hit);
    }

    /// Effect 8, `apply_emp_shockwave_at_position(x, y, parent)` at the bullet's
    /// sprite position: the border query whose half-size is weapon 0x21's inner
    /// splash radius, left and top clamped to 0 or else right and bottom to the map; every unit
    /// but the parent and its subunit, a hallucination dying, anything else not in stasis losing
    /// its energy and shields.
    pub(super) fn emp_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        let p = if b.flingy.sprite.is_some() {
            self.sprites[b.flingy.sprite].pos
        } else {
            b.flingy.position
        };
        let r = weapons::INNER_SPLASH_RADIUS[EMP] as i16;
        let (mw, mh) = self.map_size;
        let mut rect = Rect::new(
            p.x.wrapping_sub(r),
            p.y.wrapping_sub(r),
            p.x.wrapping_add(r),
            p.y.wrapping_add(r),
        );
        if rect.left >= 0 {
            rect.right = rect.right.min(mw as i16);
        } else {
            rect.left = 0;
        }
        if rect.top >= 0 {
            rect.bottom = rect.bottom.min(mh as i16);
        } else {
            rect.top = 0;
        }
        let source = b.parent;
        let source_sub = if source.is_some() {
            self.units[source].subunit
        } else {
            Slot::NONE
        };
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        for &u in &found {
            if u == source || (source.is_some() && u == source_sub) {
                continue;
            }
            self.event_spell_hit(u, bullet);
            if self.units[u].status_flags & status::HALLUCINATION != 0 {
                self.kill_unit(u);
            } else if self.units[u].effects.stasis == 0 {
                self.wake_unit(u);
                let t = &mut self.units[u];
                t.energy = 0;
                t.shields = 0;
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// Effect 0xD, `create_dark_swarm_at_position`: a neutral swarm at the
    /// bullet's target position, clamped to the map, for 900 frames.
    pub(super) fn dark_swarm_effect(&mut self, bullet: Slot) {
        self.create_field_unit(bullet, DARK_SWARM, DARK_SWARM_TIMER);
    }

    /// Effect 0x11, `create_disruption_web_at_position` (`spells-protoss.md` 1.5):
    /// the same with a web for 360 frames.
    pub(super) fn disruption_web_effect(&mut self, bullet: Slot) {
        self.create_field_unit(bullet, DISRUPTION_WEB, DISRUPTION_WEB_TIMER);
    }

    /// A neutral field unit at the bullet's target position clamped to the map: no unit
    /// collision, elevation 0xB, completed in place, and a death timer.
    fn create_field_unit(&mut self, bullet: Slot, id: UnitId, timer: u16) {
        let p = self.clamp_to_map(id, self.bullets[bullet].target.pos);
        // A failure shows an error to the caster's player and nothing else.
        let Some(s) = self.create_unit(id, p.x, p.y, 11) else {
            return;
        };
        self.event_created_by(s, self.bullets[bullet].parent);
        self.units[s].status_flags |= status::NO_COLLIDE;
        let sprite = self.units[s].flingy.sprite;
        self.set_sprite_elevation(sprite, 0xb);
        self.complete_unit_without_placement(s);
        self.shorten_death_timer(s, timer);
    }

    /// Effect 7 when the parent and the target are alive, `spawn_broodlings(caster, target)`
    /// (`spells.md` 3.6): unless the target is a hallucination two Broodlings,
    /// each at the first point the Broodling fits or else where the caster could be placed near
    /// it, the second starting 4 pixels further; then the target dies, credited to the caster.
    pub(super) fn spawn_broodlings_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        let (caster, t) = (b.parent, b.target.unit);
        if caster.is_none() || t.is_none() || self.removed_or_dying(t) {
            return;
        }
        // The computer AI hook comes first, whatever the caster's state.
        self.ai_unit_was_hit(t, caster, true, false);
        if self.removed_or_dying(caster) || self.removed_or_dying(t) {
            return;
        }
        self.event_spell_hit(t, bullet);
        if self.units[t].status_flags & status::HALLUCINATION == 0 {
            let tp = self.unit_pos(t);
            let mut p = Point::new(tp.x.wrapping_sub(2), tp.y.wrapping_sub(2));
            for _ in 0..2 {
                if !self.unit_type_fits_at(BROODLING, p.x, p.y) {
                    let bounds = Rect::new(
                        p.x.wrapping_sub(32),
                        p.y.wrapping_sub(32),
                        p.x.wrapping_add(32),
                        p.y.wrapping_add(32),
                    );
                    match self.find_placement_near_point_in(caster, p, Some(bounds), false) {
                        Some(out) => p = out,
                        None => {
                            p = Point::new(p.x.wrapping_add(4), p.y.wrapping_add(4));
                            continue;
                        }
                    }
                }
                let at = self.clamp_to_map(BROODLING, p);
                let player = self.units[caster].player;
                // A failure shows an error to the caster's player and nothing else.
                if let Some(u) = self.create_unit(BROODLING, at.x, at.y, player) {
                    self.event_created_by(u, caster);
                    self.complete_unit_without_placement(u);
                    self.shorten_death_timer(u, BROODLING_TIMER);
                    // A caster with AI hands each Broodling to its AI as one it trained.
                    if self.unit_ai(caster) != crate::ai::UnitAi::None {
                        self.add_ai_to_trained_unit(caster, u);
                    }
                }
                p = Point::new(p.x.wrapping_add(4), p.y.wrapping_add(4));
            }
        }
        let player = self.units[caster].player;
        self.record_unit_death(t, player);
        self.event_killed_by(t, caster, player);
        self.kill_unit(t);
        self.increment_kills(caster);
    }

    /// Effect 0xB, `apply_plague_at_position(x, y, parent)` at the bullet's target
    /// position: the border query of half-size 64, unclamped. `plague_area_callback`
    /// plagues every unit but the parent that is neither invincible nor burrowed,
    /// then, with a parent, the unit is hit by it (reveal on).
    pub(super) fn plague_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        let p = b.target.pos;
        let rect = Rect::new(
            p.x.wrapping_sub(PLAGUE_SEARCH),
            p.y.wrapping_sub(PLAGUE_SEARCH),
            p.x.wrapping_add(PLAGUE_SEARCH),
            p.y.wrapping_add(PLAGUE_SEARCH),
        );
        let source = b.parent;
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        for &u in &found {
            if u == source
                || self.units[u].status_flags & (status::INVINCIBLE | status::BURROWED) != 0
            {
                continue;
            }
            self.event_spell_hit(u, bullet);
            self.apply_plague(u);
            if source.is_some() {
                self.unit_was_hit(u, source, true);
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// `apply_plague`: the overlay only on a fresh, unburrowed unit; the timer
    /// always.
    fn apply_plague(&mut self, unit: Slot) {
        self.wake_unit(unit);
        let u = &self.units[unit];
        if u.effects.plague == 0 && u.status_flags & status::BURROWED == 0 {
            let s = self.overlay_size_index(unit);
            self.add_top_overlay_to_subunit_or_self(unit, ImageId(PLAGUE_OVERLAY + s));
        }
        self.units[unit].effects.plague = PLAGUE_TIMER;
    }

    /// `unit_reapply_plague`: `apply_plague` from a zero timer, the timer kept.
    pub(crate) fn reapply_plague(&mut self, unit: Slot) {
        let timer = self.units[unit].effects.plague;
        self.units[unit].effects.plague = 0;
        self.apply_plague(unit);
        self.units[unit].effects.plague = timer;
    }

    /// The plague row of the status tick: decrement, damage, then expire at 0.
    pub(crate) fn plague_tick(&mut self, unit: Slot) {
        if self.units[unit].effects.plague == 0 {
            return;
        }
        self.units[unit].effects.plague -= 1;
        // `apply_plague_damage_tick`: `(damage << 8) / 76` of weapon 0x3C, only
        // while the hp stay above it, so it never kills; no attacker and player -1.
        let amount = (u32::from(self.weapon_damage(PLAGUE)) << 8) / PLAGUE_DIVISOR;
        let u = &self.units[unit];
        if u.status_flags & status::INVINCIBLE == 0 && u.flingy.hp > amount as i32 {
            self.damage_unit(unit, amount, Slot::NONE, 0xff, true, DamageCause::Plague);
        }
        if self.units[unit].effects.plague == 0 {
            self.expire_plague(unit);
        }
    }

    /// `unit_expire_plague`: the overlay goes and the timer is cleared.
    fn expire_plague(&mut self, unit: Slot) {
        self.remove_unit_or_subunit_overlay(unit, PLAGUE_OVERLAY, PLAGUE_OVERLAY + 2);
        self.units[unit].effects.plague = 0;
    }

    /// Effect 0x10 when the target is alive (after a local sound): `restore_unit`.
    /// A hallucination dies. Anything else takes the restoration overlay, burrowed or not, and
    /// loses its parasites, blindness, ensnare, plague, irradiate, lockdown, maelstrom and acid
    /// spores, each ending in that order as it would on its own.
    pub(super) fn restoration_effect(&mut self, bullet: Slot) {
        let t = self.bullets[bullet].target.unit;
        if t.is_none() || self.removed_or_dying(t) {
            return;
        }
        self.event_spell_hit(t, bullet);
        if self.units[t].status_flags & status::HALLUCINATION != 0 {
            return self.kill_unit(t);
        }
        let s = self.overlay_size_index(t);
        self.add_top_overlay_to_subunit_or_self(t, ImageId(RESTORATION_OVERLAY + s));
        let u = &mut self.units[t];
        u.parasites = 0;
        // `unit_clear_blindness`: the mask only; vision is not refreshed here.
        u.blind = 0;
        if u.ensnare_timer != 0 {
            self.expire_ensnare(t);
        }
        if self.units[t].effects.plague != 0 {
            self.expire_plague(t);
        }
        if self.units[t].effects.irradiate != 0 {
            self.remove_unit_or_subunit_overlay(t, IRRADIATE_OVERLAY, IRRADIATE_OVERLAY + 2);
            let e = &mut self.units[t].effects;
            e.irradiate = 0;
            e.irradiated_by = Slot::NONE;
            e.irradiate_player = 8;
        }
        if self.units[t].effects.lockdown != 0 {
            self.units[t].effects.lockdown = 0;
            self.expire_lockdown(t);
        }
        if self.units[t].effects.maelstrom != 0 {
            self.units[t].effects.maelstrom = 0;
            self.expire_maelstrom(t);
        }
        self.clear_acid_spores(t);
    }

    /// Effect 0xE, `consume_unit(caster, target)` when both are alive: a valid
    /// target dies, and unless a hallucination gives the caster 50 energy up to its maximum.
    pub(super) fn consume_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        let (caster, t) = (b.parent, b.target.unit);
        if caster.is_none()
            || t.is_none()
            || self.removed_or_dying(caster)
            || self.removed_or_dying(t)
        {
            return;
        }
        let p = self.unit_pos(t);
        if !self.check_tech_targeting(caster, CONSUME, t, p) {
            return;
        }
        self.event_spell_hit(t, bullet);
        let player = self.units[caster].player;
        self.record_unit_death(t, player);
        self.event_killed_by(t, caster, player);
        self.event_cause(t, crate::events::Cause::Consumed);
        self.kill_unit(t);
        if self.units[t].status_flags & status::HALLUCINATION != 0 {
            return;
        }
        let c = &self.units[caster];
        let max = max_energy(c.unit_id, |up| self.players.upgrade_level(c.player, up));
        let energy = (u32::from(c.energy) + 0x3200).min(u32::from(max));
        self.units[caster].energy = energy as u16;
    }
}
