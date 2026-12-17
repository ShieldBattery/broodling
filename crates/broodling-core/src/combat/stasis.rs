//! Stasis Field (`spells-protoss.md` 1.3, `unit-timers.md` 3.4), Ensnare (`spells.md` 3.3) and
//! the disable shared with lockdown and maelstrom (`spells-protoss.md` 1.1): `disable_unit` and
//! the disable end.

use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::{orders, units};
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;
use broodling_rules::{ImageId, OrderId, SpriteId};

/// The field's lone sprite.
const STASIS_SPRITE: SpriteId = SpriteId(0x169);
/// The stasis overlays, small to large.
const STASIS_OVERLAY: u16 = 0x16d;
/// The ensnare overlays, small to large.
const ENSNARE_OVERLAY: u16 = 0x180;
/// The ensnare cloud's lone sprite.
const ENSNARE_SPRITE: SpriteId = SpriteId(0x16c);
/// Status ticks of a new ensnare.
const ENSNARE_TIMER: u8 = 0x4b;
/// Half the side of the square ensnared.
const ENSNARE_REACH: i16 = 0x40;
/// Status ticks of a new stasis.
const STASIS_TIMER: u8 = 0x83;
/// Half the side of the square the field covers.
const STASIS_REACH: i16 = 0x30;
const INTERCEPTOR_RETURN: OrderId = OrderId(0x45);

impl Game {
    /// Effect 0xC, `apply_stasis_field_at_position(x, y, caster)`, for a stored
    /// target position other than (0, 0): the field's lone sprite, then every unit
    /// of the border query `± 48` that is not the caster, invincible (so not already in stasis),
    /// a building or burrowed is put in stasis (`stasis_field_area_callback`).
    pub(super) fn stasis_field_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        let p = b.target.pos;
        if p.x == 0 && p.y == 0 {
            return;
        }
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        if let Some(s) = self.create_lone_sprite(STASIS_SPRITE, x, y, 0) {
            self.sprites[s].elevation = 0x11;
            self.update_visibility_point(s);
        }
        let rect = Rect::new(
            p.x.wrapping_sub(STASIS_REACH),
            p.y.wrapping_sub(STASIS_REACH),
            p.x.wrapping_add(STASIS_REACH),
            p.y.wrapping_add(STASIS_REACH),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        for &u in &found {
            let f = self.units[u].status_flags;
            let building = units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()]
                & special_ability::BUILDING;
            if u == b.parent || f & (status::INVINCIBLE | status::BURROWED) != 0 || building != 0 {
                continue;
            }
            self.event_spell_hit(u, bullet);
            self.apply_stasis(u, STASIS_TIMER);
        }
        found.clear();
        self.query.give(found);
    }

    /// `unit_apply_stasis(unit, duration)`: a fresh stasis adds the overlay and
    /// makes the unit invincible; the timer keeps the larger value; then `disable_unit`.
    fn apply_stasis(&mut self, unit: Slot, duration: u8) {
        self.wake_unit(unit);
        if self.units[unit].effects.stasis == 0 {
            let s = self.overlay_size_index(unit);
            self.add_top_overlay_to_subunit_or_self(unit, ImageId(STASIS_OVERLAY + s));
            self.units[unit].status_flags |= status::INVINCIBLE;
        }
        let e = &mut self.units[unit].effects;
        e.stasis = e.stasis.max(duration);
        self.disable_unit(unit);
    }

    /// `unit_reapply_status_effects`, after a type change, an unburrow and the
    /// like: each active effect in the game's order.
    pub(crate) fn reapply_status_effects(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let e = u.effects;
        if e.matrix != 0 {
            self.reapply_defensive_matrix(unit);
        }
        if e.lockdown != 0 {
            self.reapply_lockdown(unit);
        }
        if self.units[unit].effects.maelstrom != 0 {
            self.reapply_maelstrom(unit);
        }
        if self.units[unit].effects.irradiate != 0 {
            self.reapply_irradiate(unit);
        }
        if self.units[unit].ensnare_timer != 0 {
            self.reapply_ensnare(unit);
        }
        let stasis = self.units[unit].effects.stasis;
        if stasis != 0 {
            // `unit_reapply_stasis`.
            self.units[unit].effects.stasis = 0;
            self.apply_stasis(unit, stasis);
        }
        if self.units[unit].effects.plague != 0 {
            self.reapply_plague(unit);
        }
        if self.units[unit].effects.acid_spore_count != 0 {
            self.reapply_acid_spores(unit);
        }
    }

    /// Effect 0xA, `apply_ensnare_at_position(bullet position, parent)`: the lone
    /// sprite (player 0, elevation 0x13), then every unit of the border query `± 64` that is not
    /// the source, a building, invincible or burrowed is ensnared (`ensnare_area_callback`),
    /// allies and air units included.
    pub(super) fn ensnare_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        // `unit_position_x(bullet)`: the bullet sprite's position.
        let p = self.sprites[b.flingy.sprite].pos;
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        if let Some(s) = self.create_lone_sprite(ENSNARE_SPRITE, x, y, 0) {
            self.set_sprite_elevation(s, 0x13);
            self.update_visibility_point(s);
        }
        let rect = Rect::new(
            p.x.wrapping_sub(ENSNARE_REACH),
            p.y.wrapping_sub(ENSNARE_REACH),
            p.x.wrapping_add(ENSNARE_REACH),
            p.y.wrapping_add(ENSNARE_REACH),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        for &u in &found {
            let f = self.units[u].status_flags;
            let building = units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()]
                & special_ability::BUILDING;
            if u == b.parent || f & (status::INVINCIBLE | status::BURROWED) != 0 || building != 0 {
                continue;
            }
            self.event_spell_hit(u, bullet);
            self.apply_ensnare(u);
        }
        found.clear();
        self.query.give(found);
    }

    /// `apply_ensnare`: the overlay only on a fresh, unburrowed unit; the timer
    /// to 75 and the speed recomputed always.
    fn apply_ensnare(&mut self, unit: Slot) {
        self.wake_unit(unit);
        let u = &self.units[unit];
        if u.ensnare_timer == 0 && u.status_flags & status::BURROWED == 0 {
            let s = self.overlay_size_index(unit);
            self.add_top_overlay_to_subunit_or_self(unit, ImageId(ENSNARE_OVERLAY + s));
        }
        self.units[unit].ensnare_timer = ENSNARE_TIMER;
        self.update_unit_speed(unit);
    }

    /// `unit_reapply_ensnare`: the overlay again unless burrowed, and the speed
    /// recomputed as if freshly ensnared; the timer is kept.
    fn reapply_ensnare(&mut self, unit: Slot) {
        let timer = self.units[unit].ensnare_timer;
        self.units[unit].ensnare_timer = 0;
        if self.units[unit].status_flags & status::BURROWED == 0 {
            let s = self.overlay_size_index(unit);
            self.add_top_overlay_to_subunit_or_self(unit, ImageId(ENSNARE_OVERLAY + s));
        }
        self.units[unit].ensnare_timer = ENSNARE_TIMER;
        self.update_unit_speed(unit);
        self.units[unit].ensnare_timer = timer;
    }

    /// `unit_expire_ensnare`: the overlay goes, the timer is cleared and the speed
    /// recomputed.
    pub(crate) fn expire_ensnare(&mut self, unit: Slot) {
        self.remove_unit_or_subunit_overlay(unit, ENSNARE_OVERLAY, ENSNARE_OVERLAY + 2);
        self.units[unit].ensnare_timer = 0;
        self.update_unit_speed(unit);
    }

    /// `disable_unit`. The selection and button refresh at the end are local.
    pub(crate) fn disable_unit(&mut self, unit: Slot) {
        self.wake_unit(unit);
        let sub = self.units[unit].subunit;
        if sub.is_some() {
            self.wake_unit(sub);
            self.units[sub].status_flags |= status::DISABLED;
        }
        self.stop_moving(unit);
        self.cancel_nuclear_strike(unit);
        if matches!(self.units[unit].unit_id.0, 0x48 | 0x52) {
            // `order_carrier_interceptors_return`.
            let mut cur = self.units[unit].hangar_outside.head();
            while let Some(c) = cur.get() {
                cur = self.units.hangar_links[c.index()].next;
                self.issue_immediate_order_without_target(c, INTERCEPTOR_RETURN);
            }
        }
        let u = &mut self.units[unit];
        if matches!(u.order.0, 0x22 | 0x46) {
            u.order_state = 0;
        }
        // orders.dat column 9: the order keeps its target unit while disabled.
        if orders::UNKNOWN_9[u.order.index()] == 0 {
            u.order_target.unit = Slot::NONE;
        }
        self.reset_unbreakable_iscript(unit);
        self.set_buttons(unit, 0xe4);
    }

    /// `cancel_unit_nuclear_strike` for a Ghost-family unit: a Nuclear Missile in
    /// its related field is unlinked both ways.
    pub(crate) fn cancel_nuclear_strike(&mut self, unit: Slot) {
        if !matches!(self.units[unit].unit_id.0, 0x01 | 0x10 | 0x64 | 0x68) {
            return;
        }
        let r = self.units[unit].connected;
        if r.is_some() && self.units[r].unit_id.0 == 0x0e {
            self.units[unit].connected = Slot::NONE;
            self.units[r].connected = Slot::NONE;
        }
    }

    /// The stasis row of the status tick: decrement, and expire at 0 (`unit_expire_stasis`).
    pub(crate) fn stasis_tick(&mut self, unit: Slot) {
        let e = &mut self.units[unit].effects;
        if e.stasis == 0 {
            return;
        }
        e.stasis -= 1;
        if e.stasis != 0 {
            return;
        }
        if !crate::timers::is_disabled(&self.units[unit]) {
            let id = self.units[unit].unit_id.0;
            self.set_buttons(unit, id);
        }
        // `unit_clear_temporary_invincibility`: kept for an invincible type.
        let id = self.units[unit].unit_id;
        if id.index() >= units::COUNT
            || units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::INVINCIBLE == 0
        {
            self.units[unit].status_flags &= !status::INVINCIBLE;
        }
        self.end_disable_effect(unit, STASIS_OVERLAY, STASIS_OVERLAY + 2);
    }

    /// `end_unit_disable_effect(unit, lo, hi)`.
    pub(super) fn end_disable_effect(&mut self, unit: Slot, lo: u16, hi: u16) {
        let sprite = self.units[unit].flingy.sprite;
        let sub = self.units[unit].subunit;
        let mut image = self.first_image_in_range(sprite, lo, hi);
        if sub.is_some() {
            if image.is_none() {
                image = self.first_image_in_range(self.units[sub].flingy.sprite, lo, hi);
            }
            if !crate::timers::is_disabled(&self.units[unit]) {
                self.wake_unit(sub);
                self.units[sub].status_flags &= !status::DISABLED;
                let idle = OrderId(units::RETURN_TO_IDLE[self.units[sub].unit_id.index()]);
                self.issue_immediate_order_without_target(sub, idle);
            }
        }
        if let Some(i) = image {
            self.image_set_animation(i, Animation::Death);
        }
        // `unit_is_worker`.
        if units::SPECIAL_ABILITY_FLAGS[self.units[unit].unit_id.index()] & special_ability::WORKER
            != 0
        {
            self.resume_waiting_worker(unit);
        }
        // After the resume, so it overrides whatever that set.
        self.units[unit].order_wait.0 = 15;
    }
}
