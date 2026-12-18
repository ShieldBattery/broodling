//! The targets of the computer's spells (`computer-ai-spells.md` 3): each a nearest-unit search
//! around the caster (or over the map) with its filter, several scoring the units around a
//! candidate with a border query run inside the search.

use crate::finder::{Origin, Rect};
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use crate::unit::strength::hp_displayed;
use broodling_rules::generated::{units, weapons};
use broodling_rules::special_ability;

/// The radius most searches take when reacting to a hit.
const REACT: u16 = 0x120;

/// Weapons the filters test the candidates against (`check_weapon_targeting_flags`).
const W_ENSNARE: usize = 0x3a;
const W_PLAGUE: usize = 0x3c;
const W_STASIS: usize = 0x53;
const W_STORM: usize = 0x54;
pub(super) const W_RESTORATION: usize = 0x66;

/// Which units an area score adds up around a candidate.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Enemies {
    /// `ai_accumulate_spell_enemy_health`.
    Health,
    /// `ai_accumulate_maelstrom_enemy_health`: organic and not under Maelstrom.
    Maelstrom,
}

/// Bitset capacity (in `u64` words) for `ai_spell_search_players`: 4096 unit slots.
const SPELL_BITSET_WORDS: usize = 64;
/// Occupancy key for a player-11 unit whose sprite belongs to another player (`combat::finder_key`).
pub(super) const FOREIGN_SPRITE_KEY: u8 = 12;

impl Game {
    /// Area rectangle and origin for `ai_spell_search`.
    fn ai_spell_area(&self, caster: Slot, radius: Option<u16>) -> (crate::finder::Origin, Rect) {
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
        (origin, area)
    }

    /// `find_nearest_unit_around_unit(caster, r, filter)` (`unit-finder.md` 4.4), or with no
    /// radius `find_nearest_unit_in_area` over the map (`map_search_bounds_pixels`).
    pub(super) fn ai_spell_search(
        &self,
        caster: Slot,
        radius: Option<u16>,
        mut accept: impl FnMut(Slot) -> bool,
    ) -> Slot {
        let (origin, area) = self.ai_spell_area(caster, radius);
        let pos = |u: Slot| {
            let q = self.unit_pos(u);
            (q.x, q.y)
        };
        self.finder
            .nearest(origin, area, pos, &mut accept)
            .unwrap_or(Slot::NONE)
    }

    /// Player mask (bits 0..12) of players not allied to `p`, plus the occupancy key mask
    /// covering those players and foreign-sprite units.
    fn ai_enemy_masks(&self, p: u8) -> (u16, u16) {
        let row = &self.players.alliances[usize::from(p)];
        let mut players = 0u16;
        for (q, &a) in row.iter().enumerate() {
            if a == 0 {
                players |= 1 << q;
            }
        }
        let keys = players | (1 << FOREIGN_SPRITE_KEY);
        (players, keys)
    }

    /// Player mask (bits 0..12) of players allied to `p`, plus the occupancy key mask
    /// covering those players and foreign-sprite units.
    fn ai_friendly_masks(&self, p: u8) -> (u16, u16) {
        let row = &self.players.alliances[usize::from(p)];
        let mut players = 0u16;
        for (q, &a) in row.iter().enumerate() {
            if a != 0 {
                players |= 1 << q;
            }
        }
        let keys = players | (1 << FOREIGN_SPRITE_KEY);
        (players, keys)
    }

    /// Filtered `ai_spell_search` for pure predicates restricted to players in `players_mask`
    /// (with occupancy mask `occ_keys`).
    ///
    /// Runs `cheap` (unit-local checks) before `finder.contains` and `area` bounds, and
    /// `expensive` (visibility / area score) at most once per candidate. Skips `finder.nearest`
    /// completely when no candidate matches, and otherwise passes an O(1) membership test to
    /// `finder.nearest` to preserve exact cursor tie-breaking and early termination.
    fn ai_spell_search_players(
        &self,
        caster: Slot,
        radius: Option<u16>,
        players_mask: u16,
        occ_keys: u16,
        mut cheap: impl FnMut(Slot) -> bool,
        mut expensive: impl FnMut(Slot) -> bool,
    ) -> Slot {
        let (origin, area) = self.ai_spell_area(caster, radius);
        let res = self.ai_spell_search_players_inner(
            caster,
            origin,
            area,
            players_mask,
            occ_keys,
            &mut cheap,
            &mut expensive,
        );
        #[cfg(debug_assertions)]
        {
            let expected = self.ai_spell_search(caster, radius, |c| cheap(c) && expensive(c));
            debug_assert_eq!(res, expected);
        }
        res
    }

    #[allow(clippy::too_many_arguments)] // Internal helper sharing search bounds and masks.
    fn ai_spell_search_players_inner(
        &self,
        caster: Slot,
        origin: Origin,
        area: Rect,
        mut players_mask: u16,
        occ_keys: u16,
        cheap: &mut impl FnMut(Slot) -> bool,
        expensive: &mut impl FnMut(Slot) -> bool,
    ) -> Slot {
        if area.left >= area.right
            || area.top >= area.bottom
            || self.finder.generation_window_open()
            || self.units.records.len() > SPELL_BITSET_WORDS * 64
        {
            let pos = |u: Slot| {
                let q = self.unit_pos(u);
                (q.x, q.y)
            };
            return self
                .finder
                .nearest(origin, area, pos, |c| cheap(c) && expensive(c))
                .unwrap_or(Slot::NONE);
        }
        if !self.finder.may_hold(area, occ_keys) {
            return Slot::NONE;
        }
        if players_mask & (1 << 11) == 0
            && occ_keys & (1 << FOREIGN_SPRITE_KEY) != 0
            && self.finder.may_hold(area, 1 << FOREIGN_SPRITE_KEY)
        {
            players_mask |= 1 << 11;
        }
        let (lo_x, lo_y) = (area.left, area.top);
        let (hi_x, hi_y) = (area.right, area.bottom);
        let mut nhits = 0usize;
        let mut first = Slot::NONE;
        let mut bits = [0u64; SPELL_BITSET_WORDS];
        let mut mask = players_mask & 0x0fff;
        while mask != 0 {
            let ep = mask.trailing_zeros() as u8;
            mask &= mask - 1;
            for c in self.units.player_units(ep) {
                if c == caster || !cheap(c) || !self.finder.contains(c) {
                    continue;
                }
                let q = self.unit_pos(c);
                if q.x < lo_x || q.x >= hi_x || q.y < lo_y || q.y >= hi_y {
                    continue;
                }
                if !expensive(c) {
                    continue;
                }
                if nhits == 0 {
                    first = c;
                    nhits = 1;
                } else {
                    if nhits == 1 {
                        let f = first.index();
                        bits[f >> 6] |= 1u64 << (f & 63);
                    }
                    let idx = c.index();
                    bits[idx >> 6] |= 1u64 << (idx & 63);
                    nhits += 1;
                }
            }
        }
        if nhits == 0 {
            return Slot::NONE;
        }
        let pos = |u: Slot| {
            let q = self.unit_pos(u);
            (q.x, q.y)
        };
        if nhits == 1 {
            self.finder
                .nearest(origin, area, pos, |u| u == first)
                .unwrap_or(Slot::NONE)
        } else {
            self.finder
                .nearest(origin, area, pos, |u| {
                    let idx = u.index();
                    (bits[idx >> 6] >> (idx & 63)) & 1 != 0
                })
                .unwrap_or(Slot::NONE)
        }
    }

    fn ai_spell_search_enemy(
        &self,
        caster: Slot,
        radius: Option<u16>,
        cheap: impl FnMut(Slot) -> bool,
        expensive: impl FnMut(Slot) -> bool,
    ) -> Slot {
        let (pm, keys) = self.ai_enemy_masks(self.units[caster].player);
        self.ai_spell_search_players(caster, radius, pm, keys, cheap, expensive)
    }

    fn ai_spell_search_own(
        &self,
        caster: Slot,
        radius: Option<u16>,
        cheap: impl FnMut(Slot) -> bool,
        expensive: impl FnMut(Slot) -> bool,
    ) -> Slot {
        let p = self.units[caster].player;
        let bit = if p < 12 { 1u16 << p } else { 0 };
        let occ = if p == 11 {
            bit | (1 << FOREIGN_SPRITE_KEY)
        } else {
            bit
        };
        self.ai_spell_search_players(caster, radius, bit, occ, cheap, expensive)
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
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| self.ai_lockdown_cheap(u, c),
            |c| self.ai_spell_common(u, c),
        )
    }

    /// Shields first, then (not reacting) energy, at the same radius.
    pub(super) fn ai_emp_target(&self, u: Slot, react: bool) -> Slot {
        let r = if react { REACT } else { 0x800 };
        let t = self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| self.ai_emp_cheap(u, c, false),
            |c| self.ai_emp_expensive(u, c, false),
        );
        if t.is_some() || react {
            return t;
        }
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| self.ai_emp_cheap(u, c, true),
            |c| self.ai_emp_expensive(u, c, true),
        )
    }

    pub(super) fn ai_matrix_target(&self, u: Slot, react: bool) -> Slot {
        let r = if react { REACT } else { 0x800 };
        let (pm, keys) = self.ai_friendly_masks(self.units[u].player);
        self.ai_spell_search_players(u, Some(r), pm, keys, |c| self.ai_matrix_ok(u, c), |_| true)
    }

    pub(super) fn ai_irradiate_target(&mut self, u: Slot, react: bool) -> Slot {
        self.ai_mut().spell_force = react;
        let r = if react { REACT } else { 0x800 };
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| self.ai_irradiate_cheap(u, c),
            |c| self.ai_spell_common(u, c),
        )
    }

    /// Reacting, around it; else over the map.
    pub(super) fn ai_yamato_target(&self, u: Slot, react: bool) -> Slot {
        let r = react.then_some(0x200);
        self.ai_spell_search_enemy(
            u,
            r,
            |c| self.ai_yamato_cheap(c),
            |c| self.ai_spell_common(u, c),
        )
    }

    pub(super) fn ai_restoration_target(&self, u: Slot) -> Slot {
        self.ai_spell_search_own(u, Some(0x400), |c| self.ai_restoration_ok(u, c), |_| true)
    }

    /// The cached Medic's search over the map; none when reacting.
    pub(super) fn ai_restoration_fallback(&self, u: Slot, react: bool) -> Slot {
        if react {
            return Slot::NONE;
        }
        let p = self.units[u].player;
        self.ai_spell_search_own(
            u,
            None,
            |c| {
                let x = &self.units[c];
                x.player == p
                    && (x.parasites != 0 || x.effects.maelstrom != 0)
                    && self.ai_weapon_targets(u, W_RESTORATION, c)
            },
            |_| true,
        )
    }

    pub(super) fn ai_optical_flare_target(&self, u: Slot, react: bool) -> Slot {
        let r = if react { REACT } else { 0x400 };
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| {
                let x = &self.units[c];
                !is_building(x.unit_id.0)
                    && x.blind == 0
                    && (self.ai_active_detector(c) || self.ai_health(c) > 0x50)
            },
            |c| self.ai_spell_common(u, c),
        )
    }

    pub(super) fn ai_parasite_target(&self, u: Slot, react: bool) -> Slot {
        let r = if react { REACT } else { 0x800 };
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| self.ai_parasite_cheap(u, c),
            |c| self.ai_spell_common(u, c),
        )
    }

    pub(super) fn ai_broodlings_target(&mut self, u: Slot, react: bool) -> Slot {
        self.ai_mut().spell_force = react;
        let r = if react { REACT } else { 0x800 };
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| self.ai_broodlings_cheap(u, c),
            |c| self.ai_spell_common(u, c),
        )
    }

    pub(super) fn ai_ensnare_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| {
                let x = &self.units[c];
                x.ensnare_timer == 0
                    && x.status_flags & status::CAN_MOVE != 0
                    && self.ai_target_is_friend(u, x.order_target.unit)
                    && self.ai_weapon_targets(u, W_ENSNARE, c)
            },
            |c| self.ai_spell_common(u, c) && self.ai_area_score(u, c, W_ENSNARE, Enemies::Health),
        )
    }

    pub(super) fn ai_plague_target(&self, u: Slot, react: bool) -> Slot {
        let r = if react { REACT } else { 0x1000 };
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| {
                let x = &self.units[c];
                x.effects.plague == 0
                    && !is_hero(x.unit_id.0)
                    && self.ai_weapon_targets(u, W_PLAGUE, c)
            },
            |c| self.ai_spell_common(u, c) && self.ai_area_score(u, c, W_PLAGUE, Enemies::Health),
        )
    }

    /// The unit attacking its player's ground unit; an air attacker gives its own target.
    pub(super) fn ai_dark_swarm_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x400);
        let t = self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| self.ai_dark_swarm_cheap(u, c),
            |c| self.ai_dark_swarm_expensive(u, c),
        );
        if t.is_some() && self.units[t].status_flags & status::FLYING != 0 {
            return self.units[t].order_target.unit;
        }
        t
    }

    pub(super) fn ai_web_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x800);
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| self.ai_web_cheap(u, c),
            |c| self.ai_web_expensive(u, c),
        )
    }

    pub(super) fn ai_feedback_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| {
                let x = &self.units[c];
                nonhallucinated_caster(x)
                    && x.status_flags & status::GROUNDED_BUILDING == 0
                    && !is_hero(x.unit_id.0)
                    && i32::from(x.energy >> 8) >= self.ai_health(c)
            },
            |c| self.ai_spell_common(u, c),
        )
    }

    pub(super) fn ai_mind_control_target(&self, u: Slot) -> Slot {
        self.ai_spell_search_enemy(
            u,
            Some(0x400),
            |c| self.ai_mind_control_cheap(c),
            |c| self.ai_spell_common(u, c),
        )
    }

    pub(super) fn ai_maelstrom_target(&mut self, u: Slot, react: bool) -> Slot {
        self.ai_mut().spell_force = react;
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| self.ai_maelstrom_cheap(u, c),
            |c| self.ai_maelstrom_expensive(u, c),
        )
    }

    pub(super) fn ai_storm_target(&mut self, u: Slot, react: bool) -> Slot {
        self.ai_mut().spell_force = react;
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| {
                let x = &self.units[c];
                !matches!(x.unit_id.0, 0x49 | 0x0d | 0x55)
                    && !(0x51..=0x53).contains(&x.order.0)
                    && self.ai_weapon_targets(u, W_STORM, c)
            },
            |c| self.ai_spell_common(u, c) && self.ai_area_score(u, c, W_STORM, Enemies::Health),
        )
    }

    /// Its player's Archon, Scout, Arbiter or Carrier; none when reacting.
    pub(super) fn ai_hallucination_target(&self, u: Slot, react: bool) -> Slot {
        if react {
            return Slot::NONE;
        }
        let p = self.units[u].player;
        self.ai_spell_search_own(
            u,
            Some(0x400),
            |c| {
                let x = &self.units[c];
                x.player == p
                    && matches!(x.unit_id.0, 0x44 | 0x46 | 0x47 | 0x48)
                    && self.ai_tech_targetable(c)
            },
            |_| true,
        )
    }

    pub(super) fn ai_stasis_target(&self, u: Slot, react: bool) -> Slot {
        let r = self.ai_spell_radius(u, react, 0x400);
        self.ai_spell_search_enemy(
            u,
            Some(r),
            |c| {
                let x = &self.units[c];
                !is_building(x.unit_id.0)
                    && self.ai_target_is_friend(u, x.order_target.unit)
                    && self.ai_weapon_targets(u, W_STASIS, c)
            },
            |c| self.ai_spell_common(u, c) && self.ai_area_score(u, c, W_STASIS, Enemies::Health),
        )
    }

    /// From a safe region only: the map's nearest Carrier or Reaver of its player with a
    /// target and 10 shields or fewer.
    pub(super) fn ai_recall_target(&self, u: Slot) -> Slot {
        let p = self.units[u].player;
        if !self.ai_region_is_safe(p, self.unit_region(u)) {
            return Slot::NONE;
        }
        self.ai_spell_search_own(
            u,
            None,
            |c| {
                let x = &self.units[c];
                x.player == p
                    && x.order_target.unit.is_some()
                    && matches!(x.unit_id.0, 0x48 | 0x51..=0x53)
                    && x.shields >> 8 <= 10
            },
            |_| true,
        )
    }

    /// `ai_find_nuclear_strike_target`: the map's nearest enemy not invisible to
    /// the caster, seen or not, whose square of half-size 0xC0 scores 800.
    pub(super) fn ai_nuclear_strike_target(&self, u: Slot) -> Slot {
        let p = self.units[u].player;
        self.ai_spell_search_enemy(
            u,
            None,
            |c| !self.invisible_to(c, p) && self.units_are_enemies(u, c),
            |c| self.ai_nuke_score(u, c),
        )
    }

    /// `ai_accumulate_nuclear_strike_score` over the border query: each
    /// non-invincible enemy that is a worker or cannot move adds its health, and a building that
    /// is an active detector, a Sunken Colony or type 0x67 sets the sum to 800 outright.
    pub(super) fn ai_nuke_score(&self, u: Slot, c: Slot) -> bool {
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
    pub(super) fn ai_spell_common(&self, caster: Slot, c: Slot) -> bool {
        let x = &self.units[c];
        let p = self.units[caster].player;
        let s = x.flingy.sprite;
        s.is_some()
            && !matches!(x.unit_id.0, 0x49 | 0x0d | 0x55)
            && !(0x51..=0x53).contains(&x.order.0)
            && !self.invisible_to(c, p)
            && self.units_are_enemies(caster, c)
            && u32::from(self.sprites[s].visibility) & (1 << (p & 31)) != 0
    }

    /// `check_weapon_targeting_flags(caster, w, c)`: the splash test, plus flag
    /// 0x100 (own units only).
    pub(super) fn ai_weapon_targets(&self, caster: Slot, w: usize, c: Slot) -> bool {
        self.weapon_can_target(w, c)
            && (weapons::TARGET_FLAGS[w] & 0x100 == 0
                || self.units[caster].player == self.units[c].player)
    }

    /// `unit_current_health`: hit points shown plus shields shown when the type has shields.
    pub(super) fn ai_health(&self, c: Slot) -> i32 {
        let x = &self.units[c];
        let hp = hp_displayed(x) as i32;
        if units::SHIELD_ENABLED[x.unit_id.index()] != 0 {
            hp.wrapping_add(x.shields >> 8)
        } else {
            hp
        }
    }

    /// `unit_is_active_detector`.
    pub(super) fn ai_active_detector(&self, c: Slot) -> bool {
        let x = &self.units[c];
        flags(x.unit_id.0) & special_ability::DETECTOR != 0
            && x.status_flags & status::COMPLETED != 0
            && !crate::timers::is_disabled(x)
            && x.blind == 0
    }

    /// `check_tech_targeting`'s unit test for Defensive Matrix and Hallucination, without
    /// the Interceptor test: not invincible, not in stasis, not a building.
    pub(super) fn ai_tech_targetable(&self, c: Slot) -> bool {
        let x = &self.units[c];
        x.status_flags & status::INVINCIBLE == 0
            && x.effects.stasis == 0
            && !is_building(x.unit_id.0)
    }

    /// The candidate's target is a unit of a player below 8 allied to the caster.
    pub(super) fn ai_target_is_friend(&self, caster: Slot, t: Slot) -> bool {
        t.is_some() && self.units[t].player < 8 && !self.units_are_enemies(caster, t)
    }

    /// The area score of the Storm, Plague, Ensnare, Stasis and Maelstrom filters: in the
    /// square of half-size 0x60 around the candidate (a border query), the enemies' health
    /// must reach 250 (unless `ai_spell_target_force`) and exceed twice that of the others
    /// the weapon can hit, the caster among them.
    pub(super) fn ai_area_score(&self, caster: Slot, c: Slot, w: usize, enemies: Enemies) -> bool {
        let p = self.unit_pos(c);
        let rect = Rect::new(
            p.x.wrapping_sub(0x60),
            p.y.wrapping_sub(0x60),
            p.x.wrapping_add(0x60),
            p.y.wrapping_add(0x60),
        );
        if !self.finder.generation_window_open() {
            let mut enemy = 0u32;
            let mut others = 0u32;
            self.finder.border_each(rect, |e| {
                let x = &self.units[e];
                if x.status_flags & status::INVINCIBLE != 0 || !self.ai_weapon_targets(caster, w, e)
                {
                    return;
                }
                if self.units_are_enemies(caster, e) {
                    if e == caster {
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
                } else {
                    others = others.wrapping_add(self.ai_health(e) as u32);
                }
            });
            return (self.ai().spell_force || enemy >= 0xfa) && enemy > others.wrapping_mul(2);
        }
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
}

pub(super) fn flags(id: u16) -> u32 {
    units::SPECIAL_ABILITY_FLAGS
        .get(usize::from(id))
        .copied()
        .unwrap_or(0)
}

pub(super) fn is_building(id: u16) -> bool {
    flags(id) & special_ability::BUILDING != 0
}

pub(super) fn is_hero(id: u16) -> bool {
    flags(id) & special_ability::HERO != 0
}

/// `unit_is_non_hallucinated_spellcaster`.
pub(super) fn nonhallucinated_caster(x: &crate::unit::Unit) -> bool {
    flags(x.unit_id.0) & special_ability::SPELLCASTER != 0
        && x.status_flags & status::HALLUCINATION == 0
}
