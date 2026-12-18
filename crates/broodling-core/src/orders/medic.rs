//! The Medic (`spells.md` 2.1): the heal target search, one heal, and the orders 0xAF (idle,
//! gated), 0xB0 (heal), 0xB1 (heal move), 0xB2 (hold position) and 0xB3 (heal to idle), the last
//! four every frame.

use crate::ai::UnitAi;
use crate::finder::{Origin, Rect};
use crate::flingy::Target;
use crate::flingy::flags as fl;
use crate::game::Game;
use crate::list::Slot;
use crate::orders::{NO_FOW, QueuedOrder};
use crate::timers::is_disabled;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;

/// The Healing tech.
const HEALING: u8 = 0x22;
const MEDIC_HEAL: OrderId = OrderId(0xb0);
const MEDIC_MOVE: OrderId = OrderId(0xb1);
const MEDIC_TO_IDLE: OrderId = OrderId(0xb3);
const COMPUTER_AI: OrderId = OrderId(0x9c);
const COMPUTER_RETURN: OrderId = OrderId(0xa3);
const MEDIC: u16 = 0x22;
/// Half the side of the square searched for a heal target.
const SEARCH: i16 = 0xa0;
/// How close a Medic heals from, box to box.
const REACH: i32 = 30;
/// The most hit points (1/256) one heal restores.
const MAX_HEAL: u32 = 0xc8;

/// What one heal attempt did (`medic_try_heal_target`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Heal {
    Failed,
    Healed,
    NoEnergy,
    OutOfRange,
}

impl Game {
    /// `find_medic_heal_target`: with Healing, for a Medic without AI the nearest
    /// unit within 160 of it that is not being healed, not a hallucination and can be healed;
    /// for one with AI, [`Self::ai_medic_heal_target`].
    pub(crate) fn find_medic_heal_target(&mut self, m: Slot) -> Option<Slot> {
        let player = self.units[m].player;
        if !self.tech_use_not_refused(HEALING, player, m) {
            return None;
        }
        if self.units[m].ai != UnitAi::None {
            return self.ai_medic_heal_target(m);
        }
        if player >= 8 || self.units[m].status_flags & status::HALLUCINATION != 0 {
            return None;
        }
        let p = self.unit_pos(m);
        let area = Rect::new(
            p.x.wrapping_sub(SEARCH),
            p.y.wrapping_sub(SEARCH),
            p.x.wrapping_add(SEARCH),
            p.y.wrapping_add(SEARCH),
        );
        let o = Origin {
            x: p.x,
            y: p.y,
            unit: Some(m),
        };
        let row = &self.players.alliances[usize::from(player)];
        let mut allies = 0u16;
        for (q, &a) in row.iter().enumerate().take(8) {
            allies |= u16::from(a != 0) << q;
        }
        if !self.finder.generation_window_open() {
            let mut found = self.query.take();
            let listed = self.finder.nearest_candidates(o, area, |c| {
                if self.medic_heal_eligible(m, c, allies) {
                    found.push(c);
                }
            });
            if listed {
                let best = if found.is_empty() {
                    None
                } else {
                    debug_assert!(self.finder_extent_holds());
                    let extent = self.finder.extent();
                    let pos = |u: Slot| {
                        let q = self.unit_pos(u);
                        (q.x, q.y)
                    };
                    let eligible = |c: Slot| self.medic_heal_eligible(m, c, allies);
                    self.finder
                        .nearest_among(o, area, pos, found.iter().copied(), extent, eligible)
                };
                #[cfg(debug_assertions)]
                {
                    let pos = |u: Slot| {
                        let q = self.unit_pos(u);
                        (q.x, q.y)
                    };
                    let eligible = |c: Slot| self.medic_heal_eligible(m, c, allies);
                    debug_assert_eq!(best, self.finder.nearest(o, area, pos, eligible));
                }
                found.clear();
                self.query.give(found);
                return best;
            }
            found.clear();
            self.query.give(found);
        }
        let pos = |u: Slot| {
            let q = self.unit_pos(u);
            (q.x, q.y)
        };
        let eligible = |c: Slot| self.medic_heal_eligible(m, c, allies);
        self.finder.nearest(o, area, pos, eligible)
    }

    /// Candidate predicate for [`Self::find_medic_heal_target`] when `m` is a non-hallucinated
    /// player-0..7 Medic and `allies` holds its allied players in bits 0..8.
    #[inline]
    fn medic_heal_eligible(&self, m: Slot, c: Slot, allies: u16) -> bool {
        let u = &self.units[c];
        u.player < 8
            && allies & (1u16 << u.player) != 0
            && u.effects.being_healed == 0
            && u.status_flags & (status::HALLUCINATION | status::FLYING) == 0
            && c != m
            && {
                let flags = units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()];
                flags & special_ability::ORGANIC_UNIT != 0 && flags & special_ability::BUILDING == 0
            }
            && u.flingy.hp < self.unit_hit_points(u.unit_id.index())
            && !is_disabled(u)
    }

    /// The search of a Medic with AI, over its own player's whole unit list:
    /// every unit shown, complete, not being healed and healable is a candidate. From the first
    /// candidate that is itself a Medic to the list's end, each unit in Medic Heal (0xB0), or
    /// with it first in its queue, strikes the first candidate equal to its (or that order's)
    /// target; with no Medic among the candidates nothing is struck. The nearest left
    /// (`approximate_distance`, the first of equals) wins.
    fn ai_medic_heal_target(&mut self, m: Slot) -> Option<Slot> {
        let player = self.units[m].player;
        let mut found = self.query.take();
        let mut first_medic = Slot::NONE;
        let mut u = self.units.players[usize::from(player)].head();
        while let Some(c) = u.get() {
            let x = &self.units[c];
            if !self.removed_or_dying(c)
                && !self.sprite_hidden(c)
                && x.status_flags & status::COMPLETED != 0
                && x.effects.being_healed == 0
                && self.medic_can_heal(m, c)
                && x.status_flags & status::HALLUCINATION == 0
            {
                if first_medic.is_none() && x.unit_id.0 == MEDIC {
                    first_medic = c;
                }
                found.push(c);
            }
            u = crate::list::next_of(&self.units.player_links, c);
        }
        let mut h = first_medic;
        while let Some(o) = h.get() {
            let healing = if self.units[o].order == MEDIC_HEAL {
                Some(self.units[o].order_target.unit)
            } else {
                let head = self.units[o].order_queue.head().get();
                head.filter(|&q| self.orders.arena[q].order == MEDIC_HEAL)
                    .map(|q| self.orders.arena[q].target.unit)
            };
            if let Some(t) = healing
                && let Some(e) = found.iter_mut().find(|e| **e == t)
            {
                *e = Slot::NONE;
            }
            h = crate::list::next_of(&self.units.player_links, o);
        }
        let at = self.unit_pos(m);
        // The game's starting distance.
        let mut best = (0x5f5_e0ff, None);
        for &c in found.iter().filter(|c| c.is_some()) {
            let q = self.unit_pos(c);
            let d = crate::geom::approximate_distance(
                i32::from(q.x) - i32::from(at.x),
                i32::from(q.y) - i32::from(at.y),
            ) as u32;
            if d < best.0 {
                best = (d, Some(c));
            }
        }
        found.clear();
        self.query.give(found);
        best.1
    }

    /// `medic_can_heal_target(m, t)`.
    fn medic_can_heal(&self, m: Slot, t: Slot) -> bool {
        if t.is_none() || t == m {
            return false;
        }
        let (mu, tu) = (&self.units[m], &self.units[t]);
        let flags = units::SPECIAL_ABILITY_FLAGS[tu.unit_id.index()];
        mu.status_flags & status::HALLUCINATION == 0
            && flags & special_ability::ORGANIC_UNIT != 0
            && flags & special_ability::BUILDING == 0
            && tu.status_flags & status::FLYING == 0
            && !self.units_are_enemies(m, t)
            && mu.player < 8
            && tu.player < 8
            && tu.flingy.hp < self.unit_hit_points(tu.unit_id.index())
            && !is_disabled(tu)
    }

    /// `medic_try_heal_target(m, t)`: a target already being healed is swapped for
    /// a new search's; then within reach, up to 200 (1/256) hit points for half that in energy.
    fn medic_try_heal(&mut self, m: Slot, t: Slot) -> Heal {
        let player = self.units[m].player;
        if !self.tech_use_not_refused(HEALING, player, m) || !self.medic_can_heal(m, t) {
            return Heal::Failed;
        }
        let mut t = t;
        if self.units[t].effects.being_healed != 0 {
            let Some(n) = self.find_medic_heal_target(m) else {
                return Heal::Failed;
            };
            t = n;
            self.set_medic_target(m, t);
            self.update_move_target_unit(m, t);
        }
        if !self.units_within(m, t, REACH) {
            return Heal::OutOfRange;
        }
        let tu = &self.units[t];
        let missing = self
            .unit_hit_points(tu.unit_id.index())
            .wrapping_sub(tu.flingy.hp) as u32;
        let a = missing.min(MAX_HEAL);
        let cost = (a >> 1) as u16;
        if self.lacks_energy(m, cost) {
            return Heal::NoEnergy;
        }
        self.spend_energy(m, cost);
        self.add_hitpoints(t, a as i32);
        self.wake_unit(t);
        self.units[t].effects.being_healed = 1;
        Heal::Healed
    }

    /// `set_unit_order_target`: the unit and its position.
    fn set_medic_target(&mut self, m: Slot, t: Slot) {
        self.units[m].order_target = Target {
            pos: self.unit_pos(t),
            unit: t,
        };
        self.units.note_ref(t);
    }

    /// 0xAF Medic (`order_medic_idle`), gated: a heal target starts Medic Heal. A
    /// Medic with AI first tries a spell, and with no target goes back to Computer AI, or, as a
    /// guard away from home, returns there (0xA3).
    pub(crate) fn order_medic_idle(&mut self, m: Slot) {
        let ai = self.units[m].ai;
        if ai != UnitAi::None && self.ai_spell_cast(m, false) {
            return;
        }
        if let Some(t) = self.find_medic_heal_target(m) {
            self.issue_immediate_order_without_target(m, MEDIC_HEAL);
            self.set_medic_target(m, t);
            self.update_move_target_unit(m, t);
            return;
        }
        match ai {
            UnitAi::None => {}
            UnitAi::Guard(g) => {
                let home = self.ai().guards.rec[usize::from(g)].home;
                if self.unit_pos(m) != home {
                    let target = Target {
                        pos: home,
                        unit: Slot::NONE,
                    };
                    self.issue_immediate_order(m, COMPUTER_RETURN, target, NO_FOW);
                }
            }
            _ => self.issue_immediate_order_without_target(m, COMPUTER_AI),
        }
    }

    /// 0xB0 Medic Heal (`order_medic_heal`), every frame.
    pub(crate) fn order_medic_heal(&mut self, m: Slot) {
        let r = self.medic_try_heal(m, self.units[m].order_target.unit);
        if r == Heal::Failed {
            self.stop_moving(m);
            return self.begin_next_queued_or_idle_order(m);
        }
        let t = self.units[m].order_target.unit;
        if self.units[m].order_state == 0 {
            // A false return from the update has already activated the next order; this
            // activates again.
            if t.is_none() || !self.update_move_target_unit_if_ready(m, t) || self.reached(m) == 2 {
                return self.begin_next_queued_or_idle_order(m);
            }
            if self.units_within(m, t, REACH) {
                self.stop_moving(m);
                self.units[m].order_state = 1;
            }
        } else if self.units[m].order_state == 1 {
            if r == Heal::Healed {
                self.medic_healing(m, t);
            } else {
                self.units[m].order_state = 0;
            }
        }
    }

    /// A heal landed: the healing animation and the return to idle queued ahead, unless already
    /// running, then face the target.
    fn medic_healing(&mut self, m: Slot, t: Slot) {
        if self.units[m].flingy.order_signal & 1 == 0 {
            self.unit_set_animation(m, Animation::SpecialState1, true);
            if self.first_queued(m) != Some(MEDIC_TO_IDLE) {
                self.prepend_order(m, MEDIC_TO_IDLE, Target::default());
            }
        }
        let p = self.unit_pos(t);
        self.set_facing_target(m, p);
    }

    /// 0xB1 Heal Move (`order_medic_move`), every frame.
    pub(crate) fn order_medic_move(&mut self, m: Slot) {
        let u = self.units[m].order_target.unit;
        if u.is_some() && self.medic_can_heal(m, u) {
            self.issue_immediate_order_without_target(m, MEDIC_HEAL);
            self.set_medic_target(m, u);
            self.update_move_target_unit(m, u);
            return;
        }
        if u.is_some() {
            self.units[m].order_target.pos = self.unit_pos(u);
        }
        // `unit_update_move_target_position_if_ready`: a refusal by a Medic with
        // AI ends the step.
        if self.units[m].move_target_update_timer.0 == 0 {
            let p = self.units[m].order_target.pos;
            if !self.update_move_target_position(m, p) {
                return;
            }
        }
        if self.reached(m) != 0 {
            return self.begin_next_queued_or_idle_order(m);
        }
        if self.units[m].order_timer.0 != 0 {
            return;
        }
        self.units[m].order_timer.0 = 15;
        let Some(t) = self.find_medic_heal_target(m) else {
            return;
        };
        let old = self.units[m].order_target;
        self.issue_immediate_order(m, MEDIC_HEAL, old, NO_FOW);
        self.update_move_target_unit(m, t);
        self.set_medic_target(m, t);
        self.append_order(
            m,
            QueuedOrder {
                order: MEDIC_MOVE,
                fow: NO_FOW,
                target: old,
            },
        );
    }

    /// 0xB2 Medic Hold Position (`order_medic_hold_position`), every frame.
    pub(crate) fn order_medic_hold_position(&mut self, m: Slot) {
        if self.units[m].order_state == 0 {
            self.stop_moving_and_reset_target_waypoint(m);
            self.flag_auto_attack(m);
            self.units[m].order_state = 1;
            self.unit_set_animation(m, Animation::WalkingToIdle, true);
        }
        let r = self.medic_try_heal(m, self.units[m].order_target.unit);
        if r == Heal::Healed {
            let t = self.units[m].order_target.unit;
            return self.medic_healing(m, t);
        }
        if r == Heal::OutOfRange {
            self.units[m].order_target.unit = Slot::NONE;
        }
        self.unit_set_animation(m, Animation::WalkingToIdle, true);
        if self.units[m].order_timer.0 != 0 {
            return;
        }
        self.units[m].order_timer.0 = 15;
        match self.find_medic_heal_target(m) {
            Some(t) => self.set_medic_target(m, t),
            None => self.units[m].order_target.unit = Slot::NONE,
        }
    }

    /// 0xB3 Medic Heal, to idle (`order_medic_heal_to_idle`), every frame.
    pub(crate) fn order_medic_heal_to_idle(&mut self, m: Slot) {
        if self.units[m].flingy.flags & fl::MOVING == 0 {
            self.unit_set_animation(m, Animation::WalkingToIdle, true);
        }
        self.begin_next_clearing(m);
    }
}
