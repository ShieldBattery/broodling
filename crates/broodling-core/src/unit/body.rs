//! Active-body and deep-sleep lists (`kernel.md` 3.2 Pass 9, `unit-timers.md` 7).
//!
//! When no computer AI is active, `NOTHING_FAST` and `DISABLED_FAST` active units with either no
//! sprite or a sleeping sprite with enough remaining drawing walks (`DEEP_MIN_LEFT`) are unlinked
//! from [`Units::active_body`] into [`Units::deep_sleepers`] (reusing [`Units::body_links`]) and
//! materialized lazily on any wake, sprite catch-up, expiry, removal, or state inspection:
//!
//! - `NOTHING_FAST` (`BODY_DEEP_NOTHING`): defers `effects.cycle`, `order_timer`,
//!   `move_target_update_timer`, `order_wait` (mod 9), and sprite `Sleep::{left, slept}`.
//! - `DISABLED_FAST` (`BODY_DEEP_DISABLED`): defers `effects.cycle`, `order_timer` (reloading to
//!   15 at 0, period 15), `move_target_update_timer`, and sprite `Sleep::{left, slept}`;
//!   `order_wait` is unchanged.

use super::{Unit, Units};
use crate::dormant::dormancy;
use crate::game::Game;
use crate::list::{Link, List, Slot};

/// Minimum remaining sprite drawing walks before a `NOTHING_FAST` or `DISABLED_FAST` unit enters
/// deep sleep.
pub(crate) const DEEP_MIN_LEFT: u16 = 16;

/// Values of [`Units::body_state`].
pub(crate) const BODY_NONE: u8 = 0;
pub(crate) const BODY_ACTIVE: u8 = 1;
pub(crate) const BODY_DEEP_NOTHING: u8 = 2;
pub(crate) const BODY_DEEP_DISABLED: u8 = 3;
pub(crate) const BODY_DETACHED: u8 = 4;

/// True if `state` is deep-sleeping on [`Units::deep_sleepers`].
#[inline(always)]
pub(crate) const fn is_parked_body(state: u8) -> bool {
    state == BODY_DEEP_NOTHING || state == BODY_DEEP_DISABLED
}

/// Advance `order_wait` (which cycles `8 -> 7 -> ... -> 0 -> 8` with period 9) by `dt` steps.
#[inline]
pub(crate) const fn advance_order_wait(wait: u8, dt: u32) -> u8 {
    debug_assert!(wait <= 8);
    if dt == 0 {
        return wait;
    }
    let rem = (dt % 9) as u8;
    let v = wait + 9 - rem;
    if v >= 9 { v - 9 } else { v }
}

/// Advance a `DISABLED` unit's `order_timer` (decrement to 0, then reload to 15) by `dt` steps.
#[inline]
pub(crate) const fn advance_disabled_order_timer(timer: u8, dt: u32) -> u8 {
    if dt == 0 {
        return timer;
    }
    let t = timer as u32;
    if t > dt {
        (t - dt) as u8
    } else {
        let first_reload = if t == 0 { 1 } else { t };
        let rem = ((dt - first_reload) % 15) as u8;
        15 - rem
    }
}

/// Apply `dt` skipped Pass 9 steps to `u`'s deferred unit fields for parked `state`.
#[inline]
pub(crate) fn apply_parked_dt_to_copy(u: &mut Unit, state: u8, dt: u32) {
    if dt == 0 {
        return;
    }
    let dt8 = dt.min(255) as u8;
    u.effects.cycle.0 = u.effects.cycle.0.wrapping_add(dt as u8) & 7;
    u.move_target_update_timer.0 = u.move_target_update_timer.0.saturating_sub(dt8);
    if state == BODY_DEEP_NOTHING {
        u.order_timer.0 = u.order_timer.0.saturating_sub(dt8);
        u.order_wait.0 = advance_order_wait(u.order_wait.0, dt);
    } else {
        debug_assert_eq!(state, BODY_DEEP_DISABLED);
        u.order_timer.0 = advance_disabled_order_timer(u.order_timer.0, dt);
    }
}

/// The fields a deep sleeper defers, as its record holds them: stale while it is parked, so
/// nothing but a rebase in place may write them until it is materialized.
#[cfg(debug_assertions)]
fn deferred_fields(u: &Unit) -> [u8; 4] {
    [
        u.order_timer.get(),
        u.order_wait.get(),
        u.move_target_update_timer.get(),
        u.effects.cycle.get(),
    ]
}

#[inline(always)]
const fn dormancy_for_parked(state: u8) -> u8 {
    if state == BODY_DEEP_NOTHING {
        dormancy::NOTHING_FAST
    } else {
        dormancy::DISABLED_FAST
    }
}

impl Units {
    /// Save `pass9_saved_next` if `pass9_cur` is `active.head()` before inserting a new second
    /// element (so `ChooseBefore` still skips the newly inserted unit).
    #[inline]
    pub(crate) fn body_before_insert_second(&mut self) {
        if self.in_pass9 && self.pass9_cur.is_some() && self.pass9_cur == self.active.head() {
            self.pass9_saved_next = self.links[self.pass9_cur.index()].next;
            self.pass9_cur = Slot::NONE;
        }
    }

    /// The `ChooseBefore` next slot on [`Self::active`] for the current Pass 9 unit.
    #[inline]
    pub(crate) fn pass9_orig_next(&self) -> Slot {
        if let Some(c) = self.pass9_cur.get() {
            self.links[c.index()].next
        } else {
            self.pass9_saved_next
        }
    }

    /// Update [`Self::active_body`] in O(1) when `slot` is inserted at position 2 of [`Self::active`].
    #[inline]
    pub(crate) fn body_insert_second(&mut self, slot: Slot) {
        if !self.body_dirty {
            debug_assert_eq!(self.body_state[slot.index()], BODY_NONE);
            let head = self.active.head();
            if head == slot || self.body_state[head.index()] != BODY_ACTIVE {
                self.active_body.push_head(&mut self.body_links, slot);
            } else {
                self.active_body
                    .insert_after(&mut self.body_links, head, slot);
            }
            self.body_state[slot.index()] = BODY_ACTIVE;
        }
    }

    /// Update [`Self::active_body`] / [`Self::deep_sleepers`] BEFORE `slot` is unlinked from
    /// [`Self::active`].
    #[inline]
    pub(crate) fn body_unlink_before_active(&mut self, slot: Slot) {
        if self.in_pass9 {
            let orig_next = self.pass9_orig_next();
            if slot == self.pass9_cur {
                self.pass9_saved_next = orig_next;
                self.pass9_cur = Slot::NONE;
            } else if !self.pass9_fallback && slot == orig_next {
                self.pass9_saved_next = orig_next;
                self.pass9_cur = Slot::NONE;
                self.detach_all_for_pass9_jump(slot);
            }
        }
        if !self.body_dirty {
            let ui = slot.index();
            let state = self.body_state[ui];
            if state == BODY_ACTIVE {
                self.active_body.unlink(&mut self.body_links, slot);
                self.body_state[ui] = BODY_NONE;
            } else if is_parked_body(state) {
                let dt = self.deep_dt_for(slot);
                self.detach_deep_unit(slot, dt);
            }
        }
    }

    /// Mark the active-body structures stale (state import).
    #[inline]
    pub(crate) fn body_invalidate(&mut self) {
        self.body_dirty = true;
        self.active_body = List::EMPTY;
        self.deep_sleepers = List::EMPTY;
        self.detached_deep = List::EMPTY;
        self.body_state.fill(BODY_NONE);
        self.body_step = 0;
        self.next_deep_wake = u32::MAX;
        self.in_pass9 = false;
        self.pass9_cur = Slot::NONE;
        self.pass9_saved_next = Slot::NONE;
        self.pass9_fallback = false;
    }

    /// How many Pass 9 steps a parked or `BODY_DETACHED` unit has skipped since parking.
    #[inline]
    pub(crate) fn deep_dt_for(&self, slot: Slot) -> u32 {
        let ui = slot.index();
        if self.body_state[ui] == BODY_DETACHED {
            return self.deep_park_step[ui];
        }
        debug_assert!(is_parked_body(self.body_state[ui]));
        if !self.in_pass9 {
            return self.body_step - self.deep_park_step[ui];
        }
        let mut p = self.pass9_orig_next();
        while let Some(s) = p.get() {
            if s == slot {
                return self.body_step - self.deep_park_step[ui];
            }
            p = self.links[s.index()].next;
        }
        (self.body_step + 1) - self.deep_park_step[ui]
    }

    /// Detach a deep-sleeping unit without `&mut Game`, advancing its unit fields now and
    /// deferring its sprite sleep update to `detached_deep`.
    #[cold]
    #[inline(never)]
    fn detach_deep_unit(&mut self, slot: Slot, dt: u32) {
        let ui = slot.index();
        let state = self.body_state[ui];
        debug_assert!(is_parked_body(state));
        self.deep_sleepers.unlink(&mut self.body_links, slot);
        let r = &mut self.records[ui];
        apply_parked_dt_to_copy(r, state, dt);
        self.dormant[ui] = dormancy::AWAKE;
        if r.flingy.sprite.is_some() {
            self.deep_park_step[ui] = dt;
            self.body_state[ui] = BODY_DETACHED;
            self.detached_deep.push_head(&mut self.body_links, slot);
        } else {
            self.body_state[ui] = BODY_NONE;
        }
        if self.in_pass9 {
            self.active_version = self.active_version.wrapping_add(1);
        }
    }

    /// `pass9_orig_next` is about to leave `active` mid-Pass-9 (`ChooseBefore` will jump to its
    /// new list): detach every deep sleeper with its exact `dt` before `links` changes.
    #[cold]
    #[inline(never)]
    fn detach_all_for_pass9_jump(&mut self, jump_slot: Slot) {
        let mut reached = false;
        let mut cur = self.active.head();
        while let Some(u) = cur.get() {
            cur = self.links[u.index()].next;
            if u == jump_slot {
                reached = true;
            }
            if is_parked_body(self.body_state[u.index()]) {
                let target_step = if reached {
                    self.body_step
                } else {
                    self.body_step + 1
                };
                let dt = target_step - self.deep_park_step[u.index()];
                self.detach_deep_unit(u, dt);
            }
        }
        self.pass9_fallback = true;
        self.next_deep_wake = u32::MAX;
    }

    /// Re-insert an active unit (not currently on `active_body`) back into [`Self::active_body`]
    /// at its exact [`Self::active`] order position.
    #[inline]
    pub(crate) fn reinsert_into_active_body(&mut self, slot: Slot) {
        let mut p = self.links[slot.index()].prev;
        while let Some(prev) = p.get() {
            if self.body_state[prev.index()] == BODY_ACTIVE {
                self.active_body
                    .insert_after(&mut self.body_links, prev, slot);
                self.body_state[slot.index()] = BODY_ACTIVE;
                return;
            }
            p = self.links[prev.index()].prev;
        }
        self.active_body.push_head(&mut self.body_links, slot);
        self.body_state[slot.index()] = BODY_ACTIVE;
    }

    /// Starting at `start` on [`Self::active`], return the first unit currently on
    /// [`Self::active_body`], skipping deep sleepers.
    #[inline]
    pub(crate) fn first_body_from(&self, mut cur: Slot) -> Slot {
        while let Some(s) = cur.get() {
            if self.body_state[s.index()] == BODY_ACTIVE {
                return s;
            }
            cur = self.links[s.index()].next;
        }
        Slot::NONE
    }
}

impl Game {
    /// A unit record as the game holds it: with any timers and status cycle deferred by deep
    /// sleep settled (`unit/body.rs`).
    pub fn unit(&self, slot: Slot) -> Unit {
        let mut unit = self.units[slot].clone();
        let bs = self.units.body_state[slot.index()];
        if is_parked_body(bs) {
            apply_parked_dt_to_copy(&mut unit, bs, self.units.deep_dt_for(slot));
        }
        unit
    }

    /// A unit's `order_wait` as the game holds it (materialized if deep-sleeping).
    pub fn unit_order_wait(&self, unit: Slot) -> u8 {
        let ui = unit.index();
        let w = self.units.records[ui].order_wait.get();
        if self.units.body_state[ui] == BODY_DEEP_NOTHING {
            advance_order_wait(w, self.units.deep_dt_for(unit))
        } else {
            w
        }
    }

    /// A unit's `order_timer` as the game holds it (materialized if deep-sleeping).
    pub fn unit_order_timer(&self, unit: Slot) -> u8 {
        let ui = unit.index();
        let t = self.units.records[ui].order_timer.get();
        match self.units.body_state[ui] {
            BODY_DEEP_NOTHING => t.saturating_sub(self.units.deep_dt_for(unit).min(255) as u8),
            BODY_DEEP_DISABLED => advance_disabled_order_timer(t, self.units.deep_dt_for(unit)),
            _ => t,
        }
    }

    /// A unit's `move_target_update_timer` as the game holds it (materialized if deep-sleeping).
    pub fn unit_move_target_update_timer(&self, unit: Slot) -> u8 {
        let ui = unit.index();
        let t = self.units.records[ui].move_target_update_timer.get();
        if is_parked_body(self.units.body_state[ui]) {
            t.saturating_sub(self.units.deep_dt_for(unit).min(255) as u8)
        } else {
            t
        }
    }

    /// A unit's `effects.cycle` as the game holds it (materialized if deep-sleeping).
    pub fn unit_status_cycle(&self, unit: Slot) -> u8 {
        let ui = unit.index();
        let c = self.units.records[ui].effects.cycle.get();
        if is_parked_body(self.units.body_state[ui]) {
            c.wrapping_add(self.units.deep_dt_for(unit) as u8) & 7
        } else {
            c
        }
    }

    /// Try to park a quiet `NOTHING_FAST` or `DISABLED_FAST` active unit into deep sleep at the
    /// end of its Pass 9 step `next_step`.
    #[inline]
    pub(crate) fn try_park_deep_sleeper(
        &mut self,
        unit: Slot,
        kind: u8,
        sprite: Slot,
        next_step: u32,
    ) {
        let ui = unit.index();
        // A deep sleeper runs no gate, so a unit whose gate has a spell mark to clear stays.
        let r = &self.units.records[ui];
        if kind == dormancy::NOTHING_FAST && (r.order_wait.0 > 8 || r.ai_spell_flags != 0) {
            return;
        }
        let wake_step = if let Some(s) = sprite.get() {
            let z = &mut self.sleep[s.index()];
            let left = z.left_raw();
            if left < DEEP_MIN_LEFT {
                return;
            }
            debug_assert!(z.sleeper.is_none());
            z.sleeper = unit;
            next_step + u32::from(left) + 1
        } else {
            u32::MAX
        };
        debug_assert_eq!(self.units.body_state[ui], BODY_ACTIVE);
        self.units
            .active_body
            .unlink(&mut self.units.body_links, unit);
        self.units
            .deep_sleepers
            .push_head(&mut self.units.body_links, unit);
        self.units.body_state[ui] = if kind == dormancy::NOTHING_FAST {
            BODY_DEEP_NOTHING
        } else {
            BODY_DEEP_DISABLED
        };
        self.units.dormant[ui] = dormancy::PARKED;
        self.units.deep_park_step[ui] = next_step;
        #[cfg(debug_assertions)]
        {
            self.units.deep_park_fields[ui] = deferred_fields(&self.units.records[ui]);
        }
        self.units.deep_wake_step[ui] = wake_step;
        if wake_step < self.units.next_deep_wake {
            self.units.next_deep_wake = wake_step;
        }
    }

    /// Bring a deep-sleeping active unit up to date and restore it to [`Units::active_body`].
    #[cold]
    #[inline(never)]
    pub(crate) fn materialize_deep_sleeper(&mut self, unit: Slot) {
        let ui = unit.index();
        let state = self.units.body_state[ui];
        if !is_parked_body(state) {
            return;
        }
        let dt = self.units.deep_dt_for(unit);
        self.units
            .deep_sleepers
            .unlink(&mut self.units.body_links, unit);
        let r = &mut self.units.records[ui];
        apply_parked_dt_to_copy(r, state, dt);
        let sprite = r.flingy.sprite;
        if let Some(s) = sprite.get() {
            let z = &mut self.sleep[s.index()];
            debug_assert_eq!(z.sleeper, unit);
            z.apply_deep_dt(dt as u16);
            z.sleeper = Slot::NONE;
        }
        self.units.dormant[ui] = dormancy_for_parked(state);
        self.units.reinsert_into_active_body(unit);
        if self.units.in_pass9 {
            self.units.active_version = self.units.active_version.wrapping_add(1);
        }
    }

    /// Materialize the sleeper recorded on `sprite` (either still deep-sleeping or `BODY_DETACHED`).
    #[cold]
    #[inline(never)]
    pub(crate) fn materialize_sprite_sleeper(&mut self, sprite: Slot, unit: Slot) {
        let ui = unit.index();
        let state = self.units.body_state[ui];
        if is_parked_body(state) {
            self.materialize_deep_sleeper(unit);
        } else if state == BODY_DETACHED {
            let dt = self.units.deep_park_step[ui];
            self.units
                .detached_deep
                .unlink(&mut self.units.body_links, unit);
            self.units.body_state[ui] = BODY_NONE;
            let z = &mut self.sleep[sprite.index()];
            debug_assert_eq!(z.sleeper, unit);
            z.apply_deep_dt(dt as u16);
            z.sleeper = Slot::NONE;
        } else {
            debug_assert!(
                false,
                "sprite {sprite:?} had sleeper {unit:?} in unexpected body_state {state}"
            );
            self.sleep[sprite.index()].sleeper = Slot::NONE;
        }
    }

    /// Insert `unit` at the second position of [`Units::active`]. A unit that left `active`
    /// mid-Pass-9 while deep-sleeping (`BODY_DETACHED`) has its sprite caught up first, so it
    /// rejoins the body lists as a plain active unit.
    pub(crate) fn activate_unit_second(&mut self, unit: Slot) {
        if self.units.body_state[unit.index()] == BODY_DETACHED {
            self.flush_detached_deep();
        }
        self.units.active_insert_second(unit);
    }

    /// Flush all units in [`Units::detached_deep`] so their sprites' sleep counters are caught up
    /// and their `sleeper` back-pointers cleared.
    #[cold]
    #[inline(never)]
    pub(crate) fn flush_detached_deep(&mut self) {
        while let Some(u) = self
            .units
            .detached_deep
            .pop_head(&mut self.units.body_links)
        {
            let ui = u.index();
            debug_assert_eq!(self.units.body_state[ui], BODY_DETACHED);
            let dt = self.units.deep_park_step[ui];
            self.units.body_state[ui] = BODY_NONE;
            let sprite = self.units.records[ui].flingy.sprite;
            if let Some(s) = sprite.get() {
                let z = &mut self.sleep[s.index()];
                if z.sleeper == u {
                    z.apply_deep_dt(dt as u16);
                    z.sleeper = Slot::NONE;
                }
            }
        }
    }

    /// Wake every deep sleeper whose sprite sleep expires on or before `next_step`, and recompute
    /// [`Units::next_deep_wake`].
    #[cold]
    #[inline(never)]
    pub(crate) fn wake_expired_deep_sleepers(&mut self, next_step: u32) {
        let mut min_wake = u32::MAX;
        let mut cur = self.units.deep_sleepers.head();
        while let Some(u) = cur.get() {
            cur = self.units.body_links[u.index()].next;
            let w = self.units.deep_wake_step[u.index()];
            if w <= next_step {
                self.materialize_deep_sleeper(u);
            } else if w < min_wake {
                min_wake = w;
            }
        }
        self.units.next_deep_wake = min_wake;
    }

    /// Materialize every deep sleeper (used on `body_step` wraparound or tests).
    #[cold]
    #[inline(never)]
    pub(crate) fn materialize_all_deep_sleepers(&mut self) {
        while let Some(u) = self.units.deep_sleepers.head().get() {
            self.materialize_deep_sleeper(u);
        }
        self.units.next_deep_wake = u32::MAX;
        if !self.units.detached_deep.is_empty() {
            self.flush_detached_deep();
        }
    }

    /// Rebuild [`Units::active_body`] from [`Units::active`] after a state import or fallback walk.
    #[cold]
    #[inline(never)]
    pub(crate) fn rebuild_active_body(&mut self) {
        self.units.active_body = List::EMPTY;
        self.units.deep_sleepers = List::EMPTY;
        self.units.detached_deep = List::EMPTY;
        self.units.body_links.fill(Link::UNLINKED);
        self.units.body_state.fill(BODY_NONE);
        let mut tail = Slot::NONE;
        let mut cur = self.units.active.head();
        while let Some(u) = cur.get() {
            cur = self.units.links[u.index()].next;
            if tail.is_none() {
                self.units
                    .active_body
                    .push_head(&mut self.units.body_links, u);
            } else {
                self.units
                    .active_body
                    .insert_after(&mut self.units.body_links, tail, u);
            }
            tail = u;
            self.units.body_state[u.index()] = BODY_ACTIVE;
        }
        self.units.body_dirty = false;
        self.units.next_deep_wake = u32::MAX;
    }

    /// Main-order timer walk (`restagger(8)`): sets `order_wait = 0..8` in exact active-list
    /// order. Deep sleepers catch up in place and keep sleeping from the new `order_wait`.
    pub(crate) fn restagger_main_order(&mut self) {
        let step = self.units.body_step;
        let mut w = 0u8;
        let mut cur = self.units.active.head();
        while let Some(u) = cur.get() {
            cur = self.units.links[u.index()].next;
            let ui = u.index();
            if self.units.body_state[ui] == BODY_DEEP_NOTHING {
                let dt = step - self.units.deep_park_step[ui];
                let r = &mut self.units.records[ui];
                if dt != 0 {
                    let dt8 = dt.min(255) as u8;
                    r.effects.cycle.0 = r.effects.cycle.0.wrapping_add(dt as u8) & 7;
                    r.order_timer.0 = r.order_timer.0.saturating_sub(dt8);
                    r.move_target_update_timer.0 = r.move_target_update_timer.0.saturating_sub(dt8);
                    if let Some(s) = r.flingy.sprite.get() {
                        self.sleep[s.index()].apply_deep_dt(dt as u16);
                    }
                    self.units.deep_park_step[ui] = step;
                }
                r.order_wait.0 = w;
            } else {
                self.units.records[ui].order_wait.0 = w;
            }
            #[cfg(debug_assertions)]
            if is_parked_body(self.units.body_state[ui]) {
                self.units.deep_park_fields[ui] = deferred_fields(&self.units.records[ui]);
            }
            w = (w + 1) & 7;
        }
    }

    /// Debug cross-check: `active_body` and `deep_sleepers` partition `active`, `active_body` is
    /// in exact `active` order, and every deep sleeper still satisfies all invariants.
    #[cfg(debug_assertions)]
    pub(crate) fn assert_deep_sleepers_exact(&self, has_ai: bool, after_pass9: bool) {
        let mut bcur = self.units.active_body.head();
        let mut deep_count = 0usize;
        let mut min_wake = u32::MAX;
        for u in self.units.active.iter(&self.units.links) {
            let ui = u.index();
            if bcur == u {
                debug_assert_eq!(self.units.body_state[ui], BODY_ACTIVE);
                debug_assert_ne!(self.units.dormant[ui], dormancy::PARKED);
                bcur = self.units.body_links[ui].next;
                continue;
            }
            let state = self.units.body_state[ui];
            debug_assert!(
                is_parked_body(state),
                "active unit {u:?} missing from active_body"
            );
            debug_assert_eq!(self.units.dormant[ui], dormancy::PARKED);
            debug_assert!(!has_ai, "unit {u:?} deep-sleeping while AI is active");
            debug_assert_eq!(
                self.dormant_kind(u),
                dormancy_for_parked(state),
                "deep-sleeping unit {u:?} changed without waking"
            );
            let r = &self.units.records[ui];
            debug_assert_eq!(
                deferred_fields(r),
                self.units.deep_park_fields[ui],
                "deep-sleeping unit {u:?} had a deferred field written without materializing"
            );
            if state == BODY_DEEP_NOTHING {
                debug_assert!(r.order_wait.0 <= 8);
                debug_assert_eq!(
                    r.ai_spell_flags, 0,
                    "deep-sleeping {u:?} holds a spell mark"
                );
            }
            let dt = self.units.body_step - self.units.deep_park_step[ui];
            let wake = self.units.deep_wake_step[ui];
            if wake < min_wake {
                min_wake = wake;
            }
            if let Some(s) = r.flingy.sprite.get() {
                let z = &self.sleep[s.index()];
                debug_assert_eq!(z.sleeper, u);
                let left = z.left_raw();
                debug_assert!(u32::from(left) >= dt, "sprite underflow for {u:?}");
                if !after_pass9 {
                    debug_assert!(u32::from(left) - dt > 0);
                }
                debug_assert_eq!(wake, self.units.deep_park_step[ui] + u32::from(left) + 1);
            } else {
                debug_assert_eq!(wake, u32::MAX);
            }
            deep_count += 1;
        }
        debug_assert!(bcur.is_none(), "stale unit left on active_body");
        let listed_deep = self
            .units
            .deep_sleepers
            .iter(&self.units.body_links)
            .count();
        debug_assert_eq!(listed_deep, deep_count);
        debug_assert!(self.units.next_deep_wake <= min_wake);
        debug_assert!(self.units.detached_deep.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::DamageCause;
    use broodling_rules::UnitId;

    #[test]
    fn advance_order_wait_matches_step_by_step() {
        for start in 0u8..=8 {
            let mut cur = start;
            for dt in 0u32..40 {
                assert_eq!(advance_order_wait(start, dt), cur, "start={start} dt={dt}");
                cur = if cur == 0 { 8 } else { cur - 1 };
            }
        }
    }

    #[test]
    fn advance_disabled_order_timer_matches_step_by_step() {
        for start in 0u8..=30 {
            let mut cur = start;
            for dt in 0u32..60 {
                assert_eq!(
                    advance_disabled_order_timer(start, dt),
                    cur,
                    "start={start} dt={dt}"
                );
                cur = cur.saturating_sub(1);
                if cur == 0 {
                    cur = 15;
                }
            }
        }
    }

    #[test]
    fn deep_sleep_matches_unparked_across_restagger_and_wake() {
        const DEPOT: u16 = 0x6d;
        const MINERAL: u16 = 0xb0;
        const GATEWAY: u16 = 0xa0;
        let mut a = crate::testkit::island_game();
        a.ai = None;
        a.players.kinds[11] = crate::setup::player_kind::NEUTRAL;
        let depot = a.create_unit(UnitId(DEPOT), 600, 600, 0).expect("depot");
        assert!(a.finish_unit(depot));
        let mineral = a
            .create_unit(UnitId(MINERAL), 800, 600, 11)
            .expect("mineral");
        assert!(a.finish_unit(mineral));
        let gw = a
            .create_unit(UnitId(GATEWAY), 1000, 600, 0)
            .expect("gateway");
        assert!(a.finish_unit(gw));
        a.units[gw].status_flags |= crate::unit::status::DISABLED;
        let mut b = a.clone();
        let (mut saw_deep, mut saw_disabled) = (false, false);
        for frame in 0..220 {
            if frame == 180 {
                a.damage_unit(depot, 256, Slot::NONE, 1, false, DamageCause::Weapon);
                b.damage_unit(depot, 256, Slot::NONE, 1, false, DamageCause::Weapon);
            }
            a.step_frame(&[]);
            b.materialize_all_deep_sleepers();
            b.units.dormant.fill(0);
            b.step_frame(&[]);
            saw_deep |= a.units.body_state[depot.index()] == BODY_DEEP_NOTHING
                && a.units.body_state[mineral.index()] == BODY_DEEP_NOTHING;
            saw_disabled |= a.units.body_state[gw.index()] == BODY_DEEP_DISABLED;
            for u in [depot, mineral, gw] {
                assert_eq!(a.unit_order_wait(u), b.unit_order_wait(u));
                assert_eq!(a.unit_order_timer(u), b.unit_order_timer(u));
                assert_eq!(
                    a.unit_move_target_update_timer(u),
                    b.unit_move_target_update_timer(u)
                );
                assert_eq!(a.unit_status_cycle(u), b.unit_status_cycle(u));
                assert_eq!(a.unit(u), b.unit(u));
                assert_eq!(format!("{:?}", a.unit(u)), format!("{:?}", b.unit(u)));
            }
            if frame % 25 == 0 || frame == 180 || frame == 219 {
                assert!(a.export() == b.export(), "export diverged at frame {frame}");
                assert_eq!(
                    a.state_hash(0, false),
                    b.state_hash(0, false),
                    "state_hash diverged at frame {frame}"
                );
            }
        }
        assert!(saw_deep, "expected depot and mineral to enter deep sleep");
        assert!(saw_disabled, "expected unpowered gateway to deep-sleep");
    }

    /// A single unload writes the transport's order timer: a deep-sleeping Bunker counts it
    /// down from the unload on, as one never parked does.
    #[test]
    fn an_unload_from_a_deep_sleeping_bunker_matches_unparked() {
        const BUNKER: u16 = 0x7d;
        const MARINE: u16 = 0x00;
        let mut a = crate::testkit::island_game();
        a.ai = None;
        let b = a.create_unit(UnitId(BUNKER), 600, 600, 0).expect("bunker");
        assert!(a.finish_unit(b));
        let m = a.create_unit(UnitId(MARINE), 700, 600, 0).expect("marine");
        assert!(a.finish_unit(m));
        a.load_unit_into_transport(m, b);
        for _ in 0..60 {
            a.step_frame(&[]);
        }
        assert!(is_parked_body(a.units.body_state[b.index()]), "parked");
        let mut c = a.clone();
        c.materialize_all_deep_sleepers();
        c.units.dormant.fill(0);
        assert!(a.try_unload_unit(m), "unloaded");
        assert!(c.try_unload_unit(m), "unloaded");
        for frame in 0..20 {
            a.step_frame(&[]);
            c.materialize_all_deep_sleepers();
            c.units.dormant.fill(0);
            c.step_frame(&[]);
            assert_eq!(
                a.unit_order_timer(b),
                c.unit_order_timer(b),
                "frame {frame}"
            );
            assert!(a.export() == c.export(), "export diverged at frame {frame}");
        }
    }
}
