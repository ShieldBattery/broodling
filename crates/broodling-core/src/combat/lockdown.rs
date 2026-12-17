//! Lockdown (`spells.md` 2.5) and Maelstrom (`spells-protoss.md`), the two disables besides
//! stasis: their effects, ticks and expiry (`unit-timers.md` 3.3 and 3.4), and their reapply.

use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::special_ability;
use broodling_rules::{ImageId, SpriteId};

/// The lockdown overlays, small to large.
const LOCKDOWN_OVERLAY: u16 = 0x169;
/// Status ticks of a new lockdown.
const LOCKDOWN_TIMER: u8 = 0x83;
/// The maelstrom overlays, small to large.
const MAELSTROM_OVERLAY: u16 = 0x3d6;
/// The maelstrom's lone sprite.
const MAELSTROM_SPRITE: SpriteId = SpriteId(0x202);
/// Status ticks of a new maelstrom.
const MAELSTROM_TIMER: u8 = 0x16;
/// Half the side of the square the maelstrom covers.
const MAELSTROM_REACH: i16 = 0x30;

impl Game {
    /// Effect 4: a live target is locked down for 131 status ticks.
    pub(super) fn lockdown_effect(&mut self, bullet: Slot) {
        let t = self.bullets[bullet].target.unit;
        if t.is_none() || self.removed_or_dying(t) {
            return;
        }
        self.event_spell_hit(t, bullet);
        self.apply_lockdown(t, LOCKDOWN_TIMER);
    }

    /// `apply_lockdown(unit, duration)`: a fresh lockdown adds the overlay, burrowed
    /// or not; the timer keeps the larger value; then `disable_unit`.
    fn apply_lockdown(&mut self, unit: Slot, duration: u8) {
        self.wake_unit(unit);
        if self.units[unit].effects.lockdown == 0 {
            let s = self.overlay_size_index(unit);
            self.add_top_overlay_to_subunit_or_self(unit, ImageId(LOCKDOWN_OVERLAY + s));
        }
        let e = &mut self.units[unit].effects;
        e.lockdown = e.lockdown.max(duration);
        self.disable_unit(unit);
    }

    /// `unit_reapply_lockdown`: `apply_lockdown` from a zero timer with the old
    /// value, so the overlay comes back and the unit is disabled again.
    pub(crate) fn reapply_lockdown(&mut self, unit: Slot) {
        let timer = self.units[unit].effects.lockdown;
        self.units[unit].effects.lockdown = 0;
        self.apply_lockdown(unit, timer);
    }

    /// The lockdown row of the status tick: decrement, and expire at 0.
    pub(crate) fn lockdown_tick(&mut self, unit: Slot) {
        let e = &mut self.units[unit].effects;
        if e.lockdown == 0 {
            return;
        }
        e.lockdown -= 1;
        if e.lockdown == 0 {
            self.expire_lockdown(unit);
        }
    }

    /// `unit_expire_lockdown`, with the timer already 0: the buttons back unless
    /// still disabled, then the disable end.
    pub(super) fn expire_lockdown(&mut self, unit: Slot) {
        self.restore_buttons_unless_disabled(unit);
        self.end_disable_effect(unit, LOCKDOWN_OVERLAY, LOCKDOWN_OVERLAY + 2);
    }

    /// `unit_set_buttons_if_allowed(unit, unit_id(unit))` when nothing else disables the unit.
    fn restore_buttons_unless_disabled(&mut self, unit: Slot) {
        if !crate::timers::is_disabled(&self.units[unit]) {
            let id = self.units[unit].unit_id.0;
            self.set_buttons(unit, id);
        }
    }

    /// Effect 0x16, `apply_maelstrom_at_position(x, y, caster)`, for a stored
    /// target position other than (0, 0): the lone sprite (player 0, elevation 0x11), then the
    /// unclamped border query of half-size 48 (`maelstrom_area_callback`): a
    /// hallucination dies, the caster included; any other organic unit but the caster that is
    /// not invincible, a building or burrowed is held for 22 status ticks. The sound is local.
    pub(super) fn maelstrom_effect(&mut self, bullet: Slot) {
        let b = self.bullets[bullet];
        let p = b.target.pos;
        if p.x == 0 && p.y == 0 {
            return;
        }
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        if let Some(s) = self.create_lone_sprite(MAELSTROM_SPRITE, x, y, 0) {
            self.set_sprite_elevation(s, 0x11);
            self.update_visibility_point(s);
        }
        let rect = Rect::new(
            p.x.wrapping_sub(MAELSTROM_REACH),
            p.y.wrapping_sub(MAELSTROM_REACH),
            p.x.wrapping_add(MAELSTROM_REACH),
            p.y.wrapping_add(MAELSTROM_REACH),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        for &u in &found {
            let f = self.units[u].status_flags;
            if f & status::HALLUCINATION != 0 {
                self.event_spell_hit(u, bullet);
                self.kill_unit(u);
                continue;
            }
            let rules = units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()];
            if u == b.parent
                || f & (status::INVINCIBLE | status::BURROWED) != 0
                || rules & special_ability::BUILDING != 0
                || rules & special_ability::ORGANIC_UNIT == 0
            {
                continue;
            }
            self.event_spell_hit(u, bullet);
            self.apply_maelstrom(u, MAELSTROM_TIMER);
        }
        found.clear();
        self.query.give(found);
    }

    /// `unit_apply_maelstrom(unit, duration)`: as lockdown, with its own overlay.
    fn apply_maelstrom(&mut self, unit: Slot, duration: u8) {
        self.wake_unit(unit);
        if self.units[unit].effects.maelstrom == 0 {
            let s = self.overlay_size_index(unit);
            self.add_top_overlay_to_subunit_or_self(unit, ImageId(MAELSTROM_OVERLAY + s));
        }
        let e = &mut self.units[unit].effects;
        e.maelstrom = e.maelstrom.max(duration);
        self.disable_unit(unit);
    }

    /// `unit_reapply_maelstrom`.
    pub(crate) fn reapply_maelstrom(&mut self, unit: Slot) {
        let timer = self.units[unit].effects.maelstrom;
        self.units[unit].effects.maelstrom = 0;
        self.apply_maelstrom(unit, timer);
    }

    /// The maelstrom row of the status tick: decrement, and expire at 0.
    pub(crate) fn maelstrom_tick(&mut self, unit: Slot) {
        let e = &mut self.units[unit].effects;
        if e.maelstrom == 0 {
            return;
        }
        e.maelstrom -= 1;
        if e.maelstrom == 0 {
            self.expire_maelstrom(unit);
        }
    }

    /// `unit_expire_maelstrom`, with the timer already 0.
    pub(super) fn expire_maelstrom(&mut self, unit: Slot) {
        self.restore_buttons_unless_disabled(unit);
        self.end_disable_effect(unit, MAELSTROM_OVERLAY, MAELSTROM_OVERLAY + 2);
    }
}
