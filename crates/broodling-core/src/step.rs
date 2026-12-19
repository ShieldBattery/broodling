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

#[cfg(test)]
mod tests;
#[cfg(test)]
mod timer_tests;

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
        if self.vision_stamps.needs_restart() {
            self.units.pass8_full_needed = true;
        }
        self.restart_vision_numbers_if_due();
        if self.vision_refresh && !self.cheat(vision_cheat) {
            // `refresh_visible_terrain_tiles` is local display only.
            self.world.vision.reset_visibility();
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
        if !self.units.detached_deep.is_empty() {
            self.flush_detached_deep();
        }
        if self.countdowns.main_order.step() {
            self.restagger_main_order();
        }
        if self.countdowns.secondary_order.step() {
            self.restagger(30, |u, w| u.secondary_order_wait = w);
        }
        self.clear_web_flags();
        self.apply_disruption_webs();
        self.step_dying_units();
        if self.vision_refresh {
            let mut walk = ChooseAfter::new(&self.units.active);
            while let Some(u) = walk.advance(&self.units.links) {
                // Both contexts are the unit: a walk animation started by the
                // movement runs inline and signals this unit's flingy.
                self.set_unit_context(u);
                self.step_active_unit_frame(u);
            }
            let mut walk = ChooseBefore::new(&self.units.revealers);
            while let Some(u) = walk.advance(&self.units.links) {
                self.reveal_unit_area(u);
            }
        } else {
            const INERT_MASK: u32 = (1 << crate::movement::state::LUMP)
                | (1 << crate::movement::state::FAKE_FLYER)
                | (1 << crate::movement::state::HIDDEN);
            self.sync_active_movers();
            let ver = self.units.active_version;
            let mut cur = self.units.active_movers.head();
            let mut fell_back = false;
            'pass6: while let Some(start) = cur.get() {
                // Tight immutable scan over consecutive stationary DORMANT units keeps `records`
                // and `mover_links` hoisted in registers and collapses the position comparison to
                // one branch.
                let (u, next, no_sub, ms) = {
                    let records = &*self.units.records;
                    let links = &*self.units.mover_links;
                    let both = status::COLLISION | status::GROUND_UNIT;
                    let mut s = start;
                    loop {
                        let si = s.index();
                        let next = links[si].next;
                        let r = &records[si];
                        let no_sub = r.subunit.is_none();
                        let ms = r.movement_state;
                        if no_sub && ms == crate::movement::state::DORMANT {
                            let f = &r.flingy;
                            let diff = (f.facing_target.x ^ f.position.x)
                                | (f.facing_target.y ^ f.position.y)
                                | (f.position.x ^ f.move_target.pos.x)
                                | (f.position.y ^ f.move_target.pos.y);
                            if (r.status_flags & both != both) & (diff == 0) {
                                debug_assert!(
                                    f.sprite.is_none() || self.sprites[f.sprite].pos == f.position,
                                    "non-subunit DORMANT unit {s:?} sprite pos differs from flingy position"
                                );
                                match next.get() {
                                    Some(n) => {
                                        s = n;
                                        continue;
                                    }
                                    None => {
                                        self.reveal_flag = false;
                                        break 'pass6;
                                    }
                                }
                            }
                        }
                        break (s, next, no_sub, ms);
                    }
                };
                if no_sub {
                    if ms <= crate::movement::state::FAKE_FLYER && (INERT_MASK & (1u32 << ms)) != 0
                    {
                        self.try_park_inert_mover(u);
                        cur = next;
                        continue;
                    }
                    self.set_unit_context(u);
                    self.step_unit_movement(u);
                    if self.reveal_flag {
                        self.reveal_unit_area(u);
                    }
                    debug_assert!(self.units[u].subunit.is_none());
                } else {
                    self.set_unit_context(u);
                    self.step_active_unit_frame(u);
                }
                if self.units.active_version != ver || self.units.movers_dirty {
                    let mut rest = ChooseAfter::starting_at(self.units.links[u.index()].next);
                    while let Some(next) = rest.advance(&self.units.links) {
                        self.set_unit_context(next);
                        self.step_active_unit_frame(next);
                    }
                    fell_back = true;
                    break;
                }
                cur = next;
            }
            if !fell_back {
                // No step changed `active` (each change advances `active_version`, checked after
                // every stepped unit), and a skipped unit's step changes nothing, so the game's
                // walk went through the whole list and left its tail in both contexts. An empty
                // list leaves them as they were.
                debug_assert_eq!(self.units.active_version, ver);
                if let Some(t) = self.units.active.tail().get() {
                    self.set_unit_context(t);
                }
            }
        }
        let vis_dirty = self.vision_stamps.take_vis_dirty();
        if !self.units.pass8_full_needed
            && !self.units.movers_dirty
            && let Some((raw_dirty, summary)) = vis_dirty
        {
            if summary != 0 {
                self.update_dirty_inert_visibility(&raw_dirty, summary);
            }
            #[cfg(debug_assertions)]
            self.assert_pass8_inert_exact();
            self.step_movers_visibility();
        } else {
            self.step_visibility_pass();
            if !self.units.movers_dirty {
                self.units.pass8_full_needed = false;
            }
        }
        self.step_pass9_body();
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

    /// Pass 9 (`kernel.md` 3.2): active unit bodies over [`Units::active_body`], skipping
    /// deep-sleeping `NOTHING_FAST` and `DISABLED_FAST` units (`unit/body.rs`).
    #[inline(always)]
    fn step_pass9_body(&mut self) {
        use crate::dormant::dormancy;

        let has_ai = self.ai.is_some();
        if self.units.body_dirty {
            self.rebuild_active_body();
        }
        if !self.units.detached_deep.is_empty() {
            self.flush_detached_deep();
        }
        if self.units.body_step >= u32::MAX - 8192 {
            self.materialize_all_deep_sleepers();
            self.units.body_step = 0;
        }
        let next_step = self.units.body_step + 1;
        if next_step >= self.units.next_deep_wake {
            self.wake_expired_deep_sleepers(next_step);
        }
        #[cfg(debug_assertions)]
        self.assert_deep_sleepers_exact(has_ai, false);

        self.units.in_pass9 = true;
        self.units.pass9_fallback = false;
        #[cfg(debug_assertions)]
        let mut sampled = false;
        // The last unit iterated, and the latest unit whose step changed the lists with the
        // `ChooseBefore` successor that step left: what the contexts are set from when the
        // walk ends.
        let mut last = Slot::NONE;
        let mut changed = (Slot::NONE, Slot::NONE);
        let mut fell_back = false;
        let mut cur = self.units.active_body.head();
        while let Some(u) = cur.get() {
            #[cfg(debug_assertions)]
            self.assert_pass9_skips_parked(self.pass9_successor(last, changed), u);
            last = u;
            let ui = u.index();
            let mut next = self.units.body_links[ui].next;
            let d = self.units.dormant[ui];
            if d >= dormancy::ZERGLING_FAST {
                #[cfg(debug_assertions)]
                let (full, before_rec, before_rng) = {
                    debug_assert_eq!(self.dormant_kind(u), d);
                    self.units.pass9_cur = u;
                    self.set_unit_context(u);
                    (
                        self.full_body_for_check(u),
                        self.units.records[ui].clone(),
                        self.rng,
                    )
                };
                let r = &mut self.units.records[ui];
                r.order_timer.0 = r.order_timer.0.saturating_sub(1);
                r.move_target_update_timer.0 = r.move_target_update_timer.0.saturating_sub(1);
                r.effects.cycle.0 = (r.effects.cycle.0 + 1) & 7;
                #[cfg(debug_assertions)]
                let fast_after_timers = r.clone();
                let quiet = if d >= dormancy::GATED_FAST {
                    let read = r.order_wait.0;
                    if read != 0 {
                        r.order_wait.0 = read - 1;
                        true
                    } else if d == dormancy::NOTHING_FAST && r.ai_spell_flags == 0 {
                        r.order_wait.0 = crate::cadence::ORDER_WAIT_AFTER_RUN;
                        true
                    } else {
                        false
                    }
                } else if d == dormancy::DISABLED_FAST {
                    if r.order_timer.0 == 0 {
                        r.order_timer.0 = 15;
                    }
                    true
                } else {
                    false
                };
                if quiet {
                    // The full timers and orders, run here after the fast ones, must write
                    // the same record and nothing else (`unit/quiet_check.rs`). A sampled step
                    // first compares a copy of the game that took the full step with this one.
                    #[cfg(debug_assertions)]
                    {
                        let fast_rec = self.units.records[ui].clone();
                        self.check_short_body(u, full);
                        let sample = !sampled && self.quiet_sample(u);
                        sampled |= sample;
                        let witness = self.quiet_witness(u, sample);
                        self.units.records[ui] = before_rec;
                        self.step_unit_timers(u);
                        self.step_order(u);
                        self.step_secondary_order(u);
                        debug_assert_eq!(
                            self.units.records[ui], fast_rec,
                            "inline quiet FAST body step differs from full timers/orders"
                        );
                        debug_assert_eq!(
                            self.quiet_witness(u, sample),
                            witness,
                            "the full step of quiet FAST unit {u:?} wrote outside its record"
                        );
                    }
                    let sprite = self.units.records[ui].flingy.sprite;
                    if sprite.is_none() || self.skip_quiet_walk(sprite) {
                        if !has_ai && d != dormancy::GATED_FAST {
                            self.try_park_deep_sleeper(u, d, sprite, next_step);
                        }
                        cur = next;
                        continue;
                    }
                    let ver = self.units.active_version;
                    self.units.pass9_cur = u;
                    self.set_unit_context(u);
                    self.step_unit_sprite(u);
                    self.units.dormant[ui] = self.dormant_kind(u);
                    if self.units.active_version != ver {
                        let orig_next = self.units.pass9_orig_next();
                        if self.units.pass9_fallback {
                            self.finish_pass9_fallback(orig_next);
                            fell_back = true;
                            break;
                        }
                        changed = (u, orig_next);
                        next = self.units.first_body_from(orig_next);
                    }
                    cur = next;
                    continue;
                }
                #[cfg(debug_assertions)]
                {
                    let mut expected = fast_after_timers;
                    if d == dormancy::ZERGLING_FAST {
                        // `step_unit_timers` clears a Zergling's `order_wait`; `run_gated_body`
                        // immediately overwrites it with `ORDER_WAIT_AFTER_RUN`.
                        expected.order_wait.0 = 0;
                    }
                    self.units.records[ui] = before_rec;
                    self.step_unit_timers(u);
                    debug_assert_eq!(
                        self.units.records[ui], expected,
                        "inline FAST timers differ from step_unit_timers"
                    );
                    debug_assert_eq!(self.rng, before_rng);
                }
                let ver = self.units.active_version;
                self.units.pass9_cur = u;
                self.set_unit_context(u);
                self.run_gated_body(u);
                self.step_secondary_order(u);
                #[cfg(debug_assertions)]
                self.check_short_body(u, full);
                let sprite = self.units.records[ui].flingy.sprite;
                if sprite.is_some() && !self.skip_quiet_walk(sprite) {
                    self.step_unit_sprite(u);
                }
                self.units.dormant[ui] = self.dormant_kind(u);
                if self.units.active_version != ver {
                    let orig_next = self.units.pass9_orig_next();
                    if self.units.pass9_fallback {
                        self.finish_pass9_fallback(orig_next);
                        fell_back = true;
                        break;
                    }
                    changed = (u, orig_next);
                    next = self.units.first_body_from(orig_next);
                }
                cur = next;
                continue;
            }
            let ver = self.units.active_version;
            self.units.pass9_cur = u;
            self.set_unit_context(u);
            if d == 0 {
                self.step_awake_unit_body(u);
            } else {
                self.step_active_unit_body(u);
            }
            if self.units.active_version != ver {
                let orig_next = self.units.pass9_orig_next();
                if self.units.pass9_fallback {
                    self.finish_pass9_fallback(orig_next);
                    fell_back = true;
                    break;
                }
                changed = (u, orig_next);
                next = self.units.first_body_from(orig_next);
            }
            cur = next;
        }
        if !fell_back {
            self.set_pass9_end_context(last, changed);
        }
        self.units.in_pass9 = false;
        self.units.pass9_cur = Slot::NONE;
        self.units.pass9_saved_next = Slot::NONE;
        self.units.pass9_fallback = false;
        self.units.body_step = next_step;
        if !self.units.detached_deep.is_empty() {
            self.flush_detached_deep();
        }
        #[cfg(debug_assertions)]
        self.assert_deep_sleepers_exact(has_ai, true);
    }

    /// The unit `ChooseBefore` over `active` would visit after `last`, the last unit Pass 9
    /// iterated: the successor in `changed` if `last` is the unit there, whose step changed
    /// the lists, else its link; the head before any unit was iterated. A walk iterates a
    /// unit once, so `changed` names `last` only when `last`'s own step set it.
    #[inline(always)]
    fn pass9_successor(&self, last: Slot, changed: (Slot, Slot)) -> Slot {
        match last.get() {
            None => self.units.active.head(),
            Some(l) if changed.0 == l => changed.1,
            Some(l) => self.units.links[l.index()].next,
        }
    }

    /// Leave in the contexts the last unit the game's `ChooseBefore` walk over `active` visits,
    /// as each of its steps does, once Pass 9 stopped iterating without the fallback walk. The
    /// units left from the walk's successor on are deep sleepers, whose quiet steps change no
    /// list, so the game's walk runs through them to the tail; with no successor `last` was the
    /// tail when it stepped. A quiet unit Pass 9 skipped took no context, so it is set here even
    /// where a step of `last` already set it.
    fn set_pass9_end_context(&mut self, last: Slot, changed: (Slot, Slot)) {
        let after = self.pass9_successor(last, changed);
        let end = if after.is_some() {
            self.units.active.tail()
        } else {
            last
        };
        #[cfg(debug_assertions)]
        {
            let walked = self.assert_pass9_skips_parked(after, Slot::NONE);
            debug_assert_eq!(if walked.is_some() { walked } else { last }, end);
        }
        if end.is_some() {
            self.set_unit_context(end);
        }
    }

    /// Debug builds: every unit of `active` from `from` up to `to` (to the end for none) is a
    /// deep sleeper, so the game's walk visits nothing there that Pass 9 skips but a quiet step,
    /// and `to` is reached. The last unit walked, or none.
    #[cfg(debug_assertions)]
    fn assert_pass9_skips_parked(&self, from: Slot, to: Slot) -> Slot {
        let (mut cur, mut walked) = (from, Slot::NONE);
        while cur != to {
            let s = cur
                .get()
                .expect("Pass 9 visits a unit the game's walk does not reach");
            debug_assert!(
                crate::unit::is_parked_body(self.units.body_state[s.index()]),
                "Pass 9 skipped unit {s:?}, which is not a deep sleeper"
            );
            walked = s;
            cur = self.units.links[s.index()].next;
        }
        walked
    }

    /// Finish Pass 9 along `self.units.links` when `ChooseBefore`'s saved next unit left `active`.
    #[cold]
    #[inline(never)]
    fn finish_pass9_fallback(&mut self, orig_next: Slot) {
        if !self.units.detached_deep.is_empty() {
            self.flush_detached_deep();
        }
        self.units.in_pass9 = false;
        let mut walk = ChooseBefore::starting_at(orig_next);
        while let Some(u) = walk.advance(&self.units.links) {
            self.set_unit_context(u);
            if self.units.dormant[u.index()] == 0 {
                self.step_awake_unit_body(u);
            } else {
                self.step_active_unit_body(u);
            }
        }
        self.rebuild_active_body();
    }

    /// Park an uncloaked movement-inert unit off `active_movers` into its 8x8 visibility block.
    #[cold]
    #[inline(never)]
    fn try_park_inert_mover(&mut self, u: Slot) {
        if self.units.records[u.index()].status_flags & status::INVISIBILITY == 0
            && let Some(block) = self.inert_vis_block(u)
        {
            self.units.mark_move_inert(u, block);
            if block != crate::unit::NO_INERT_BLOCK {
                self.vision_stamps.mark_vis_dirty_block(block);
            }
        }
        self.reveal_flag = false;
    }

    /// The iscript unit and flingy context for a unit's step.
    pub(crate) fn set_unit_context(&mut self, unit: Slot) {
        self.context.unit = unit;
        self.context.flingy = FlingyRef::Unit(unit);
    }

    #[cfg(debug_assertions)]
    fn assert_pass8_inert_exact(&mut self) {
        let mut cur = self.units.active.head();
        while let Some(u) = cur.get() {
            cur = self.units.links[u.index()].next;
            if self.units.mover_state[u.index()] != 1 {
                continue;
            }
            let r = &self.units[u];
            debug_assert!(
                crate::unit::Units::is_move_inert(r),
                "non-inert unit {u:?} skipped in Pass 8"
            );
            self.assert_unit_visibility_matches_tiles(u);
        }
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
            debug_assert!(
                self.units
                    .walk(self.units.active)
                    .all(|u| self.units[u].status_flags & status::CANNOT_ATTACK == 0),
                "active unit holds CANNOT_ATTACK while web_flags_possible is false"
            );
            return;
        }
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            let r = &mut self.units[u];
            if r.status_flags & status::FLYING != 0 && r.status_flags & status::CANNOT_ATTACK == 0 {
                continue;
            }
            if r.status_flags & status::CANNOT_ATTACK != 0 {
                r.status_flags &= !status::CANNOT_ATTACK;
            }
            self.set_web_flag_on_carried(u, false);
        }
        // If no completed web exists and no hidden unit still holds the flag (e.g. a passenger of
        // an air transport), no unit anywhere has it until Pass 4 sets it again.
        if self.players.completed.by_type[usize::from(DISRUPTION_WEB)][11] == 0 {
            let any_hidden = self
                .units
                .walk(self.units.hidden)
                .any(|u| self.units[u].status_flags & status::CANNOT_ATTACK != 0);
            if !any_hidden {
                self.web_flags_possible = false;
            }
        }
    }

    /// The web flag on a transport's eight passenger slots that resolve, or else on the subunit.
    fn set_web_flag_on_carried(&mut self, u: Slot, on: bool) {
        let set = |g: &mut Self, s: Slot| {
            let f = &mut g.units[s].status_flags;
            if on {
                if *f & status::CANNOT_ATTACK == 0 {
                    *f |= status::CANNOT_ATTACK;
                    g.wake_unit(s);
                }
            } else if *f & status::CANNOT_ATTACK != 0 {
                *f &= !status::CANNOT_ATTACK;
                g.wake_unit(s);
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

    /// Full body step for a unit already known to be awake (`dormancy == AWAKE`).
    fn step_awake_unit_body(&mut self, unit: Slot) {
        self.step_unit_timers(unit);
        self.step_order(unit);
        self.step_secondary_order(unit);
        let ui = unit.index();
        let u = &self.units.records[ui];
        let sub = u.subunit;
        if sub.is_some() && !crate::collision::is_subunit_type(u.unit_id) {
            self.context.unit = sub;
            self.step_active_unit_body(sub);
            self.context.unit = unit;
        }
        let sprite = self.units.records[ui].flingy.sprite;
        if sprite.is_some() && !self.skip_quiet_walk(sprite) {
            self.step_unit_sprite(unit);
        }
        let u = &self.units.records[ui];
        let flags = u.status_flags;
        let stay_awake = flags & (status::COMPLETED | status::CANNOT_ATTACK) != status::COMPLETED
            || (flags & status::DISABLED == 0
                && (crate::orders::step::ORDER_KIND[usize::from(u.order.0)]
                    != crate::orders::step::kind::GATED
                    || crate::orders::step::secondary_body(u.secondary_order.0)));
        if stay_awake {
            debug_assert_eq!(self.dormant_kind(unit), 0);
            self.units.dormant[ui] = 0;
        } else {
            self.units.dormant[ui] = self.dormant_kind(unit);
        }
    }

    /// `step_active_unit_body` (orders spec 1.5). A dormant unit
    /// (`crate::dormant`) takes the short form of its timers and orders. True if the step was
    /// quiet: the short form ran no gated body, and the subunit's step and the sprite's walk
    /// changed nothing.
    fn step_active_unit_body(&mut self, unit: Slot) -> bool {
        let ui = unit.index();
        let dormancy = self.units.dormant[ui];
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
        let u = &self.units.records[ui];
        let sub = u.subunit;
        if sub.is_some() && !crate::collision::is_subunit_type(u.unit_id) {
            self.context.unit = sub;
            quiet &= self.step_active_unit_body(sub);
            self.context.unit = unit;
        }
        let sprite = self.units.records[ui].flingy.sprite;
        if quiet {
            if sprite.is_none() || self.skip_quiet_walk(sprite) {
                return true;
            }
            self.step_unit_sprite(unit);
            self.units.dormant[ui] = self.dormant_kind(unit);
            return false;
        }
        if sprite.is_some() && !self.skip_quiet_walk(sprite) {
            self.step_unit_sprite(unit);
        }
        // Anything that ran may have changed what the test reads; a quiet step changed none of
        // it, and every write from outside wakes the unit.
        self.units.dormant[ui] = self.dormant_kind(unit);
        false
    }
}
