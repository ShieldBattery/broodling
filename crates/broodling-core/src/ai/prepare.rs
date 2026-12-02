//! An attack's preparation (`computer-ai-attacks.md` 2): `ai_attack_prepare`
//! floods the region graph from the player's own regions to the enemy's, then picks an enemy
//! region to attack and a staging region near it, which enters state 8.

use super::regions::rflag;
use super::reinforce::square;
use super::{NONE, REGION_SLOTS, flag};
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use broodling_rules::generated::units;

/// The flood's marks, by region.
mod mark {
    pub const EMPTY: u8 = 0;
    /// An enemy's attacker or building stands in it.
    pub const ENEMY: u8 = 1;
    /// An enemy region the flood reached.
    pub const REACHED_ENEMY: u8 = 2;
    /// A target: an enemy region the flood reached in an earlier round.
    pub const TARGET: u8 = 3;
    /// An empty region next to a target: the flood stops there.
    pub const BORDER: u8 = 4;
    /// One of the player's own regions.
    pub const OWN: u8 = 5;
    /// An empty region the flood reached.
    pub const REACHED: u8 = 6;
}

const SLOTS: usize = REGION_SLOTS as usize;
/// The staging search's rings, in the order it tries them; without the second pass only the
/// rings of 4 and more.
const RINGS: [u8; 5] = [4, 3, 5, 6, 2];
/// The tile count a staging region needs to be chosen by distance.
const STAGING_TILES: u16 = 60;
const FAR: u32 = 0x5f5_e0ff;
/// units.dat special ability flag: flyer.
const FLYER: u32 = 0x4;

impl Game {
    /// `ai_attack_prepare(p, x, y, replace_time, retry_air)`: true when no attack
    /// was set up by this call (throttled, one already staged or none found), false when a
    /// staging region was chosen. Without a staging region and with `retry_air`, a second try
    /// by air paths; failing that the throttle is set.
    pub(super) fn ai_attack_prepare(
        &mut self,
        p: u8,
        at: (i32, i32),
        replace_time: bool,
        retry_air: bool,
    ) -> bool {
        let a = &self.ai().players[usize::from(p)];
        if a.cooldowns[2] != 0 {
            return true;
        }
        if a.attack_grouping_region != 0 {
            return self.ai().region(p, a.attack_grouping_region - 1).state != 8;
        }
        let mut marks = [mark::EMPTY; SLOTS];
        self.ai_attack_flood(p, &mut marks);
        let force = &self.ai().players[usize::from(p)].attack_force;
        let air = force[0] != 0
            && force
                .iter()
                .take_while(|&&v| v != 0)
                .all(|&v| units::SPECIAL_ABILITY_FLAGS[usize::from(v - 1)] & FLYER != 0);
        self.ai_mut().players[usize::from(p)].flags |= flag::ATTACK_PREPARED;
        let tries = [(false, air), (true, air), (false, true), (true, true)];
        let n = if retry_air && !air { 4 } else { 2 };
        for pass in tries.into_iter().take(n) {
            if pass.1 {
                self.ai_unbuilt("an AI attack prepared by air");
            }
            if self.ai_attack_choose_region(p, &marks, at, pass, replace_time) {
                return false;
            }
        }
        if n == 4 {
            self.ai_mut().players[usize::from(p)].cooldowns[2] = 1;
        }
        true
    }

    /// The flood: the player's buildings' regions (or, with none, every unit's) are its own;
    /// the regions of enemy attackers and buildings it sees are the enemy's. Own and reached
    /// empty regions spread to empty and enemy neighbours, round after round; the enemy regions
    /// reached in a round become targets, closing their empty neighbours.
    fn ai_attack_flood(&mut self, p: u8, marks: &mut [u8; SLOTS]) {
        let mut set = |g: &Self, u: Slot, v: u8| {
            if let Some(m) = marks.get_mut(usize::from(g.unit_region(u))) {
                *m = v;
            }
        };
        let mut building = false;
        let own = |g: &Self, u: Slot| {
            !g.removed_or_dying(u) && !crate::collision::is_subunit_type(g.units[u].unit_id)
        };
        for u in self.units.player_units(p) {
            if own(self, u) && self.unit_is_building(u) {
                building = true;
                set(self, u, mark::OWN);
            }
        }
        if !building {
            for u in self.units.player_units(p) {
                if own(self, u) {
                    set(self, u, mark::OWN);
                }
            }
        }
        let mut u = self.units.active.head();
        while let Some(x) = u.get() {
            u = crate::list::next_of(&self.units.links, x);
            if self.removed_or_dying(x)
                || !(self.has_attack_capability(x) || self.unit_is_building(x))
                || self.invisible_to(x, p)
                || !self.player_is_enemy_of_unit(usize::from(p), x)
            {
                continue;
            }
            set(self, x, mark::ENEMY);
        }
        let Some(terrain) = self.world.terrain_arc() else {
            return;
        };
        let regions = terrain.regions();
        let n = usize::from(self.ai().region_count).min(SLOTS);
        let avail = |r: usize| {
            let all = regions.neighbours(r as u16);
            &all[..all.len() - usize::from(regions.ignored_neighbours(r as u16))]
        };
        loop {
            let before = *marks;
            let mut grew = false;
            for r in (0..n).filter(|&r| before[r] >= mark::OWN) {
                for &nb in avail(r) {
                    let m = &mut marks[usize::from(nb)];
                    match *m {
                        mark::ENEMY => *m = mark::REACHED_ENEMY,
                        mark::EMPTY => *m = mark::REACHED,
                        _ => continue,
                    }
                    grew = true;
                }
            }
            if !grew {
                break;
            }
            let before = *marks;
            for r in (0..n).filter(|&r| before[r] == mark::REACHED_ENEMY) {
                marks[r] = mark::TARGET;
                for &nb in avail(r) {
                    if marks[usize::from(nb)] == mark::EMPTY {
                        marks[usize::from(nb)] = mark::BORDER;
                    }
                }
            }
        }
    }

    /// `ai_rebuild_region_table`: every target with a staging region is a
    /// candidate; one is chosen (at random for a campaign AI), becomes the attack region and
    /// enters state 8 with its target. False when there is no candidate.
    fn ai_attack_choose_region(
        &mut self,
        p: u8,
        marks: &[u8; SLOTS],
        at: (i32, i32),
        pass: (bool, bool),
        replace_time: bool,
    ) -> bool {
        let mut targets = [0u16; SLOTS];
        let mut staging = [0u16; SLOTS];
        let mut count = 0;
        let n = self.ai().region_count.min(REGION_SLOTS as u16);
        for t in 1..n {
            if marks[usize::from(t)] != mark::TARGET {
                continue;
            }
            if let Some(s) = self.ai_attack_staging(p, t, marks, at, pass) {
                targets[count] = t;
                staging[count] = s;
                count += 1;
            }
        }
        if count == 0 {
            return false;
        }
        let k = if count == 1 {
            0
        } else if self.campaign(p) {
            self.ai_unbuilt("a campaign AI's attack region");
            usize::from(self.rng.draw()) % count
        } else {
            self.ai_attack_choose_candidate(p, &targets[..count])
        };
        let s = staging[k];
        let now = self.triggers.elapsed_seconds;
        let a = &mut self.ai_mut().players[usize::from(p)];
        if replace_time || a.last_attack_second == 0 {
            a.last_attack_second = now;
        }
        a.attack_grouping_region = s + 1;
        self.change_ai_region_state(p, s, 8);
        self.ai_mut().region_mut(p, s).target_region = targets[k];
        true
    }

    /// `rebuild_pathing_region_adjacency(p, t, marks, x, y, second, air)`: the
    /// reached empty regions within five steps of target `t` (by ground neighbours, or all
    /// available ones by air) through regions in state 0, 4 or 5, by ring; in ring order 4, 3,
    /// 5, 6, 2 (only 4 to 6 in the first pass), the safe region of 60 tiles or more nearest the
    /// point. A campaign AI falls back to the largest region seen.
    fn ai_attack_staging(
        &mut self,
        p: u8,
        t: u16,
        marks: &[u8; SLOTS],
        at: (i32, i32),
        (second, air): (bool, bool),
    ) -> Option<u16> {
        let terrain = self.world.terrain()?;
        let regions = terrain.regions();
        let n = usize::from(self.ai().region_count).min(SLOTS);
        let mut ring = [0u8; SLOTS];
        ring[usize::from(t)] = 1;
        for k in 1..=5u8 {
            for r in 1..n {
                if ring[r] != k {
                    continue;
                }
                let all = regions.neighbours(r as u16);
                let list = if air {
                    &all[..all.len() - usize::from(regions.ignored_neighbours(r as u16))]
                } else {
                    regions.ground_neighbours(r as u16)
                };
                for &nb in list {
                    let i = usize::from(nb);
                    let state = self.ai().region(p, nb).state;
                    if matches!(state, 0 | 4 | 5) && ring[i] == 0 && marks[i] == mark::REACHED {
                        ring[i] = k + 1;
                    }
                }
            }
        }
        let (mut tiles, mut largest) = (0u16, None);
        let mut near = (FAR, None);
        for k in RINGS {
            if !second && k < 4 {
                continue;
            }
            for r in (1..n).filter(|&r| ring[r] == k) {
                let id = r as u16;
                if self.ai().region(p, id).flags & rflag::UNSAFE != 0 {
                    continue;
                }
                let tc = regions.regions()[r].tile_count;
                if tc > tiles {
                    tiles = tc;
                    largest = Some(id);
                }
                if tc >= STAGING_TILES {
                    let c = self.region_centre(id);
                    let d =
                        approximate_distance(at.0 - i32::from(c.x), at.1 - i32::from(c.y)) as u32;
                    if d < near.0 {
                        near = (d, Some(id));
                    }
                }
            }
            if near.1.is_some() {
                return near.1;
            }
        }
        if self.campaign(p) && largest.is_some() {
            self.ai_unbuilt("a campaign AI's attack region");
            return largest;
        }
        None
    }

    /// `choose_ai_attack_region_candidate_index(p, n, targets)`: from the
    /// player's newest town, the target whose square of 0x200 around its centre holds the least
    /// enemy strength (the larger of air and ground), among those not 0x280 farther than the
    /// best so far; a target 0x280 nearer than the best always wins.
    fn ai_attack_choose_candidate(&mut self, p: u8, targets: &[u16]) -> usize {
        let town = self.ai().town_lists[usize::from(p)];
        if town == NONE {
            return 0;
        }
        let home = self.ai().towns.rec[usize::from(town)].position;
        let (mut best_d, mut best_s, mut best) = (FAR, FAR, 0);
        for (i, &t) in targets.iter().enumerate() {
            let c = self.region_centre(t);
            let d = distance(home, c);
            if d > best_d.wrapping_add(0x280) {
                continue;
            }
            let mut found = self.query.take();
            self.finder.border_query(square(c, 0x200), &mut found);
            let (mut air, mut ground) = (0u32, 0u32);
            for &u in found.iter() {
                if self.player_is_enemy_of_unit(usize::from(p), u) {
                    air = air.wrapping_add(u32::from(self.units[u].strength.0));
                    ground = ground.wrapping_add(u32::from(self.units[u].strength.1));
                }
            }
            found.clear();
            self.query.give(found);
            let s = air.max(ground);
            if s < best_s || d.wrapping_add(0x280) < best_d {
                (best_d, best_s, best) = (d, s, i);
            }
        }
        best
    }
}

/// The approximate distance between two points.
fn distance(a: Point, b: Point) -> u32 {
    approximate_distance(
        i32::from(a.x) - i32::from(b.x),
        i32::from(a.y) - i32::from(b.y),
    ) as u32
}
