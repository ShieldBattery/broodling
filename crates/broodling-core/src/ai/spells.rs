//! The computer's spell casts (`computer-ai-spells.md`): `ai_spell_cast` and its per-type
//! chains, the order it gives and the target marks, and the casting order's own test of the
//! target for a unit with AI.

use super::{PLAYERS, flag};
use crate::game::Game;
use crate::list::Slot;
use broodling_rules::OrderId;

const GHOST: u16 = 0x01;
const SCIENCE_VESSEL: u16 = 0x09;
const BATTLECRUISER: u16 = 0x0c;
const MEDIC: u16 = 0x22;
const QUEEN: u16 = 0x2d;
const DEFILER: u16 = 0x2e;
const CORSAIR: u16 = 0x3c;
const DARK_ARCHON: u16 = 0x3f;
const HIGH_TEMPLAR: u16 = 0x43;
const ARBITER: u16 = 0x47;
const NUCLEAR_SILO: u16 = 0x6c;
const MOVE: OrderId = OrderId(0x06);
const NUKE_PAINT: u8 = 0x7e;

/// A spell's order and the tech `check_tech_use_requirements` is asked about.
#[derive(Clone, Copy)]
struct Spell {
    order: u8,
    tech: u8,
}

const LOCKDOWN: Spell = Spell {
    order: 0x73,
    tech: 0x01,
};
const EMP: Spell = Spell {
    order: 0x7a,
    tech: 0x02,
};
const MATRIX: Spell = Spell {
    order: 0x8d,
    tech: 0x06,
};
const IRRADIATE: Spell = Spell {
    order: 0x8f,
    tech: 0x07,
};
const YAMATO: Spell = Spell {
    order: 0x71,
    tech: 0x08,
};
const RESTORATION: Spell = Spell {
    order: 0xb4,
    tech: 0x18,
};
const OPTICAL_FLARE: Spell = Spell {
    order: 0xb9,
    tech: 0x1e,
};
const PARASITE: Spell = Spell {
    order: 0x78,
    tech: 0x12,
};
const BROODLINGS: Spell = Spell {
    order: 0x79,
    tech: 0x0d,
};
const ENSNARE: Spell = Spell {
    order: 0x92,
    tech: 0x11,
};
const PLAGUE: Spell = Spell {
    order: 0x90,
    tech: 0x0f,
};
const DARK_SWARM: Spell = Spell {
    order: 0x77,
    tech: 0x0e,
};
const WEB: Spell = Spell {
    order: 0xb5,
    tech: 0x19,
};
const FEEDBACK: Spell = Spell {
    order: 0xb8,
    tech: 0x1d,
};
const MIND_CONTROL: Spell = Spell {
    order: 0xb6,
    tech: 0x1b,
};
const MAELSTROM: Spell = Spell {
    order: 0xba,
    tech: 0x1f,
};
const STORM: Spell = Spell {
    order: 0x8e,
    tech: 0x13,
};
const HALLUCINATION: Spell = Spell {
    order: 0x94,
    tech: 0x14,
};
const STASIS: Spell = Spell {
    order: 0x93,
    tech: 0x16,
};
const RECALL: Spell = Spell {
    order: 0x89,
    tech: 0x15,
};

impl Game {
    /// `ai_spell_cast(unit, react)`: true when the unit took (or kept) a cast.
    /// Unless reacting to a hit, nothing while the player's spell mark (+0x425) is set. The
    /// prologue's rdtsc block is anti-debugging timing that reads no game state (spec 1).
    pub(crate) fn ai_spell_cast(&mut self, u: Slot, react: bool) -> bool {
        let pl = usize::from(self.units[u].player);
        if pl >= PLAYERS || (!react && self.ai().players[pl].cooldowns[1] != 0) {
            return false;
        }
        match self.units[u].unit_id.0 {
            GHOST => self.ai_ghost_cast(u, react),
            SCIENCE_VESSEL => self.ai_vessel_cast(u, react),
            BATTLECRUISER => {
                self.ai_ready(u, YAMATO)
                    && self.ai_last_cast(u, YAMATO, |g| g.ai_yamato_target(u, react))
            }
            MEDIC => self.ai_medic_cast(u, react),
            QUEEN => self.ai_queen_cast(u, react),
            DEFILER => self.ai_defiler_cast(u, react),
            CORSAIR => {
                self.ai_ready(u, WEB) && self.ai_last_cast(u, WEB, |g| g.ai_web_target(u, react))
            }
            DARK_ARCHON => self.ai_dark_archon_cast(u, react),
            HIGH_TEMPLAR => self.ai_templar_cast(u, react),
            ARBITER => self.ai_arbiter_cast(u, react),
            _ => false,
        }
    }

    fn ai_ghost_cast(&mut self, u: Slot, react: bool) -> bool {
        if self.ai_ready(u, LOCKDOWN) {
            let t = self.ai_lockdown_target(u, react);
            if let Some(r) = self.ai_try_cast(u, LOCKDOWN.order, t, 1) {
                return r;
            }
        }
        // The nuke asks for no tech and no energy, and has no "already casting" test: a Ghost
        // already in Nuke Paint keeps it, and the silo and launch time are set again.
        if !self.ai_nuke_cooldown_elapsed(u) {
            return false;
        }
        let Some(silo) = self.ai_nuke_silo(u) else {
            return false;
        };
        let t = self.ai_nuclear_strike_target(u);
        if !self.ai_issue_target_order_and_mark(u, NUKE_PAINT, t, 1) {
            return false;
        }
        // `unit_set_related` on the silo's missile, then `mark_ai_nuke_launched`.
        let nuke = self.units[silo].building.silo_nuke;
        if nuke.is_some() {
            self.units[nuke].connected = u;
            self.units.note_ref(u);
        }
        let now = self.triggers.elapsed_seconds;
        let p = usize::from(self.units[u].player);
        self.ai_mut().players[p].previous_nuke_timer = now;
        true
    }

    fn ai_vessel_cast(&mut self, u: Slot, react: bool) -> bool {
        if self.ai_ready(u, EMP) {
            let t = self.ai_emp_target(u, react);
            if let Some(r) = self.ai_try_cast(u, EMP.order, t, 1) {
                return r;
            }
        }
        if self.ai_ready(u, MATRIX) {
            let t = self.ai_matrix_target(u, react);
            if let Some(r) = self.ai_try_cast(u, MATRIX.order, t, 1) {
                return r;
            }
        }
        self.ai_ready(u, IRRADIATE)
            && self.ai_last_cast(u, IRRADIATE, |g| g.ai_irradiate_target(u, react))
    }

    /// The Medic: Restoration on the nearest of its player's units under an effect, else, for
    /// the cached Medic, the map's nearest parasited or maelstromed one (marked 1 by hand);
    /// then Optical Flare at full energy.
    fn ai_medic_cast(&mut self, u: Slot, react: bool) -> bool {
        if self.ai_ready(u, RESTORATION) {
            let t = self.ai_restoration_target(u);
            if let Some(r) = self.ai_try_cast(u, RESTORATION.order, t, 1) {
                return r;
            }
            let p = usize::from(self.units[u].player);
            if self.ai().players[p].free_medic == u && self.units[u].order.0 != RESTORATION.order {
                let t = self.ai_restoration_fallback(u, react);
                if t.is_some() && self.units[t].ai_spell_flags & 1 == 0 {
                    self.issue_immediate_order_targeting(u, OrderId(RESTORATION.order), t);
                    self.units[t].ai_spell_flags |= 1;
                    return true;
                }
            }
        }
        self.ai_energy_full(u)
            && self.ai_ready(u, OPTICAL_FLARE)
            && self.ai_last_cast(u, OPTICAL_FLARE, |g| g.ai_optical_flare_target(u, react))
    }

    /// The Queen: Parasite first at full energy (a campaign AI: on a draw whose low byte is
    /// 1), else Spawn Broodlings, then Ensnare at full energy (any energy for a campaign AI).
    fn ai_queen_cast(&mut self, u: Slot, react: bool) -> bool {
        let campaign = self.ai_campaign(u);
        let parasite_first = if campaign {
            self.rng.draw() & 0xff == 1
        } else {
            self.ai_energy_full(u)
        };
        if parasite_first {
            if self.ai_ready(u, PARASITE) {
                return self.ai_try_cast_masked(u, PARASITE, 4, |g| g.ai_parasite_target(u, react));
            }
            if campaign {
                return false;
            }
        }
        if self.ai_ready(u, BROODLINGS) {
            let t = self.ai_broodlings_target(u, react);
            let x = &self.units[u];
            if x.order.0 == BROODLINGS.order && x.order_target.unit == t {
                return false;
            }
            if self.ai_issue_target_order_and_mark(u, BROODLINGS.order, t, 1) {
                let p = self.unit_pos(u);
                let target = crate::flingy::Target {
                    pos: p,
                    unit: Slot::NONE,
                };
                self.prepare_issue_order(u, MOVE, target, crate::orders::NO_FOW, false);
                return true;
            }
        }
        if !campaign && !self.ai_energy_full(u) {
            return false;
        }
        self.ai_ready(u, ENSNARE)
            && self.ai_last_cast(u, ENSNARE, |g| g.ai_ensnare_target(u, react))
    }

    fn ai_defiler_cast(&mut self, u: Slot, react: bool) -> bool {
        if self.ai_ready(u, PLAGUE) {
            let t = self.ai_plague_target(u, react);
            if let Some(r) = self.ai_try_cast(u, PLAGUE.order, t, 1) {
                return r;
            }
        }
        self.ai_ready(u, DARK_SWARM)
            && self.ai_last_cast(u, DARK_SWARM, |g| g.ai_dark_swarm_target(u, react))
    }

    /// The Dark Archon: Feedback, Mind Control, then Maelstrom only with the energy for both
    /// Maelstrom and Mind Control (capped at its maximum).
    fn ai_dark_archon_cast(&mut self, u: Slot, react: bool) -> bool {
        if self.ai_ready(u, FEEDBACK) {
            let t = self.ai_feedback_target(u, react);
            if let Some(r) = self.ai_try_cast(u, FEEDBACK.order, t, 1) {
                return r;
            }
        }
        if self.ai_ready(u, MIND_CONTROL) {
            let t = self.ai_mind_control_target(u);
            if let Some(r) = self.ai_try_cast(u, MIND_CONTROL.order, t, 1) {
                return r;
            }
        }
        let reserve = u32::from(self.energy_cost_of(MAELSTROM.order))
            + u32::from(self.energy_cost_of(MIND_CONTROL.order));
        let reserve = reserve.min(u32::from(self.ai_max_energy(u))) as u16;
        let p = self.units[u].player;
        if self.lacks_energy(u, reserve) || !self.check_tech_use_requirements(MAELSTROM.tech, p, u)
        {
            return false;
        }
        self.ai_last_cast(u, MAELSTROM, |g| g.ai_maelstrom_target(u, react))
    }

    fn ai_templar_cast(&mut self, u: Slot, react: bool) -> bool {
        if self.ai_ready(u, STORM) {
            let t = self.ai_storm_target(u, react);
            if let Some(r) = self.ai_try_cast(u, STORM.order, t, 1) {
                return r;
            }
        }
        self.ai_energy_full(u)
            && self.ai_ready(u, HALLUCINATION)
            && self.ai_last_cast(u, HALLUCINATION, |g| g.ai_hallucination_target(u, react))
    }

    fn ai_arbiter_cast(&mut self, u: Slot, react: bool) -> bool {
        if self.ai_ready(u, STASIS) {
            let t = self.ai_stasis_target(u, react);
            if let Some(r) = self.ai_try_cast(u, STASIS.order, t, 1) {
                return r;
            }
        }
        self.ai_ready(u, RECALL) && self.ai_last_cast(u, RECALL, |g| g.ai_recall_target(u))
    }

    /// `ai_spell_use_requirements_met(unit, order, tech)`: the energy of the
    /// order's tech and `check_tech_use_requirements`.
    fn ai_ready(&mut self, u: Slot, s: Spell) -> bool {
        let p = self.units[u].player;
        !self.lacks_energy(u, self.energy_cost_of(s.order))
            && self.check_tech_use_requirements(s.tech, p, u)
    }

    /// One link of a chain: false (the whole cast) when the unit already casts the spell at
    /// the target found, true when the order was given or kept, `None` to try the next spell.
    fn ai_try_cast(&mut self, u: Slot, order: u8, t: Slot, mask: u8) -> Option<bool> {
        let x = &self.units[u];
        if x.order.0 == order && x.order_target.unit == t {
            return Some(false);
        }
        self.ai_issue_target_order_and_mark(u, order, t, mask)
            .then_some(true)
    }

    /// The last link of a chain, with target mark 1.
    fn ai_last_cast(&mut self, u: Slot, s: Spell, find: impl FnOnce(&mut Self) -> Slot) -> bool {
        self.ai_try_cast_masked(u, s, 1, find)
    }

    fn ai_try_cast_masked(
        &mut self,
        u: Slot,
        s: Spell,
        mask: u8,
        find: impl FnOnce(&mut Self) -> Slot,
    ) -> bool {
        let t = find(self);
        self.ai_try_cast(u, s.order, t, mask).unwrap_or(false)
    }

    /// `ai_issue_target_order_and_mark`: no target, or one already marked with
    /// `mask` this period, fails; a unit not yet in the order takes it at once and the target
    /// is marked. A unit already in the order (at another target) keeps it and succeeds.
    fn ai_issue_target_order_and_mark(&mut self, u: Slot, order: u8, t: Slot, mask: u8) -> bool {
        if t.is_none() || self.units[t].ai_spell_flags & mask != 0 {
            return false;
        }
        if self.units[u].order.0 != order {
            self.issue_immediate_order_targeting(u, OrderId(order), t);
            self.units[t].ai_spell_flags |= mask;
        }
        true
    }

    /// Energy shown equals the maximum shown (`unit_energy_displayed`,
    /// `unit_max_energy_points`).
    fn ai_energy_full(&self, u: Slot) -> bool {
        self.units[u].energy >> 8 == self.ai_max_energy(u) >> 8
    }

    /// `unit_max_energy`, in 1/256.
    pub(super) fn ai_max_energy(&self, u: Slot) -> u16 {
        let x = &self.units[u];
        crate::unit::max_energy(x.unit_id, |up| self.players.upgrade_level(x.player, up))
    }

    /// `ai_player_has_flag_0x20`: a campaign AI.
    pub(super) fn ai_campaign(&self, u: Slot) -> bool {
        self.ai().players[usize::from(self.units[u].player)].flags & flag::CAMPAIGN != 0
    }

    /// `ai_nuke_cooldown_elapsed(player)`: the elapsed seconds at least the
    /// `nuke_rate` minutes past the last launch.
    fn ai_nuke_cooldown_elapsed(&self, u: Slot) -> bool {
        let a = &self.ai().players[usize::from(self.units[u].player)];
        let due = u32::from(a.nuke_rate_minutes)
            .wrapping_mul(60)
            .wrapping_add(a.previous_nuke_timer);
        self.triggers.elapsed_seconds >= due
    }

    /// `find_player_nuclear_silo_with_nuke(ghost, 1, ghost)`: the first of the
    /// player's units, in player list order, that is a silo with a ready missile whose related
    /// unit is none, this Ghost or a silo.
    pub(super) fn ai_nuke_silo(&self, ghost: Slot) -> Option<Slot> {
        let p = self.units[ghost].player;
        self.units.player_units(p).find(|&s| {
            let x = &self.units[s];
            if x.unit_id.0 != NUCLEAR_SILO || x.building.silo_ready == 0 {
                return false;
            }
            let n = x.building.silo_nuke;
            let r = if n.is_some() {
                self.units[n].connected
            } else {
                Slot::NONE
            };
            r.is_none() || r == ghost || self.units[r].unit_id.0 == NUCLEAR_SILO
        })
    }

    /// `mark_ai_spell_cast_for_player`, from `order_cast_spell` when a unit with
    /// AI casts: the player's spell mark, which the spending turn counts down.
    pub(crate) fn mark_ai_spell_cast(&mut self, player: u8) {
        if usize::from(player) < PLAYERS {
            self.ai_mut().players[usize::from(player)].cooldowns[1] = 1;
        }
    }

    /// `spell_order_is_invalid`'s branch for a caster with AI, by order: a target
    /// already disabled (Lockdown, Stasis Field), parasited by anyone, irradiated, plagued or
    /// ensnared refuses the spell, and EMP Shockwave refuses one with neither 100 energy shown
    /// (a non-hallucinated spellcaster) nor 100 shields shown. With no target unit, EMP and
    /// Ensnare go on to the human tests and the others are refused.
    pub(crate) fn ai_spell_order_refused(&self, u: Slot) -> bool {
        let order = self.units[u].order.0;
        if !matches!(order, 0x73 | 0x78 | 0x7a | 0x8f | 0x90 | 0x92 | 0x93) {
            return false;
        }
        let t = self.units[u].order_target.unit;
        if t.is_none() {
            return !matches!(order, 0x7a | 0x92);
        }
        let x = &self.units[t];
        match order {
            0x73 | 0x93 => crate::timers::is_disabled(x),
            0x78 => x.parasites != 0,
            0x8f => x.effects.irradiate != 0,
            0x90 => x.effects.plague != 0,
            0x92 => x.ensnare_timer != 0,
            _ => {
                let energy =
                    super::spell_targets::nonhallucinated_caster(x) && x.energy >> 8 >= 100;
                let shields = broodling_rules::generated::units::SHIELD_ENABLED[x.unit_id.index()]
                    != 0
                    && x.shields >> 8 >= 100;
                !(energy || shields)
            }
        }
    }

    /// `order_cast_spell`'s test for a unit with AI: a target already irradiated,
    /// or already under the effect the weapon gives (Lockdown and Maelstrom: disabled;
    /// Parasite: parasited by anyone; Ensnare, Plague, Optical Flare), is given up. The other
    /// spell weapons cast at it regardless.
    pub(crate) fn ai_cast_target_taken(&self, u: Slot, w: u8) -> bool {
        let t = self.units[u].order_target.unit;
        if t.is_none() || !(0x20..=0x6c).contains(&w) {
            return false;
        }
        let x = &self.units[t];
        let irradiated = x.effects.irradiate != 0;
        (irradiated && matches!(w, 0x20 | 0x22 | 0x38 | 0x3a | 0x3c | 0x6b | 0x6c))
            || match w {
                0x20 | 0x6c => crate::timers::is_disabled(x),
                0x38 => x.parasites != 0,
                0x3a => x.ensnare_timer != 0,
                0x3c => x.effects.plague != 0,
                0x6b => x.blind != 0,
                _ => false,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use broodling_rules::generated::orders;

    /// The weapons `order_cast_spell`'s test names are the spell orders' (orders.dat).
    #[test]
    fn the_spell_orders_cast_the_weapons_the_cast_test_names() {
        let w = |o: u8| orders::WEAPON[usize::from(o)];
        assert_eq!(w(LOCKDOWN.order), 0x20);
        assert_eq!(w(IRRADIATE.order), 0x22);
        assert_eq!(w(PARASITE.order), 0x38);
        assert_eq!(w(ENSNARE.order), 0x3a);
        assert_eq!(w(PLAGUE.order), 0x3c);
        assert_eq!(w(OPTICAL_FLARE.order), 0x6b);
        assert_eq!(w(MAELSTROM.order), 0x6c);
        assert_eq!(w(STORM.order), 0x54);
        assert_eq!(w(RESTORATION.order), 0x66);
    }
}
