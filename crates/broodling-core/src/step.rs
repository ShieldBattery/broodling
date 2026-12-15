//! The object step (`kernel.md` 3.1, 3.2; binary `step_objects` and `step_units`), each pass with
//! its walk discipline (`kernel.md` 3.3), and the two early object steps a game makes before its
//! first frame (`game-start.md` 4).
//!
//! **The frame counter** is not advanced here. The game's frame loop increments it before each
//! object step except the two early ones, so after the Nth object step it reads N - 2; the
//! step-counted countdowns (`crate::cadence`) count object steps.

use crate::game::{FlingyRef, Game};
use crate::list::{ChooseAfter, ChooseBefore, Slot};
use crate::unit::status;
use crate::vision::TileVision;

/// The Disruption Web unit.
const DISRUPTION_WEB: u16 = 0x69;

impl Game {
    /// The two object steps `init_game`'s caller makes before the frame loop,
    /// with the frame counter at 0 and no commands.
    pub fn run_early_steps(&mut self) {
        self.step_objects();
        self.step_objects();
    }

    /// `step_objects` (kernel spec 3.1).
    pub fn step_objects(&mut self) {
        self.recede_creep();
        // 2. `step_ai_frame`. Without a computer player only the scripts a trigger started
        //    run: the rest writes nothing (its periodic clear of unit flag 0x80 has nothing to
        //    clear, since only the computer AI sets that flag).
        self.step_ai_frame();
        self.vision_refresh = self.countdowns.vision.step();
        // Under Black Sheep Wall or War Aint the reset is skipped (vision.md 1.2), so a tile
        // seen stays visible.
        let vision_cheat = crate::cheats::bit::BLACK_SHEEP_WALL | crate::cheats::bit::WAR_AINT;
        self.restart_vision_numbers_if_due();
        if self.vision_refresh && !self.cheat(vision_cheat) {
            // `refresh_visible_terrain_tiles` is local display only.
            let (w, h) = (self.world.width(), self.world.height());
            TileVision::new(&mut self.world.flags, w, h).reset_visibility();
            self.vision_stamps.touch_all_visible();
        }
        self.step_units();
        self.step_bullets();
        // Non-unit flingies are created only by iscript opcode 0x12, which reports itself.
        self.step_lone_sprites();
        // Fog sprites follow the local player's vision and are not simulated (kernel 5.1).
        // Their step, here, can destroy one and free its images: once one may have been made,
        // or from the start where ShieldBattery's `startingFog` setting makes them. Under
        // `ClientOnlySpritePool` they keep to a pool of their own, so nothing is forgotten.
        if (self.fog_sprites_possible || self.fog_frees_from_start) && !self.fog_sprites_private() {
            self.dangling.forget_free(2);
        }
        if let Some(s) = self.searcher.as_deref_mut()
            && core::mem::take(&mut s.overflowed)
        {
            self.mark_inexact(crate::game::Inexact::Unsupported(
                "a short path search with more edges or candidates than its buffers hold",
            ));
        }
        self.vision_refresh = false;
    }

    /// `step_units` (kernel spec 3.2).
    fn step_units(&mut self) {
        // `reset_ai_air_focus_frame_state`.
        if let Some(ai) = self.ai.as_mut() {
            ai.carrier_focus_done = false;
        }
        if self.countdowns.main_order.step() {
            self.restagger(8, |u, w| u.order_wait = w);
        }
        if self.countdowns.secondary_order.step() {
            self.restagger(30, |u, w| u.secondary_order_wait = w);
        }
        self.clear_web_flags();
        self.apply_disruption_webs();
        self.step_dying_units();
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            // Both contexts are the unit: a walk animation started by the
            // movement runs inline and signals this unit's flingy.
            self.set_unit_context(u);
            self.step_active_unit_frame(u);
        }
        if self.vision_refresh {
            let mut walk = ChooseBefore::new(&self.units.revealers);
            while let Some(u) = walk.advance(&self.units.links) {
                self.reveal_unit_area(u);
            }
        }
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            self.update_unit_visibility(u);
            if self.units[u].status_flags & status::INVISIBILITY != 0 {
                self.step_cloak_wait(u);
            }
        }
        let mut walk = ChooseBefore::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            self.set_unit_context(u);
            self.step_active_unit_body(u);
        }
        let mut walk = ChooseBefore::new(&self.units.hidden);
        while let Some(u) = walk.advance(&self.units.links) {
            if self.units[u].status_flags & status::INVISIBILITY != 0 {
                self.units[u].invisibility_effects = 0;
            }
            self.set_unit_context(u);
            self.step_hidden_unit_frame(u);
        }
        self.refresh_invisible_units();
        self.update_protoss_building_power();
        // 13. The lurker hit ring advances one frame.
        self.lurker_ring.advance();
        let mut walk = ChooseBefore::new(&self.units.revealers);
        while let Some(u) = walk.advance(&self.units.links) {
            self.set_unit_context(u);
            self.step_active_unit_body(u);
        }
        self.context.unit = Slot::NONE;
        self.context.flingy = FlingyRef::None;
    }

    /// The iscript unit and flingy context for a unit's step.
    pub(crate) fn set_unit_context(&mut self, unit: Slot) {
        self.context.unit = unit;
        self.context.flingy = FlingyRef::Unit(unit);
    }

    /// A timer walk (kernel spec 3.7): waits `0, 1, ..., period - 1, 0, ...` in active-list
    /// order. The walk changes no list.
    fn restagger(&mut self, period: u8, set: impl Fn(&mut crate::unit::Unit, u8)) {
        let mut w = 0;
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            set(&mut self.units[u], w);
            w = (w + 1) % period;
        }
    }

    /// Pass 3: clear the disruption web flag on every active ground unit and every unit that has
    /// it, and on a transport's passengers or else its subunit. Skipped while no unit can have
    /// the flag (`Game::web_flags_possible`): the walk would then write nothing.
    fn clear_web_flags(&mut self) {
        if !self.web_flags_possible {
            return;
        }
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            let r = &mut self.units[u];
            if r.status_flags & status::FLYING != 0 && r.status_flags & status::CANNOT_ATTACK == 0 {
                continue;
            }
            r.status_flags &= !status::CANNOT_ATTACK;
            self.set_web_flag_on_carried(u, false);
        }
    }

    /// The web flag on a transport's eight passenger slots that resolve, or else on the subunit.
    fn set_web_flag_on_carried(&mut self, u: Slot, on: bool) {
        let set = |g: &mut Self, s: Slot| {
            g.wake_unit(s);
            let f = &mut g.units[s].status_flags;
            if on {
                *f |= status::CANNOT_ATTACK;
            } else {
                *f &= !status::CANNOT_ATTACK;
            }
        };
        if self.can_transport_units(u) {
            for i in 0..8 {
                let p = self.passenger(u, i);
                if p.is_some() {
                    set(self, p);
                }
            }
        } else {
            let sub = self.units[u].subunit;
            if sub.is_some() {
                set(self, sub);
            }
        }
    }

    /// Pass 4: with any completed web of player 11, each web in player 11's list
    /// flags every ground unit the border query over its collision box finds
    /// (`apply_disruption_web_to_unit`, which never stops the query).
    fn apply_disruption_webs(&mut self) {
        if self.players.completed.by_type[usize::from(DISRUPTION_WEB)][11] == 0 {
            return;
        }
        self.web_flags_possible = true;
        let mut webs = self.query.take();
        webs.extend(
            self.units
                .player_units(11)
                .filter(|&u| self.units[u].unit_id.0 == DISRUPTION_WEB),
        );
        let mut found = self.query.take();
        for &w in &webs {
            let b = self.unit_box(w);
            let rect = crate::finder::Rect::new(
                b.left as i16,
                b.top as i16,
                b.right as i16,
                b.bottom as i16,
            );
            self.finder.border_query(rect, &mut found);
            for &u in &found {
                if self.units[u].status_flags & status::FLYING != 0 {
                    continue;
                }
                self.wake_unit(u);
                self.units[u].status_flags |= status::CANNOT_ATTACK;
                self.set_web_flag_on_carried(u, true);
            }
            found.clear();
        }
        self.query.give(found);
        webs.clear();
        self.query.give(webs);
    }

    /// `step_active_unit_body` (orders spec 1.5). A dormant unit
    /// (`crate::dormant`) takes the short form of its timers and orders. True if the step was
    /// quiet: the short form ran no gated body, and the subunit's step and the sprite's walk
    /// changed nothing.
    fn step_active_unit_body(&mut self, unit: Slot) -> bool {
        let dormancy = self.units.dormant[unit.index()];
        let mut quiet = dormancy != 0;
        if quiet {
            #[cfg(debug_assertions)]
            let full = self.full_body_for_check(unit);
            quiet = self.step_dormant_body(unit, dormancy);
            if !quiet {
                // The gated body ran, and may have given the unit a secondary order.
                self.step_secondary_order(unit);
            }
            #[cfg(debug_assertions)]
            self.check_short_body(unit, full);
        } else {
            self.step_unit_timers(unit);
            self.step_order(unit);
            self.step_secondary_order(unit);
        }
        let sub = self.units[unit].subunit;
        if sub.is_some() && !crate::collision::is_subunit_type(self.units[unit].unit_id) {
            self.context.unit = sub;
            quiet &= self.step_active_unit_body(sub);
            self.context.unit = unit;
        }
        let sprite = self.units[unit].flingy.sprite;
        quiet &= sprite.is_none() || self.walk_will_be_skipped(sprite);
        self.step_unit_sprite(unit);
        // Anything that ran may have changed what the test reads; a quiet step changed none of
        // it, and every write from outside wakes the unit.
        if !quiet {
            self.units.dormant[unit.index()] = self.dormant_kind(unit);
        }
        quiet
    }
}
