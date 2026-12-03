//! The targets of the computer's spells (`computer-ai-spells.md` 3): each a nearest-unit search
//! around the caster (or over the map) with its filter, several scoring the units around a
//! candidate with a border query run inside the search.

use crate::finder::{Origin, Rect};
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use crate::unit::strength::{hp_displayed, max_hp_displayed};
use broodling_rules::generated::{units, weapons};
use broodling_rules::special_ability;

/// Unit status 0x8000: cannot attack (under Disruption Web).
const CANNOT_ATTACK: u32 = 0x8000;
const NO_WEAPON: u8 = 0x82;
const BUNKER: u16 = 0x7d;
const DARK_SWARM: u16 = 0xca;
const DARK_TEMPLAR: usize = 0x3d;
/// The radius every search takes when reacting to a hit.
const REACT: u16 = 0x120;

/// Weapons the filters test the candidates against (`check_weapon_targeting_flags`).
const W_LOCKDOWN: usize = 0x20;
const W_EMP: usize = 0x21;
const W_IRRADIATE: usize = 0x22;
const W_PARASITE: usize = 0x38;
const W_BROODLINGS: usize = 0x39;
const W_ENSNARE: usize = 0x3a;
const W_PLAGUE: usize = 0x3c;
const W_STASIS: usize = 0x53;
const W_STORM: usize = 0x54;
const W_RESTORATION: usize = 0x66;
const W_MAELSTROM: usize = 0x6c;

/// Which units an area score adds up around a candidate.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Enemies {
    /// `ai_accumulate_spell_enemy_health`.
    Health,
    /// `ai_accumulate_maelstrom_enemy_health`: organic and not under Maelstrom.
    Maelstrom,
}

impl Game {
    /// `find_nearest_unit_around_unit(caster, r, filter)` (`unit-finder.md` 4.4), or with no
    /// radius `find_nearest_unit_in_area` over the map (`map_search_bounds_pixels`).
    fn ai_spell_search(
        &self,
        caster: Slot,
        radius: Option<u16>,
        mut accept: impl FnMut(Slot) -> bool,
    ) -> Slot {
        let at = self.unit_pos(caster);
        let area = match radius {
            Some(r) => {
                let r = r as i16;
                Rect::new(
                    at.x.wrapping_sub(r),
                    at.y.wrapping_sub(r),
                    at.x.wrapping_add(r),
                    at.y.wrapping_add(r),
                )
            }
            None => {
                let (w, h) = self.map_size_i32();
                Rect::new(0, 0, w as i16, h as i16)
            }
        };
        let origin = Origin {
            x: at.x,
            y: at.y,
            unit: Some(caster),
        };
        let pos = |u: Slot| {
            let q = self.unit_pos(u);
            (q.x, q.y)
        };
        self.finder
            .nearest(origin, area, pos, &mut accept)
            .unwrap_or(Slot::NONE)
    }

    /// The radius of most searches: 0x120 reacting, twice `melee` for a campaign AI.
    fn ai_spell_radius(&self, caster: Slot, react: bool, melee: u16) -> u16 {
        if react {
            REACT
        } else if self.ai_campaign(caster) {
            melee * 2
        } else {
            melee
        }
    }

    pub(super) fn ai_lockdown_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search(u, Some(r), |c| self.ai_lockdown_ok(u, c))
    }

    /// Shields first, then (not reacting) energy, at the same radius.
    pub(super) fn ai_emp_target(&self, u: Slot, react: bool) -> Slot {
        let r = if react { REACT } else { 0x800 };
        let t = self.ai_spell_search(u, Some(r), |c| self.ai_emp_ok(u, c, false));
        if t.is_some() || react {
            return t;
        }
        self.ai_spell_search(u, Some(r), |c| self.ai_emp_ok(u, c, true))
    }

    pub(super) fn ai_matrix_target(&self, u: Slot, react: bool) -> Slot {
        let r = if react { REACT } else { 0x800 };
        self.ai_spell_search(u, Some(r), |c| self.ai_matrix_ok(u, c))
    }

    pub(super) fn ai_irradiate_target(&mut self, u: Slot, react: bool) -> Slot {
        self.ai_mut().spell_force = react;
        let r = if react { REACT } else { 0x800 };
        self.ai_spell_search(u, Some(r), |c| self.ai_irradiate_ok(u, c))
    }

    /// Reacting, around it; else over the map.
    pub(super) fn ai_yamato_target(&self, u: Slot, react: bool) -> Slot {
        let r = react.then_some(0x200);
        self.ai_spell_search(u, r, |c| self.ai_yamato_ok(u, c))
    }

    pub(super) fn ai_restoration_target(&self, u: Slot) -> Slot {
        self.ai_spell_search(u, Some(0x400), |c| self.ai_restoration_ok(u, c))
    }

    /// The cached Medic's search over the map; none when reacting.
    pub(super) fn ai_restoration_fallback(&self, u: Slot, react: bool) -> Slot {
        if react {
            return Slot::NONE;
        }
        let p = self.units[u].player;
        self.ai_spell_search(u, None, |c| {
            let x = &self.units[c];
            x.player == p
                && (x.parasites != 0 || x.effects.maelstrom != 0)
                && self.ai_weapon_targets(u, W_RESTORATION, c)
        })
    }

    pub(super) fn ai_optical_flare_target(&self, u: Slot, react: bool) -> Slot {
        let r = if react { REACT } else { 0x400 };
        self.ai_spell_search(u, Some(r), |c| {
            let x = &self.units[c];
            self.ai_spell_common(u, c)
                && !is_building(x.unit_id.0)
                && x.blind == 0
                && (self.ai_active_detector(c) || self.ai_health(c) > 0x50)
        })
    }

    pub(super) fn ai_parasite_target(&self, u: Slot, react: bool) -> Slot {
        let r = if react { REACT } else { 0x800 };
        self.ai_spell_search(u, Some(r), |c| self.ai_parasite_ok(u, c))
    }

    pub(super) fn ai_broodlings_target(&mut self, u: Slot, react: bool) -> Slot {
        self.ai_mut().spell_force = react;
        let r = if react { REACT } else { 0x800 };
        self.ai_spell_search(u, Some(r), |c| self.ai_broodlings_ok(u, c))
    }

    pub(super) fn ai_ensnare_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search(u, Some(r), |c| {
            let x = &self.units[c];
            self.ai_spell_common(u, c)
                && self.ai_weapon_targets(u, W_ENSNARE, c)
                && x.ensnare_timer == 0
                && x.status_flags & status::CAN_MOVE != 0
                && self.ai_target_is_friend(u, x.order_target.unit)
                && self.ai_area_score(u, c, W_ENSNARE, Enemies::Health)
        })
    }

    pub(super) fn ai_plague_target(&self, u: Slot, react: bool) -> Slot {
        let r = if react { REACT } else { 0x1000 };
        self.ai_spell_search(u, Some(r), |c| {
            let x = &self.units[c];
            self.ai_spell_common(u, c)
                && self.ai_weapon_targets(u, W_PLAGUE, c)
                && x.effects.plague == 0
                && !is_hero(x.unit_id.0)
                && self.ai_area_score(u, c, W_PLAGUE, Enemies::Health)
        })
    }

    /// The unit attacking its player's ground unit; an air attacker gives its own target.
    pub(super) fn ai_dark_swarm_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x400);
        let t = self.ai_spell_search(u, Some(r), |c| self.ai_dark_swarm_ok(u, c));
        if t.is_some() && self.units[t].status_flags & status::FLYING != 0 {
            return self.units[t].order_target.unit;
        }
        t
    }

    pub(super) fn ai_web_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x800);
        self.ai_spell_search(u, Some(r), |c| self.ai_web_ok(u, c))
    }

    pub(super) fn ai_feedback_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search(u, Some(r), |c| {
            let x = &self.units[c];
            self.ai_spell_common(u, c)
                && nonhallucinated_caster(x)
                && x.status_flags & status::GROUNDED_BUILDING == 0
                && !is_hero(x.unit_id.0)
                && i32::from(x.energy >> 8) >= self.ai_health(c)
        })
    }

    pub(super) fn ai_mind_control_target(&self, u: Slot) -> Slot {
        self.ai_spell_search(u, Some(0x400), |c| self.ai_mind_control_ok(u, c))
    }

    pub(super) fn ai_maelstrom_target(&mut self, u: Slot, react: bool) -> Slot {
        self.ai_mut().spell_force = react;
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search(u, Some(r), |c| self.ai_maelstrom_ok(u, c))
    }

    pub(super) fn ai_storm_target(&mut self, u: Slot, react: bool) -> Slot {
        self.ai_mut().spell_force = react;
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search(u, Some(r), |c| {
            self.ai_spell_common(u, c)
                && self.ai_weapon_targets(u, W_STORM, c)
                && self.ai_area_score(u, c, W_STORM, Enemies::Health)
        })
    }

    /// Its player's Archon, Scout, Arbiter or Carrier; none when reacting.
    pub(super) fn ai_hallucination_target(&self, u: Slot, react: bool) -> Slot {
        if react {
            return Slot::NONE;
        }
        let p = self.units[u].player;
        self.ai_spell_search(u, Some(0x400), |c| {
            let x = &self.units[c];
            x.player == p
                && self.ai_tech_targetable(c)
                && matches!(x.unit_id.0, 0x44 | 0x46 | 0x47 | 0x48)
        })
    }

    pub(super) fn ai_stasis_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search(u, Some(r), |c| {
            let x = &self.units[c];
            self.ai_spell_common(u, c)
                && self.ai_weapon_targets(u, W_STASIS, c)
                && !is_building(x.unit_id.0)
                && self.ai_target_is_friend(u, x.order_target.unit)
                && self.ai_area_score(u, c, W_STASIS, Enemies::Health)
        })
    }

    /// From a safe region only: the map's nearest Carrier or Reaver of its player with a
    /// target and 10 shields or fewer.
    pub(super) fn ai_recall_target(&self, u: Slot) -> Slot {
        let p = self.units[u].player;
        if !self.ai_region_is_safe(p, self.unit_region(u)) {
            return Slot::NONE;
        }
        self.ai_spell_search(u, None, |c| {
            let x = &self.units[c];
            x.player == p
                && x.order_target.unit.is_some()
                && matches!(x.unit_id.0, 0x48 | 0x51..=0x53)
                && x.shields >> 8 <= 10
        })
    }

    /// `ai_find_nuclear_strike_target`: the map's nearest enemy not invisible to
    /// the caster, seen or not, whose square of half-size 0xC0 scores 800.
    pub(super) fn ai_nuclear_strike_target(&self, u: Slot) -> Slot {
        let p = self.units[u].player;
        self.ai_spell_search(u, None, |c| {
            !self.invisible_to(c, p) && self.units_are_enemies(u, c) && self.ai_nuke_score(u, c)
        })
    }

    /// `ai_accumulate_nuclear_strike_score` over the border query: each
    /// non-invincible enemy that is a worker or cannot move adds its health, and a building that
    /// is an active detector, a Sunken Colony or type 0x67 sets the sum to 800 outright.
    fn ai_nuke_score(&self, u: Slot, c: Slot) -> bool {
        let p = self.unit_pos(c);
        let rect = Rect::new(
            p.x.wrapping_sub(0xc0),
            p.y.wrapping_sub(0xc0),
            p.x.wrapping_add(0xc0),
            p.y.wrapping_add(0xc0),
        );
        let mut sum = 0u32;
        self.finder.border_each(rect, |e| {
            let x = &self.units[e];
            let id = x.unit_id.0;
            if x.status_flags & status::INVINCIBLE != 0 || !self.units_are_enemies(u, e) {
                return;
            }
            if flags(id) & special_ability::WORKER != 0 || x.status_flags & status::CAN_MOVE == 0 {
                sum = sum.wrapping_add(self.ai_health(e) as u32);
            }
            if is_building(id) && (self.ai_active_detector(e) || matches!(id, 0x92 | 0x67)) {
                sum = 0x320;
            }
        });
        sum >= 0x320
    }

    /// `ai_spell_target_passes_common_checks(caster, c)`: seen by the caster's
    /// player, not invisible to it, an enemy, not an Interceptor, Spider Mine or Scarab, and
    /// not in orders 0x51 to 0x53.
    fn ai_spell_common(&self, caster: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let p = self.units[caster].player;
        let s = x.flingy.sprite;
        s.is_some()
            && u32::from(self.sprites[s].visibility) & (1 << (p & 31)) != 0
            && !self.invisible_to(c, p)
            && self.units_are_enemies(caster, c)
            && !matches!(x.unit_id.0, 0x49 | 0x0d | 0x55)
            && !(0x51..=0x53).contains(&x.order.0)
    }

    /// `check_weapon_targeting_flags(caster, w, c)`: the splash test, plus flag
    /// 0x100 (own units only).
    fn ai_weapon_targets(&self, caster: Slot, w: usize, c: Slot) -> bool {
        self.weapon_can_target(w, c)
            && (weapons::TARGET_FLAGS[w] & 0x100 == 0
                || self.units[caster].player == self.units[c].player)
    }

    /// `unit_current_health`: hit points shown plus shields shown when the type has shields.
    fn ai_health(&self, c: Slot) -> i32 {
        let x = &self.units[c];
        let hp = hp_displayed(x) as i32;
        if units::SHIELD_ENABLED[x.unit_id.index()] != 0 {
            hp.wrapping_add(x.shields >> 8)
        } else {
            hp
        }
    }

    /// `unit_is_active_detector`.
    fn ai_active_detector(&self, c: Slot) -> bool {
        let x = &self.units[c];
        flags(x.unit_id.0) & special_ability::DETECTOR != 0
            && x.status_flags & status::COMPLETED != 0
            && !crate::timers::is_disabled(x)
            && x.blind == 0
    }

    /// `check_tech_targeting`'s unit test for Defensive Matrix and Hallucination, without
    /// the Interceptor test: not invincible, not in stasis, not a building.
    fn ai_tech_targetable(&self, c: Slot) -> bool {
        let x = &self.units[c];
        x.status_flags & status::INVINCIBLE == 0
            && x.effects.stasis == 0
            && !is_building(x.unit_id.0)
    }

    /// The candidate's target is a unit of a player below 8 allied to the caster.
    fn ai_target_is_friend(&self, caster: Slot, t: Slot) -> bool {
        t.is_some() && self.units[t].player < 8 && !self.units_are_enemies(caster, t)
    }

    /// The area score of the Storm, Plague, Ensnare, Stasis and Maelstrom filters: in the
    /// square of half-size 0x60 around the candidate (a border query), the enemies' health
    /// must reach 250 (unless `ai_spell_target_force`) and exceed twice that of the others
    /// the weapon can hit, the caster among them.
    fn ai_area_score(&self, caster: Slot, c: Slot, w: usize, enemies: Enemies) -> bool {
        let p = self.unit_pos(c);
        let rect = Rect::new(
            p.x.wrapping_sub(0x60),
            p.y.wrapping_sub(0x60),
            p.x.wrapping_add(0x60),
            p.y.wrapping_add(0x60),
        );
        let mut enemy = 0u32;
        self.finder.border_each(rect, |e| {
            let x = &self.units[e];
            if e == caster
                || x.status_flags & status::INVINCIBLE != 0
                || !self.ai_weapon_targets(caster, w, e)
                || !self.units_are_enemies(caster, e)
            {
                return;
            }
            let add = match enemies {
                Enemies::Health if w == W_PLAGUE => hp_displayed(x) as i32,
                Enemies::Health => self.ai_health(e),
                Enemies::Maelstrom => {
                    if flags(x.unit_id.0) & special_ability::ORGANIC_UNIT == 0
                        || x.effects.maelstrom != 0
                    {
                        return;
                    }
                    self.ai_health(e)
                }
            };
            enemy = enemy.wrapping_add(add as u32);
        });
        if !self.ai().spell_force && enemy < 0xfa {
            return false;
        }
        let mut others = 0u32;
        self.finder.border_each(rect, |e| {
            if self.units[e].status_flags & status::INVINCIBLE == 0
                && self.ai_weapon_targets(caster, w, e)
                && !self.units_are_enemies(caster, e)
            {
                others = others.wrapping_add(self.ai_health(e) as u32);
            }
        });
        enemy > others.wrapping_mul(2)
    }

    fn ai_restoration_ok(&self, u: Slot, c: Slot) -> bool {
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

    /// Lockdown: a moving Shuttle or Dropship with passengers, a Carrier or Reaver, or a unit
    /// attacking the caster's side.
    fn ai_lockdown_ok(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        if !self.ai_spell_common(u, c)
            || !self.ai_weapon_targets(u, W_LOCKDOWN, c)
            || crate::timers::is_disabled(x)
        {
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

    /// EMP: a shielded enemy (or, second, a spellcaster) with at least 200 enemy shields (or
    /// energy) shown in the square of half-size 0xA0 around it.
    fn ai_emp_ok(&self, u: Slot, c: Slot, energy: bool) -> bool {
        let x = &self.units[c];
        let kind = |y: &crate::unit::Unit| {
            if energy {
                nonhallucinated_caster(y)
            } else {
                units::SHIELD_ENABLED[y.unit_id.index()] != 0
            }
        };
        if !self.ai_spell_common(u, c) || !kind(x) || !self.ai_weapon_targets(u, W_EMP, c) {
            return false;
        }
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
    fn ai_matrix_ok(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        x.effects.matrix_absorb == 0
            && !self.units_are_enemies(u, c)
            && x.order_target.unit.is_some()
            && x.status_flags & status::REQUIRES_DETECTOR == 0
            && max_hp_displayed(self, x) as i32 >= 0x64
            && hp_displayed(x) as i32 <= 0x4b
            && self.ai_tech_targetable(c)
    }

    fn ai_irradiate_ok(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let id = x.unit_id.0;
        if !self.ai_spell_common(u, c)
            || x.effects.irradiate != 0
            || !self.ai_weapon_targets(u, W_IRRADIATE, c)
            || flags(id) & special_ability::ORGANIC_UNIT == 0
            || is_building(id)
            || matches!(id, 0x23 | 0x24 | 0x61)
        {
            return false;
        }
        self.ai().spell_force
            || !self.ai_campaign(u)
            || flags(id) & special_ability::WORKER != 0
            || matches!(id, 0x2a | 0x22)
    }

    /// Yamato: a landed building that can attack, a loaded Bunker, or a non-hero with 200 to
    /// 450 health (not an Egg).
    fn ai_yamato_ok(&self, u: Slot, c: Slot) -> bool {
        if !self.ai_spell_common(u, c) {
            return false;
        }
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

    fn ai_parasite_ok(&self, u: Slot, c: Slot) -> bool {
        if !self.ai_spell_common(u, c) {
            return false;
        }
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

    fn ai_broodlings_ok(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let id = x.unit_id.0;
        self.ai_spell_common(u, c)
            && self.ai_weapon_targets(u, W_BROODLINGS, c)
            && !is_hero(id)
            && (self.ai().spell_force
                || self.ai_health(c) >= 0x64
                || flags(id) & special_ability::WORKER != 0
                || matches!(id, 0x1e | 0x05 | 0x22)
                || (0x7b..=0x81).contains(&x.order.0))
    }

    /// Dark Swarm: an enemy whose target is its player's ground unit without a turret, armed
    /// with a weapon of behaviour 5, and whose own ground weapon (its turret's) flies or
    /// appears (behaviours 0, 1, 2, 4, 7) and would never miss it.
    fn ai_dark_swarm_ok(&self, u: Slot, c: Slot) -> bool {
        if !self.ai_spell_common(u, c) {
            return false;
        }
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
        b <= 7 && 0x97 >> b & 1 != 0 && self.ai_miss_chance(a, d) == 0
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

    /// Disruption Web: an enemy attacking an air unit of the caster's side (a Bunker: its
    /// first passenger's target), that can attack, within 256 of the caster on the ground or
    /// a static defence (ids 0x7C, 0x7D, 0x90, 0xA2).
    fn ai_web_ok(&self, u: Slot, c: Slot) -> bool {
        if !self.ai_spell_common(u, c) {
            return false;
        }
        let x = &self.units[c];
        let id = x.unit_id.0;
        let shooter = if id == BUNKER && self.loaded_units(c) {
            let space = usize::from(units::SPACE_PROVIDED[usize::from(id)]);
            let first = (0..space)
                .map(|i| self.passenger(c, i))
                .find(|p| p.is_some());
            match first {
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
        if x.status_flags & CANNOT_ATTACK != 0 {
            return false;
        }
        if x.status_flags & status::FLYING == 0 && self.units_within(u, c, 0x100) {
            return true;
        }
        let i = u32::from(id.wrapping_sub(0x7c));
        i <= 0x26 && 0x40_0010_0003u64 >> i & 1 != 0
    }

    /// Mind Control: a non-hero enemy; a loaded Shuttle or Dropship, one of sixteen types, or
    /// one costing at least a Dark Templar in both minerals and gas.
    fn ai_mind_control_ok(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let id = x.unit_id.0;
        if !self.ai_spell_common(u, c) || is_hero(id) {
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

    fn ai_maelstrom_ok(&self, u: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let id = x.unit_id.0;
        if !self.ai_spell_common(u, c)
            || !self.ai_weapon_targets(u, W_MAELSTROM, c)
            || flags(id) & special_ability::ORGANIC_UNIT == 0
            || x.effects.maelstrom != 0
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
        if i <= 0x3e && 0x4000_0000_0100_0003u64 >> i & 1 != 0 {
            return false;
        }
        self.ai_area_score(u, c, W_MAELSTROM, Enemies::Maelstrom)
    }
}

fn flags(id: u16) -> u32 {
    units::SPECIAL_ABILITY_FLAGS
        .get(usize::from(id))
        .copied()
        .unwrap_or(0)
}

fn is_building(id: u16) -> bool {
    flags(id) & special_ability::BUILDING != 0
}

fn is_hero(id: u16) -> bool {
    flags(id) & special_ability::HERO != 0
}

/// `unit_is_non_hallucinated_spellcaster`.
pub(super) fn nonhallucinated_caster(x: &crate::unit::Unit) -> bool {
    flags(x.unit_id.0) & special_ability::SPELLCASTER != 0
        && x.status_flags & status::HALLUCINATION == 0
}
