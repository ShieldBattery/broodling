//! The filters behind the computer's spell targets (`computer-ai-spells.md` 3): per spell, the
//! test one candidate must pass, some scoring the units around it with a border query, and the
//! Dark Swarm cover test one of them needs.

use super::spell_targets::{
    Enemies, W_RESTORATION, flags, is_building, is_hero, nonhallucinated_caster,
};
use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use crate::unit::strength::{hp_displayed, max_hp_displayed};
use broodling_rules::generated::{units, weapons};
use broodling_rules::special_ability;

const NO_WEAPON: u8 = 0x82;
const BUNKER: u16 = 0x7d;
const DARK_SWARM: u16 = 0xca;
const DARK_TEMPLAR: usize = 0x3d;
const W_LOCKDOWN: usize = 0x20;
const W_EMP: usize = 0x21;
const W_IRRADIATE: usize = 0x22;
const W_PARASITE: usize = 0x38;
const W_BROODLINGS: usize = 0x39;
const W_MAELSTROM: usize = 0x6c;

impl Game {
    pub(super) fn ai_restoration_ok(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let e = &x.effects;
        x.player == self.units[u].player
            && self.ai_weapon_targets(u, W_RESTORATION, c)
            && self.ai_health(c) > 0x3c
            && (x.ensnare_timer != 0
                || e.plague != 0
                || e.irradiate != 0
                || e.lockdown != 0
                || e.maelstrom != 0
                || e.acid_spore_count != 0)
    }

    /// Lockdown: unit-local checks before `ai_spell_common`.
    pub(super) fn ai_lockdown_cheap(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        if crate::timers::is_disabled(x) || !self.ai_weapon_targets(u, W_LOCKDOWN, c) {
            return false;
        }
        let id = x.unit_id.0;
        let moving = x.flingy.flags & crate::flingy::flags::MOVING != 0;
        if matches!(id, 0x45 | 0x0b) && moving {
            if self.loaded_units(c) {
                return true;
            }
        } else if matches!(id, 0x48 | 0x53) {
            return true;
        }
        self.ai_target_is_friend(u, x.order_target.unit)
    }

    /// EMP: unit-local checks before `ai_spell_common` and the area scan.
    pub(super) fn ai_emp_cheap(&self, u: Slot, c: Slot, energy: bool) -> bool {
        let x = &self.units[c];
        let kind = if energy {
            nonhallucinated_caster(x)
        } else {
            units::SHIELD_ENABLED[x.unit_id.index()] != 0
        };
        kind && self.ai_weapon_targets(u, W_EMP, c)
    }

    /// EMP: visibility/common checks and the 0xA0 area scan.
    pub(super) fn ai_emp_expensive(&self, u: Slot, c: Slot, energy: bool) -> bool {
        if !self.ai_spell_common(u, c) {
            return false;
        }
        let kind = |y: &crate::unit::Unit| {
            if energy {
                nonhallucinated_caster(y)
            } else {
                units::SHIELD_ENABLED[y.unit_id.index()] != 0
            }
        };
        let p = self.unit_pos(c);
        let rect = Rect::new(
            p.x.wrapping_sub(0xa0),
            p.y.wrapping_sub(0xa0),
            p.x.wrapping_add(0xa0),
            p.y.wrapping_add(0xa0),
        );
        let mut sum = 0u32;
        self.finder.border_each(rect, |e| {
            let y = &self.units[e];
            if y.status_flags & status::INVINCIBLE == 0 && self.units_are_enemies(u, e) && kind(y) {
                let add = if energy {
                    u32::from(y.energy >> 8)
                } else {
                    (y.shields >> 8) as u32
                };
                sum = sum.wrapping_add(add);
            }
        });
        sum >= 0xc8
    }

    /// Defensive Matrix: an unmatrixed, uncloaked unit of the caster's side with a target,
    /// 100 or more maximum hit points and 75 or fewer left.
    pub(super) fn ai_matrix_ok(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        x.effects.matrix_absorb == 0
            && !self.units_are_enemies(u, c)
            && x.order_target.unit.is_some()
            && x.status_flags & status::REQUIRES_DETECTOR == 0
            && max_hp_displayed(self, x) as i32 >= 0x64
            && hp_displayed(x) as i32 <= 0x4b
            && self.ai_tech_targetable(c)
    }

    pub(super) fn ai_irradiate_cheap(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let id = x.unit_id.0;
        if x.effects.irradiate != 0
            || flags(id) & special_ability::ORGANIC_UNIT == 0
            || is_building(id)
            || matches!(id, 0x23 | 0x24 | 0x61)
            || !self.ai_weapon_targets(u, W_IRRADIATE, c)
        {
            return false;
        }
        self.ai().spell_force
            || !self.ai_campaign(u)
            || flags(id) & special_ability::WORKER != 0
            || matches!(id, 0x2a | 0x22)
    }

    /// Yamato: unit-local checks before `ai_spell_common`.
    pub(super) fn ai_yamato_cheap(&self, c: Slot) -> bool {
        let x = &self.units[c];
        if x.status_flags & status::GROUNDED_BUILDING != 0 && self.has_attack_capability(c) {
            return true;
        }
        let id = x.unit_id.0;
        if id == BUNKER {
            if self.loaded_units(c) {
                return true;
            }
        } else if id == 0x24 {
            return false;
        }
        (self.ai_health(c).wrapping_sub(0xc8) as u32) <= 0xfa && !is_hero(id)
    }

    pub(super) fn ai_parasite_cheap(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let campaign = self.ai_campaign(u);
        if (campaign && x.parasites != 0)
            || x.parasites & (1u32 << (self.units[u].player & 31)) as u8 != 0
        {
            return false;
        }
        let id = x.unit_id.0;
        if campaign
            || self.ai_active_detector(c)
            || self.can_transport_units(c)
            || nonhallucinated_caster(x)
            || flags(id) & special_ability::WORKER != 0
            || self.ai_health(c) >= 0x12c
        {
            return self.ai_weapon_targets(u, W_PARASITE, c);
        }
        false
    }

    pub(super) fn ai_broodlings_cheap(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let id = x.unit_id.0;
        !is_hero(id)
            && self.ai_weapon_targets(u, W_BROODLINGS, c)
            && (self.ai().spell_force
                || self.ai_health(c) >= 0x64
                || flags(id) & special_ability::WORKER != 0
                || matches!(id, 0x1e | 0x05 | 0x22)
                || (0x7b..=0x81).contains(&x.order.0))
    }

    /// Dark Swarm: unit-local checks before `ai_spell_common` and `ai_miss_chance`.
    pub(super) fn ai_dark_swarm_cheap(&self, u: Slot, c: Slot) -> bool {
        let d = self.units[c].order_target.unit;
        if !self.ai_target_is_friend(u, d) {
            return false;
        }
        let dx = &self.units[d];
        if dx.subunit.is_some() || dx.status_flags & status::FLYING != 0 {
            return false;
        }
        let dw = self.ground_weapon(d);
        if dw == NO_WEAPON || weapons::BULLET_TYPE[usize::from(dw)] != 5 {
            return false;
        }
        let sub = self.units[c].subunit;
        let a = if sub.is_some() && flags(self.units[sub].unit_id.0) & special_ability::SUBUNIT != 0
        {
            sub
        } else {
            c
        };
        let aw = self.ground_weapon(a);
        if aw == NO_WEAPON {
            return false;
        }
        let b = weapons::BULLET_TYPE[usize::from(aw)];
        b <= 7 && 0x97 >> b & 1 != 0
    }

    /// Dark Swarm: visibility/common checks and miss-chance check.
    pub(super) fn ai_dark_swarm_expensive(&self, u: Slot, c: Slot) -> bool {
        if !self.ai_spell_common(u, c) {
            return false;
        }
        let d = self.units[c].order_target.unit;
        let sub = self.units[c].subunit;
        let a = if sub.is_some() && flags(self.units[sub].unit_id.0) & special_ability::SUBUNIT != 0
        {
            sub
        } else {
            c
        };
        self.ai_miss_chance(a, d) == 0
    }

    /// `unit_attack_miss_chance(a, t)` without the query buffers: the Dark Swarm
    /// cover test walks player 11's Dark Swarms instead of an area query on the target's box
    /// (narrower than any unit, so the query's inclusive intersection, `unit-finder.md` 4.2).
    fn ai_miss_chance(&self, a: Slot, t: Slot) -> u8 {
        let tu = &self.units[t];
        let air = |s: Slot| self.units[s].status_flags & status::FLYING != 0;
        let cover = if air(t) {
            0
        } else if !is_building(tu.unit_id.0) && self.ai_swarm_covers(t) {
            0xff
        } else {
            let p = self.unit_pos(t);
            match self.world.tile_at(i32::from(p.x), i32::from(p.y)) {
                Some(i) if self.world.flags[i] & crate::terrain::flags::bit::COVER != 0 => 0x77,
                _ => 0,
            }
        };
        if air(a) || air(t) {
            return cover;
        }
        // Low, Middle, High in order.
        let rank = |s: Slot| self.elevation_at(self.unit_pos(s)) as u8;
        if rank(a) >= rank(t) {
            cover
        } else {
            cover.max(0x77)
        }
    }

    fn ai_swarm_covers(&self, t: Slot) -> bool {
        let b = self.unit_box(t);
        self.units.player_units(11).any(|s| {
            self.units[s].unit_id.0 == DARK_SWARM
                && self.finder.stored_box(s).is_some_and(|q| {
                    q.left <= b.right && q.right >= b.left && q.top <= b.bottom && q.bottom >= b.top
                })
        })
    }

    /// Disruption Web: unit-local checks before `ai_spell_common` and distance.
    pub(super) fn ai_web_cheap(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        if x.status_flags & status::CANNOT_ATTACK != 0 {
            return false;
        }
        let id = x.unit_id.0;
        // A loaded Bunker is judged by its first passenger's target, an empty one by its own.
        let shooter = if id == BUNKER && self.loaded_units(c) {
            let space = usize::from(units::SPACE_PROVIDED[usize::from(id)]);
            match (0..space)
                .map(|i| self.passenger(c, i))
                .find(|p| p.is_some())
            {
                Some(p) => p,
                None => return false,
            }
        } else {
            c
        };
        let t = self.units[shooter].order_target.unit;
        if !(self.ai_target_is_friend(u, t) && self.units[t].status_flags & status::FLYING != 0) {
            return false;
        }
        let i = u32::from(id.wrapping_sub(0x7c));
        let static_def = i <= 0x26 && 0x40_0010_0003u64 >> i & 1 != 0;
        static_def || x.status_flags & status::FLYING == 0
    }

    /// Disruption Web: visibility/common checks and the 256-pixel ground range check.
    pub(super) fn ai_web_expensive(&self, u: Slot, c: Slot) -> bool {
        if !self.ai_spell_common(u, c) {
            return false;
        }
        let x = &self.units[c];
        let id = x.unit_id.0;
        if x.status_flags & status::FLYING == 0 && self.units_within(u, c, 0x100) {
            return true;
        }
        let i = u32::from(id.wrapping_sub(0x7c));
        i <= 0x26 && 0x40_0010_0003u64 >> i & 1 != 0
    }

    /// Mind Control: unit-local checks before `ai_spell_common`.
    pub(super) fn ai_mind_control_cheap(&self, c: Slot) -> bool {
        let x = &self.units[c];
        let id = x.unit_id.0;
        if is_hero(id) {
            return false;
        }
        if matches!(id, 0x45 | 0x0b) && self.loaded_units(c) {
            return true;
        }
        let i = id.wrapping_sub(5);
        if matches!(
            i,
            0 | 4
                | 7
                | 0x19
                | 0x1d
                | 0x22
                | 0x25
                | 0x28
                | 0x29
                | 0x39
                | 0x3a
                | 0x3e
                | 0x42
                | 0x43
                | 0x4e
                | 0x62
        ) {
            return true;
        }
        let k = usize::from(id);
        self.unit_minerals(k) >= self.unit_minerals(DARK_TEMPLAR)
            && self.unit_gas(k) >= self.unit_gas(DARK_TEMPLAR)
    }

    /// Maelstrom: unit-local checks before `ai_spell_common` and `ai_area_score`.
    pub(super) fn ai_maelstrom_cheap(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let id = x.unit_id.0;
        if flags(id) & special_ability::ORGANIC_UNIT == 0
            || x.effects.maelstrom != 0
            || !self.ai_weapon_targets(u, W_MAELSTROM, c)
        {
            return false;
        }
        if id == 0x2a && x.flingy.flags & crate::flingy::flags::MOVING != 0 && self.loaded_units(c)
        {
            return true;
        }
        if is_building(id) || !self.ai_target_is_friend(u, x.order_target.unit) {
            return false;
        }
        let i = u32::from(id.wrapping_sub(0x23));
        !(i <= 0x3e && 0x4000_0000_0100_0003u64 >> i & 1 != 0)
    }

    /// Maelstrom: visibility/common checks and the area score (skipped for a loaded moving
    /// Overlord).
    pub(super) fn ai_maelstrom_expensive(&self, u: Slot, c: Slot) -> bool {
        if !self.ai_spell_common(u, c) {
            return false;
        }
        let x = &self.units[c];
        if x.unit_id.0 == 0x2a
            && x.flingy.flags & crate::flingy::flags::MOVING != 0
            && self.loaded_units(c)
        {
            return true;
        }
        self.ai_area_score(u, c, W_MAELSTROM, Enemies::Maelstrom)
    }
}
