//! The condition table and the counts it and the actions read: the player
//! groups, the unit-count cache, resources, kills, deaths and scores.

use super::CountCache;
use super::program::Condition;
use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::players::PLAYERS;
use crate::scores::row;
use crate::setup::player_kind;
use crate::unit::status;
use crate::vision::Elevation;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// The unit-id groups a condition or action may name, and None (228), which names no type.
pub(super) const NONE: u16 = 228;
const ANY_UNIT: u16 = 229;
const MEN: u16 = 230;
const BUILDINGS: u16 = 231;
const FACTORIES: u16 = 232;
/// Unit ids past the groups count nothing.
const UNIT_IDS: u16 = 233;

/// units.dat group flags the counts read.
const GROUP_MEN: u8 = 0x8;
const GROUP_BUILDING: u8 = 0x10;
const GROUP_FACTORY: u8 = 0x20;
/// The eggs a location counts as men: Zerg Egg, Cocoon, Lurker Egg.
const EGG: u16 = 0x24;
const COCOON: u16 = 0x3b;
const LURKER_EGG: u16 = 0x61;
/// The capture-the-flag beacon's flag.
const FLAG: u16 = 0xd7;
const NUCLEAR_SILO: u16 = 0x6c;
const NUCLEAR_MISSILE: u16 = 0x0e;
const MARINE: u16 = 0x00;
/// The techs of the original game, ahead of Brood War's.
const ORIGINAL_TECHS: usize = 24;

/// The comparisons (+0xE).
const AT_LEAST: u8 = 0;
const AT_MOST: u8 = 1;
const EXACTLY: u8 = 10;
/// A Switch condition's states.
const SWITCH_SET: u8 = 2;
const SWITCH_CLEARED: u8 = 3;

/// The player selectors past the players themselves.
pub(super) mod selector {
    pub const CURRENT: u32 = 13;
    pub const FOES: u32 = 14;
    pub const ALLIES: u32 = 15;
    pub const NEUTRAL: u32 = 16;
    pub const ALL_PLAYERS: u32 = 17;
    pub const FORCE_1: u32 = 18;
    pub const FORCE_4: u32 = 21;
    pub const NON_ALLIED_VICTORY: u32 = 26;
}

/// A player group's members in the order its helper walks them, as the player ids the
/// per-player callback receives (which may be past the players: the callback counts those as
/// nothing).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Members {
    ids: [u32; PLAYERS],
    len: usize,
}

impl Members {
    fn push(&mut self, p: u32) {
        if self.len < PLAYERS {
            self.ids[self.len] = p;
            self.len += 1;
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.ids[..self.len].iter().copied()
    }
}

/// Whether a selector names a group the helpers walk (foes to force 4, and 26).
pub(super) fn is_group(sel: u32) -> bool {
    (selector::FOES..=selector::FORCE_4).contains(&sel) || sel == selector::NON_ALLIED_VICTORY
}

/// `a` compared with `b` (`comparison` 0 at least, 1 at most, 10 exactly; any other is false).
fn compare(a: u32, comparison: u8, b: u32) -> bool {
    match comparison {
        AT_LEAST => a >= b,
        AT_MOST => a <= b,
        EXACTLY => a == b,
        _ => false,
    }
}

impl Game {
    /// One condition of the table, for the trigger of player `cur`.
    pub(super) fn trigger_condition(&mut self, c: &Condition, cur: usize) -> bool {
        let (cmp, amount) = (c.comparison, c.amount);
        match c.condition {
            1 => compare(self.triggers.countdown, cmp, amount),
            2 => {
                self.fill_all_map_counts();
                let n = self.sum_members(c.player, cur, |g, p| {
                    g.trigger_unit_count(p, c.unit_id, cmp != AT_MOST)
                });
                compare(n, cmp, amount)
            }
            4 => {
                let n = self.sum_members(c.player, cur, |g, p| g.trigger_resources(p, c.kind));
                compare(n, cmp, amount)
            }
            5 => {
                let n = self.sum_members(c.player, cur, |g, p| g.trigger_kills(p, c.unit_id));
                compare(n, cmp, amount)
            }
            6 => {
                self.fill_all_map_counts();
                self.most(cur, |g, p| g.trigger_unit_count(p, c.unit_id, true))
            }
            8 => self.most(cur, |g, p| g.trigger_kills(p, c.unit_id)),
            9 => self.most(cur, |g, p| g.trigger_score(p, c.kind)),
            10 => self.most(cur, |g, p| g.trigger_resources(p, c.kind)),
            11 => {
                let n = usize::from(c.kind);
                let set = self.triggers.switches[n >> 5] & (1 << (n & 31)) != 0;
                match cmp {
                    SWITCH_SET => set,
                    SWITCH_CLEARED => !set,
                    _ => false,
                }
            }
            12 => compare(self.triggers.elapsed_seconds, cmp, amount),
            14 => {
                let n = self.sum_members(c.player, cur, |g, p| {
                    usize::try_from(p).map_or(0, |p| g.opponent_count(p))
                });
                compare(n, cmp, amount)
            }
            15 => {
                let n = self.sum_members(c.player, cur, |g, p| g.trigger_deaths(p, c.unit_id));
                compare(n, cmp, amount)
            }
            16 => {
                self.fill_all_map_counts();
                self.least(cur, |g, p| g.trigger_unit_count(p, c.unit_id, true))
            }
            18 => self.least(cur, |g, p| g.trigger_kills(p, c.unit_id)),
            19 => self.least(cur, |g, p| g.trigger_score(p, c.kind)),
            20 => self.least(cur, |g, p| g.trigger_resources(p, c.kind)),
            21 => {
                let n = self.sum_members(c.player, cur, |g, p| g.trigger_score(p, c.kind));
                compare(n, cmp, amount)
            }
            22 => true,
            3 => {
                let Some(loc) = (c.location as u8).checked_sub(1) else {
                    return false;
                };
                self.fill_location_counts(loc);
                let n = self.sum_members(c.player, cur, |g, p| {
                    g.trigger_unit_count(p, c.unit_id, cmp != AT_MOST)
                });
                compare(n, cmp, amount)
            }
            7 | 17 => {
                let Some(loc) = (c.location as u8).checked_sub(1) else {
                    return false;
                };
                self.fill_location_counts(loc);
                let count = |g: &Self, p| g.trigger_unit_count(p, c.unit_id, true);
                if c.condition == 7 {
                    self.most(cur, count)
                } else {
                    self.least(cur, count)
                }
            }
            // 13 Mission Briefing, 23 Never.
            _ => false,
        }
    }

    /// The members of player group `sel` for the trigger of player `cur` (the `trigger_for_each_*`
    /// helpers): a player itself; the current player; foes, allies or neutrals among the
    /// active players by `cur`'s alliance with them (0, 2 or 1); all players, the active ones
    /// then 8 to 11; a force's active players; the active players not mutually allied for
    /// victory with `cur`. Selectors 22 to 25 have none.
    pub(super) fn trigger_members(&self, sel: u32, cur: usize) -> Members {
        let mut m = Members::default();
        if !is_group(sel) {
            if sel == selector::CURRENT {
                m.push(cur as u32);
            } else if !(22..=25).contains(&sel) {
                m.push(sel);
            }
            return m;
        }
        for p in self.group_candidates(sel).iter() {
            if self.in_group(sel, cur, p as usize) {
                m.push(p);
            }
        }
        m
    }

    /// The players a group's helper walks, in order: the active players, then for all
    /// players 8 to 11.
    pub(super) fn group_candidates(&self, sel: u32) -> Members {
        let mut m = Members::default();
        let (order, n) = self.trigger_player_order();
        for &p in &order[..n] {
            m.push(p as u32);
        }
        if sel == selector::ALL_PLAYERS {
            for p in 8..12 {
                m.push(p);
            }
        }
        m
    }

    /// Whether candidate `p` is in group `sel` now: the helpers test each player as they reach
    /// it, so an action that changes alliances changes the later tests.
    pub(super) fn in_group(&self, sel: u32, cur: usize, p: usize) -> bool {
        use selector as s;
        let a = &self.players.alliances;
        match sel {
            s::FOES => p != cur && a[cur][p] == 0,
            s::ALLIES => p != cur && a[cur][p] == 2,
            s::NEUTRAL => p != cur && a[cur][p] == 1,
            s::FORCE_1..=s::FORCE_4 => u32::from(self.players.forces[p]) == sel - 17,
            s::NON_ALLIED_VICTORY => p != cur && !(a[p][cur] == 2 && a[cur][p] == 2),
            _ => true,
        }
    }

    /// A count summed over a group's members.
    fn sum_members(&self, sel: u32, cur: usize, f: impl Fn(&Self, u32) -> u32) -> u32 {
        let m = self.trigger_members(sel, cur);
        m.iter().fold(0u32, |n, p| n.wrapping_add(f(self, p)))
    }

    /// The "most" conditions: whether `cur`'s value is at least every active player's.
    fn most(&self, cur: usize, f: impl Fn(&Self, u32) -> u32) -> bool {
        let (order, n) = self.trigger_player_order();
        let (mut mine, mut best) = (0, 0);
        for &p in &order[..n] {
            let v = f(self, p as u32);
            if p == cur {
                mine = v;
            }
            best = best.max(v);
        }
        mine >= best
    }

    /// The "least" conditions: whether `cur`'s value is at most every active player's.
    fn least(&self, cur: usize, f: impl Fn(&Self, u32) -> u32) -> bool {
        let (order, n) = self.trigger_player_order();
        let (mut mine, mut best) = (u32::MAX, u32::MAX);
        for &p in &order[..n] {
            let v = f(self, p as u32);
            if p == cur {
                mine = v;
            }
            best = best.min(v);
        }
        mine <= best
    }

    /// `prepare_trigger_unit_count_cache_all_map`: unless the caches hold the
    /// whole map's counts, copy them: per type, then men, buildings and factories, all and
    /// completed.
    pub(super) fn fill_all_map_counts(&mut self) {
        if self.triggers.cache == CountCache::AllMap {
            return;
        }
        self.triggers.cache = CountCache::AllMap;
        let t = &mut self.triggers;
        let (all, done) = (&self.players.all, &self.players.completed);
        for (row, src) in t.all_units_cache.iter_mut().zip(all.by_type.iter()) {
            *row = src.map(|n| n as u32);
        }
        for (row, src) in t.completed_units_cache.iter_mut().zip(done.by_type.iter()) {
            *row = src.map(|n| n as u32);
        }
        let rows = [
            all.men,
            done.men,
            all.buildings,
            done.buildings,
            all.factories,
            done.factories,
        ];
        for (dst, src) in t.category_cache.iter_mut().zip(rows) {
            *dst = src.map(|n| n as u32);
        }
    }

    /// `prepare_trigger_unit_count_cache_for_location`: unless the caches hold
    /// this location's counts, zero them and count every unit whose box meets the location
    /// (`find_units_intersecting_rect`, the corners cut to 16 bits) with
    /// `count_trigger_unit_in_location`.
    pub(super) fn fill_location_counts(&mut self, loc: u8) {
        if self.triggers.cache == CountCache::Location(loc) {
            return;
        }
        self.triggers.cache = CountCache::Location(loc);
        let t = &mut self.triggers;
        for row in t.all_units_cache.iter_mut() {
            *row = [0; PLAYERS];
        }
        for row in t.completed_units_cache.iter_mut() {
            *row = [0; PLAYERS];
        }
        t.category_cache = [[0; PLAYERS]; 6];
        let l = t
            .locations
            .get(usize::from(loc))
            .copied()
            .unwrap_or_default();
        let rect = Rect::new(l.left as i16, l.top as i16, l.right as i16, l.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        for &u in &found {
            self.count_unit_in_location(u, l.flags);
        }
        found.clear();
        self.query.give(found);
    }

    /// `unit_excluded_by_location_elevation`: the location's flag for the unit's
    /// ground height, low, middle or high (1, 2, 4), or for an air unit 8, 0x10, 0x20.
    pub(super) fn excluded_by_elevation(&self, u: Slot, flags: u16) -> bool {
        let air = self.units[u].status_flags & status::FLYING != 0;
        let level = match self.elevation_at(self.unit_pos(u)) {
            Elevation::Low => 0,
            Elevation::Middle => 1,
            Elevation::High => 2,
        };
        flags & (1 << (level + if air { 3 } else { 0 })) != 0
    }

    /// `count_trigger_unit_in_location`: a unit the location's elevation flags exclude, a
    /// hallucination or a subunit counts nothing. Otherwise its type counts, a factory and men
    /// (the men flag, or an egg or cocoon) or else buildings, all of them, and the completed
    /// counts if it is complete.
    fn count_unit_in_location(&mut self, u: Slot, flags: u16) {
        if self.excluded_by_elevation(u, flags) {
            return;
        }
        let unit = &self.units[u];
        if unit.status_flags & status::HALLUCINATION != 0
            || crate::collision::is_subunit_type(unit.unit_id)
        {
            return;
        }
        let (id, p) = (unit.unit_id.0, usize::from(unit.player));
        if p >= PLAYERS {
            return;
        }
        let group = units::STAR_EDIT_GROUP_FLAGS[usize::from(id)];
        let t = &mut self.triggers;
        t.all_units_cache[usize::from(id)][p] += 1;
        if group & GROUP_FACTORY != 0 {
            t.category_cache[4][p] += 1;
        }
        if group & GROUP_MEN != 0 || matches!(id, EGG | COCOON | LURKER_EGG) {
            t.category_cache[0][p] += 1;
        } else if group & GROUP_BUILDING != 0 {
            t.category_cache[2][p] += 1;
        }
        if self.units[u].status_flags & status::COMPLETED != 0 {
            self.count_completed_unit(u);
        }
    }

    /// `count_completed_trigger_unit`: the unit's type under its player, the
    /// passengers of a transport (whatever they are), the fighters inside a hangar, a carried
    /// powerup (a flag is counted as a unit of its own) and a silo's ready missile, then its
    /// factory and men or building counts.
    fn count_completed_unit(&mut self, u: Slot) {
        let unit = &self.units[u];
        let (id, p) = (unit.unit_id.0, usize::from(unit.player));
        if p >= PLAYERS {
            return;
        }
        let group = units::STAR_EDIT_GROUP_FLAGS[usize::from(id)];
        self.triggers.completed_units_cache[usize::from(id)][p] += 1;
        if self.can_transport_units(u) {
            for i in 0..8 {
                let passenger = self.passenger(u, i);
                if passenger.is_some() {
                    self.count_completed_unit(passenger);
                }
            }
        }
        if crate::orders::hangar::uses_hangar(id) {
            let inside = u32::from(self.hangar_inside_count(u));
            let fighter = if crate::orders::hangar::is_carrier_family(id) {
                crate::orders::hangar::INTERCEPTOR
            } else {
                crate::orders::hangar::SCARAB
            };
            self.triggers.completed_units_cache[usize::from(fighter)][p] += inside;
        }
        if units::SPECIAL_ABILITY_FLAGS[usize::from(id)] & special_ability::WORKER != 0 {
            let carried = self.units[u].worker.powerup;
            if carried.is_some() {
                let pid = self.units[carried].unit_id.0;
                if pid == FLAG {
                    self.count_completed_unit(carried);
                } else {
                    self.triggers.completed_units_cache[usize::from(pid)][p] += 1;
                }
            }
        }
        if id == NUCLEAR_SILO && self.units[u].building.silo_ready != 0 {
            self.triggers.completed_units_cache[usize::from(NUCLEAR_MISSILE)][p] += 1;
        }
        let t = &mut self.triggers;
        if group & GROUP_FACTORY != 0 {
            t.category_cache[5][p] += 1;
        }
        if group & GROUP_MEN != 0 {
            t.category_cache[1][p] += 1;
        } else if group & GROUP_BUILDING != 0 {
            t.category_cache[3][p] += 1;
        }
    }

    /// `trigger_unit_count` for one player, from the caches: all units, or with
    /// `completed_only` the completed ones. Any unit is men and buildings.
    pub(super) fn trigger_unit_count(&self, p: u32, unit: u16, completed_only: bool) -> u32 {
        let t = &self.triggers;
        let Ok(p) = usize::try_from(p) else { return 0 };
        if p >= PLAYERS || unit >= UNIT_IDS {
            return 0;
        }
        let c = usize::from(completed_only);
        let cat = |k: usize| t.category_cache[2 * k + c][p];
        match unit {
            ANY_UNIT => cat(0).wrapping_add(cat(1)),
            MEN => cat(0),
            BUILDINGS => cat(1),
            FACTORIES => cat(2),
            // The completed count of None is every Marine of the player's in the cache, complete
            // or not (scenario `trig-none`). Its count of all units, the "at most" form of
            // Command and Bring, is marked inexact at the start (`mark_none_at_most`).
            NONE if completed_only => t.all_units_cache[usize::from(MARINE)][p],
            NONE => 0,
            u => {
                let cache = if completed_only {
                    &t.completed_units_cache
                } else {
                    &t.all_units_cache
                };
                cache.get(usize::from(u)).map_or(0, |row| row[p])
            }
        }
    }

    /// `trigger_resource_count`: ore, gas, or both.
    fn trigger_resources(&self, p: u32, kind: u8) -> u32 {
        let Some(p) = usize::try_from(p).ok().filter(|&p| p < PLAYERS) else {
            return 0;
        };
        let pl = &self.players;
        match kind {
            0 => pl.minerals[p],
            1 => pl.gas[p],
            2 => pl.gas[p].wrapping_add(pl.minerals[p]),
            _ => 0,
        }
    }

    /// `trigger_kill_count`: kills of a type, or the men killed and buildings
    /// razed score rows for the groups.
    pub(super) fn trigger_kills(&self, p: u32, unit: u16) -> u32 {
        self.per_type_count(
            p,
            unit,
            [row::MEN_KILLED, row::BUILDINGS_RAZED, row::FACTORIES_RAZED],
            true,
        )
    }

    /// `trigger_death_count`: deaths of a type, or the lost rows for the groups.
    pub(super) fn trigger_deaths(&self, p: u32, unit: u16) -> u32 {
        self.per_type_count(
            p,
            unit,
            [row::MEN_LOST, row::BUILDINGS_LOST, row::FACTORIES_LOST],
            false,
        )
    }

    /// A kills or deaths count: the per-type table, or the men, building and factory rows for
    /// the groups (any unit is men and buildings).
    fn per_type_count(&self, p: u32, unit: u16, rows: [usize; 3], kills: bool) -> u32 {
        let Some(p) = usize::try_from(p).ok().filter(|&p| p < PLAYERS) else {
            return 0;
        };
        let s = &self.players.scores;
        let r = |k: usize| s.rows[rows[k]][p];
        match unit {
            ANY_UNIT => r(0).wrapping_add(r(1)),
            MEN => r(0),
            BUILDINGS => r(1),
            FACTORIES => r(2),
            // Kills of None are the player's Marine deaths (scenario `trig-none`).
            NONE if kills => s.deaths[usize::from(MARINE)][p],
            NONE => self.deaths_of_none(p),
            u if usize::from(u) < units::COUNT => {
                let table = if kills { &s.kills } else { &s.deaths };
                table[usize::from(u)][p]
            }
            _ => 0,
        }
    }

    /// The value the engine gives for Deaths of None of player `p` below 12: 0x01010101 for
    /// every player while the original game's techs are all available (scenario `trig-none`); the
    /// reason for the derivation is recorded privately. Set Deaths of None writes nothing.
    fn deaths_of_none(&self, p: usize) -> u32 {
        let k = 4 * p;
        let row = &self.players.tech_available[k / ORIGINAL_TECHS];
        let t = k % ORIGINAL_TECHS;
        u32::from_le_bytes([row[t], row[t + 1], row[t + 2], row[t + 3]])
    }

    /// `trigger_score_value`: total, units, buildings, both, kills, razings, both,
    /// custom.
    fn trigger_score(&self, p: u32, kind: u8) -> u32 {
        let Some(p) = usize::try_from(p).ok().filter(|&p| p < PLAYERS) else {
            return 0;
        };
        let s = &self.players.scores.rows;
        let (units, buildings) = (s[row::UNIT_SCORE][p], s[row::BUILDING_SCORE][p]);
        let (kills, razings) = (s[row::KILL_SCORE][p], s[row::RAZING_SCORE][p]);
        let custom = self.triggers.custom_score[p];
        match kind {
            0 => [units, buildings, kills, razings, custom]
                .into_iter()
                .fold(0u32, u32::wrapping_add),
            1 => units,
            2 => buildings,
            3 => units.wrapping_add(buildings),
            4 => kills,
            5 => razings,
            6 => kills.wrapping_add(razings),
            7 => custom,
            _ => 0,
        }
    }

    /// `trigger_opponent_count`.
    pub(super) fn opponent_count(&self, me: usize) -> u32 {
        if me >= 8 {
            return 0;
        }
        let kind = self.players.kinds[me];
        if matches!(kind, player_kind::NEUTRAL | player_kind::RESCUE_PASSIVE) {
            return 0;
        }
        let a = &self.players.alliances;
        let walked = self.trigger_players_mask();
        let counted = |p: usize| {
            walked[p]
                && !matches!(
                    self.players.kinds[p],
                    player_kind::NEUTRAL | player_kind::RESCUE_PASSIVE
                )
        };
        let mut marked = [false; 8];
        for p in (0..8).filter(|&p| counted(p)) {
            if p != me && !(a[me][p] == 2 && a[p][me] == 2) {
                continue;
            }
            for q in (0..8).filter(|&q| counted(q) && q != p) {
                if a[q][p] != 2 || a[p][q] != 2 {
                    marked[q] = true;
                }
            }
        }
        marked.iter().filter(|&&m| m).count() as u32
    }
}
