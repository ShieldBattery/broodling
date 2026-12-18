//! Body-dormant units (`unit-timers.md` 7; not the Dormant movement state): a unit whose
//! timers have nothing to do but count down takes a short body step that does only that and
//! the order gate.
//!
//! The timers of a completed unit at rest (no weapon cooldown, death timer, status effect or
//! heal mark, nothing to regenerate, drain or burn) count the order timer and the move-target
//! update timer down, count the status cycle, whose wrap finds every status timer at 0, and
//! clear a heal mark that is already 0. What the order step then does depends on the order:
//!
//! - **Gated** (an order with no every-frame body, the unit not disabled or webbed): count the
//!   order wait down, and when it runs, the gated body. Nothing with an empty queue needs no
//!   call; any other gated body runs as it would.
//! - **Disabled** by the disabled flag alone, whatever the order but those handled first: the
//!   order timer is reloaded to 15 at 0, and nothing else runs.
//!
//! The secondary order must have no body. [`Game::dormant_kind`] tells which of these holds;
//! it reads neither the countdowns nor the status cycle nor the order wait, so a dormant step
//! that runs no gated body leaves it as it was.
//!
//! After a body step that ran anything else, the unit's kind (`Units::dormant`) is set to the
//! test; while it is set the unit takes [`Game::step_dormant_body`] instead of the timers and
//! the order steps. Every write that can change the test from outside the unit's own step
//! clears it first ([`Game::wake_unit`]): an order, a queued order or a secondary order, damage,
//! a status effect, energy taken, the disabled, web and cloak flags, a medic's heal, a stop, a
//! move target, a type or owner change, an energy upgrade (researched, or gained by the owner
//! with a unit that changed hands) and the weapon cooldowns an unloaded passenger is given. A
//! debug build checks the test at every dormant step.

use crate::game::Game;
use crate::list::Slot;
use crate::orders::step::{ORDER_KIND, kind, secondary_body};
use crate::timers::{TIMER_CLASS, burns, class, countdown, status_idle};
use crate::unit::{max_energy, status};

/// The values of `Units::dormant`.
pub(crate) mod dormancy {
    /// The body step runs in full.
    pub const AWAKE: u8 = 0;
    /// Countdowns and the gate (with subunit or `effects.cycle >= 8`).
    pub const GATED: u8 = 1;
    /// Countdowns and the disabled unit's order timer reload (with subunit or `effects.cycle >= 8`).
    pub const DISABLED: u8 = 2;
    /// Completed, idle-status Zergling on a gated order with no subunit: skips `step_unit_timers`
    /// and `step_order`, opening the gate every frame.
    pub const ZERGLING_FAST: u8 = 3;
    /// [`DISABLED`] with no subunit and `effects.cycle < 8`.
    pub const DISABLED_FAST: u8 = 4;
    /// [`GATED`] with no subunit and `effects.cycle < 8`.
    pub const GATED_FAST: u8 = 5;
    /// [`GATED_FAST`] with order `NOTHING` (empty queue) or unarmed `NEUTRAL`, not an Interceptor.
    pub const NOTHING_FAST: u8 = 6;
    /// Parked off `active_body` in deep sleep (`unit/body.rs`).
    pub const PARKED: u8 = 7;
}

/// Nothing (0x17).
const NOTHING: u8 = 0x17;
/// Neutral (0xA2): idle neutral units (mineral fields, geysers, neutral buildings).
const NEUTRAL: u8 = 0xa2;
/// The Interceptor, whose gate can make the computer AI focus its Carrier.
const INTERCEPTOR: u16 = 0x49;

impl Game {
    /// The unit's next body step must run in full.
    #[inline]
    pub(crate) fn wake_unit(&mut self, unit: Slot) {
        let ui = unit.index();
        if self.units.dormant[ui] == dormancy::PARKED {
            self.materialize_deep_sleeper(unit);
        }
        self.units.dormant[ui] = dormancy::AWAKE;
    }

    /// [`Self::wake_unit`] for every unit of the player: its upgrades changed.
    pub(crate) fn wake_player_units(&mut self, player: u8) {
        let mut cur = self.units.players[usize::from(player)].head();
        while let Some(unit) = cur.get() {
            let ui = unit.index();
            if self.units.dormant[ui] == dormancy::PARKED {
                self.materialize_deep_sleeper(unit);
            }
            self.units.dormant[ui] = dormancy::AWAKE;
            cur = self.units.player_links[ui].next;
        }
    }

    /// The timers and the order step of a dormant unit of kind `kind`. True if they changed
    /// nothing but the countdowns, the status cycle and the order wait.
    #[inline]
    pub(crate) fn step_dormant_body(&mut self, unit: Slot, kind: u8) -> bool {
        debug_assert!(
            self.dormant_kind(unit) == kind,
            "unit {unit:?} slept through a change: {}",
            self.why_awake(unit)
        );
        let u = &mut self.units[unit];
        u.order_timer.0 = countdown(u.order_timer.0);
        u.move_target_update_timer.0 = countdown(u.move_target_update_timer.0);
        let cycle = u.effects.cycle.0.wrapping_add(1);
        u.effects.cycle.0 = if cycle >= 8 { 0 } else { cycle };
        if kind == dormancy::DISABLED || kind == dormancy::DISABLED_FAST {
            // `ai_focus_disabled`: nothing holds the unit but the flag, so no AI is told.
            if u.order_timer.0 == 0 {
                u.order_timer.0 = 15;
            }
            return true;
        }
        if kind == dormancy::ZERGLING_FAST {
            self.run_gated_body(unit);
            return false;
        }
        let read = u.order_wait.0;
        u.order_wait.0 = read.wrapping_sub(1);
        if read != 0 {
            return true;
        }
        // Nothing with an empty queue (or unarmed Neutral with no attacker) does nothing, and
        // neither does the gate's AI air focus for a unit with no acid spores that is not an
        // Interceptor.
        if ((u.order.0 == NOTHING && u.order_queue.is_empty())
            || (u.order.0 == NEUTRAL && u.previous_attacker.is_none()))
            && u.ai_spell_flags == 0
            && u.unit_id.0 != INTERCEPTOR
        {
            u.order_wait.0 = crate::cadence::ORDER_WAIT_AFTER_RUN;
            return true;
        }
        self.run_gated_body(unit);
        false
    }

    /// Which dormant step the unit's next body step (timers, main order, secondary order; not
    /// the subunit or the sprite) amounts to, or [`dormancy::AWAKE`].
    pub(crate) fn dormant_kind(&self, unit: Slot) -> u8 {
        let u = &self.units.records[unit.index()];
        let flags = u.status_flags;
        // Incomplete or webbed units always run in full.
        if flags & (status::COMPLETED | status::CANNOT_ATTACK) != status::COMPLETED {
            return dormancy::AWAKE;
        }
        let order = ORDER_KIND[usize::from(u.order.0)];
        let dormancy = if flags & status::DISABLED == 0 {
            if order != kind::GATED || secondary_body(u.secondary_order.0) {
                return dormancy::AWAKE;
            }
            dormancy::GATED
        } else {
            if order == kind::FIRST {
                return dormancy::AWAKE;
            }
            dormancy::DISABLED
        };
        let id = u.unit_id.index();
        let class = TIMER_CLASS[id];
        if (class & class::ZERGLING != 0
            && (dormancy != dormancy::GATED || u.subunit.is_some() || u.effects.cycle.0 >= 8))
            || u.secondary_order.0 == 0x95
            || (u.cooldowns[0] | u.cooldowns[1] | u.cooldowns[2]) != 0
            || u.death_timer != 0
            || u.effects.being_healed != 0
        {
            return dormancy::AWAKE;
        }
        if class & (class::SHIELDS | class::REGENERATES | class::SPELLCASTER | class::TERRAN) != 0 {
            let rules = self.rules_overrides.as_deref();
            if class & class::SHIELDS != 0 {
                let max = i32::from(match rules {
                    Some(o) => o.unit_shields[id],
                    None => broodling_rules::generated::units::SHIELD_AMOUNT[id],
                }) << 8;
                if u.shields != max {
                    return dormancy::AWAKE;
                }
            }
            if class & class::REGENERATES != 0 && u.flingy.hp > 0 {
                let max = match rules {
                    Some(o) => o.unit_hit_points[id],
                    None => broodling_rules::generated::units::HIT_POINTS[id],
                };
                if u.flingy.hp != max {
                    return dormancy::AWAKE;
                }
            }
            if class & class::SPELLCASTER != 0
                && flags & status::HALLUCINATION == 0
                && !self.energy_at_rest(unit)
            {
                return dormancy::AWAKE;
            }
            if class & class::TERRAN != 0
                && (flags & status::GROUNDED_BUILDING != 0 || class & class::FLYING_BUILDING != 0)
            {
                let max = match rules {
                    Some(o) => o.unit_hit_points[id],
                    None => broodling_rules::generated::units::HIT_POINTS[id],
                };
                if (u.flingy.hp != max || max <= 0) && burns(u.flingy.hp, max) {
                    return dormancy::AWAKE;
                }
            }
        }
        if !status_idle(u) {
            return dormancy::AWAKE;
        }
        if class & class::ZERGLING != 0 {
            return dormancy::ZERGLING_FAST;
        }
        if u.subunit.is_none() && u.effects.cycle.0 < 8 {
            if dormancy == dormancy::GATED {
                if u.unit_id.0 != INTERCEPTOR
                    && ((u.order.0 == NOTHING && u.order_queue.is_empty())
                        || (u.order.0 == NEUTRAL && self.neutral_is_nothing(unit)))
                {
                    return dormancy::NOTHING_FAST;
                }
                return dormancy::GATED_FAST;
            }
            return dormancy::DISABLED_FAST;
        }
        dormancy
    }

    /// True if a `NEUTRAL`-ordered unit has no attacker and cannot be alerted as a neighbor.
    #[inline(never)]
    fn neutral_is_nothing(&self, unit: Slot) -> bool {
        self.units[unit].previous_attacker.is_none() && !self.has_attack_capability(unit)
    }

    /// A spellcaster's energy step changes nothing: it pays no cloak upkeep and its energy is
    /// at its cap.
    #[inline(never)]
    fn energy_at_rest(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        if u.status_flags & status::INVISIBILITY != 0
            && u.status_flags & status::PASSIVELY_CLOAKED == 0
        {
            return false;
        }
        let cap = if u.unit_id.0 == 0x3f && u.order.0 == 0x6a && u.order_state == 0 {
            0x3200
        } else {
            max_energy(u.unit_id, |up| self.players.upgrade_level(u.player, up))
        };
        u.energy == cap
    }

    /// Debug builds: from now on, check a sample of the short body steps (about one unit a
    /// frame) against the full step, run on a copy of the game, and panic where they differ.
    #[cfg(debug_assertions)]
    pub fn check_dormant_steps(&mut self) {
        self.units.dormant_check = Some(u32::MAX);
    }

    /// The copy of the game after the unit's full timers and orders, if this step is sampled.
    #[cfg(debug_assertions)]
    pub(crate) fn full_body_for_check(&mut self, unit: Slot) -> Option<Box<Self>> {
        let last = self.units.dormant_check?;
        if last == self.frame
            || !(unit.index() as u32)
                .wrapping_add(self.frame)
                .is_multiple_of(4)
        {
            return None;
        }
        self.units.dormant_check = Some(self.frame);
        let mut full = Box::new(self.clone());
        full.units.dormant_check = None;
        full.step_unit_timers(unit);
        full.step_order(unit);
        full.step_secondary_order(unit);
        Some(full)
    }

    /// Panic unless the short step left the units, the random number generator and the pools
    /// as the full step did.
    #[cfg(debug_assertions)]
    pub(crate) fn check_short_body(&self, unit: Slot, full: Option<Box<Self>>) {
        let Some(full) = full else {
            return;
        };
        let i = unit.index();
        assert_eq!(
            full.units.records[i], self.units.records[i],
            "the short body step of unit {unit:?} at frame {} differs from the full step",
            self.frame
        );
        assert!(
            full.units.records == self.units.records
                && full.units.links == self.units.links
                && full.rng == self.rng
                && full.orders.used() == self.orders.used()
                && full.images.count().used() == self.images.count().used()
                && full.sprites.count().used() == self.sprites.count().used(),
            "the short body step of unit {unit:?} at frame {} changed other state than the full              step",
            self.frame
        );
    }

    /// What keeps the unit from its recorded kind, for the debug check's message.
    fn why_awake(&self, unit: Slot) -> String {
        let u = &self.units[unit];
        format!(
            "kind {} recorded, {} now; type {:#x}, order {:#x}, secondary {:#x}, flags {:#x}, \
             cooldowns {:?}, death timer {}, healed {}, hp {}, shields {}, energy {}, \
             status idle {}, frame {}",
            self.units.dormant[unit.index()],
            self.dormant_kind(unit),
            u.unit_id.0,
            u.order.0,
            u.secondary_order.0,
            u.status_flags,
            u.cooldowns,
            u.death_timer,
            u.effects.being_healed,
            u.flingy.hp,
            u.shields,
            u.energy,
            status_idle(u),
            self.frame,
        )
    }
}

#[cfg(test)]
mod tests {
    use broodling_rules::UnitId;

    /// A unit that changes hands can bring its new owner an energy upgrade, which raises the
    /// cap under that owner's units resting at the old one: they wake, and the game goes on as
    /// one whose units are never dormant does.
    #[test]
    fn an_upgrade_gained_with_a_unit_wakes_the_new_owners_units() {
        const GHOST: u16 = 0x01;
        const MOEBIUS_REACTOR: usize = 0x15;
        let mut a = crate::testkit::island_game();
        let place = |g: &mut crate::game::Game, player: u8, x: i16| {
            let u = g
                .create_unit(UnitId(GHOST), x, 900, player)
                .expect("created");
            assert!(g.finish_unit(u), "placed");
            u
        };
        let resting = place(&mut a, 1, 400);
        let given = place(&mut a, 0, 1500);
        a.players.upgrade_level[0][MOEBIUS_REACTOR] = 1;
        a.units[resting].energy = 0xc800;
        for _ in 0..40 {
            a.step_frame(&[]);
        }
        assert_ne!(a.units.dormant[resting.index()], 0, "at rest");
        let mut b = a.clone();
        for frame in 0..40 {
            if frame == 0 {
                a.give_unit(given, 1);
                b.give_unit(given, 1);
            }
            b.materialize_all_deep_sleepers();
            b.units.dormant.fill(0);
            a.step_frame(&[]);
            b.step_frame(&[]);
            assert!(a.export() == b.export(), "frame {frame}");
        }
        assert!(a.units[resting].energy > 0xc800, "the cap rose");
    }

    /// A unit at rest under Nothing that holds an AI spell mark in a game without AI (only an
    /// imported state brings one) clears it at its next gate, as one never dormant does, and
    /// does not deep-sleep while it holds one.
    #[test]
    fn a_spell_mark_without_ai_is_cleared_at_the_gate() {
        use super::dormancy;
        const DEPOT: u16 = 0x6d;
        let mut g = crate::testkit::island_game();
        g.ai = None;
        let depot = g.create_unit(UnitId(DEPOT), 600, 600, 0).expect("depot");
        assert!(g.finish_unit(depot));
        for _ in 0..60 {
            g.step_frame(&[]);
        }
        assert_eq!(g.units.dormant[depot.index()], dormancy::PARKED, "parked");
        for wait in [0, 5] {
            let mut a = g.clone();
            a.materialize_deep_sleeper(depot);
            assert_eq!(a.units.dormant[depot.index()], dormancy::NOTHING_FAST);
            a.units[depot].ai_spell_flags = 1;
            a.units[depot].order_wait.0 = wait;
            let mut b = a.clone();
            for frame in 0..20 {
                b.materialize_all_deep_sleepers();
                b.units.dormant.fill(0);
                a.step_frame(&[]);
                b.step_frame(&[]);
                assert_eq!(
                    a.units[depot].ai_spell_flags, b.units[depot].ai_spell_flags,
                    "wait {wait}, frame {frame}"
                );
                assert!(a.export() == b.export(), "wait {wait}, frame {frame}");
            }
            assert_eq!(a.units[depot].ai_spell_flags, 0, "wait {wait}");
        }
    }
}
