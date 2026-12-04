//! Expansion (`computer-ai-towns.md` 2.13): the `expand` opcode, the choice of a free resource
//! area and its reservation, the AI's region reachability flood (whose cache is synced state),
//! and the worker transfer that staffs a new town.

use super::{AiRegion, NONE, PLAYERS, REGION_SLOTS, flag};
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::unit::status;

const UNSET: u32 = 99_999_999;
/// `ai_choose_expansion_resource_area`'s category orders.
const ROWS: [&[usize]; 3] = [
    &[8, 0, 1, 3, 2, 5, 4, 6],
    &[0, 3, 5, 1, 2, 4, 7, 6],
    &[0, 1, 2, 3, 4, 5, 6, 7],
];

impl Game {
    /// `ai_script_try_expand(s, t, mode)`.
    pub(super) fn ai_script_try_expand(&mut self, s: u16, t: u16, mode: u8) {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let bw = rec.flags & super::scripts::flag::BWSCRIPT != 0;
        self.ai_try_expand_from(rec.player as usize, rec.town, t, mode, bw);
    }

    /// The tail `ai_script_try_expand` and `start_ai_expansion_script_for_town` share: a
    /// melee player holding 5000 minerals and 3000 gas does not expand; otherwise a script at
    /// `pos` (in the file `bw` names) is spawned for the area chosen from `town`'s.
    pub(super) fn ai_try_expand_from(&mut self, p: usize, town: u16, pos: u16, mode: u8, bw: bool) {
        let campaign = self.ai().players[p].flags & flag::CAMPAIGN != 0;
        if self.players.minerals[p] as i32 >= 5000
            && self.players.gas[p] as i32 >= 3000
            && !campaign
        {
            return;
        }
        if town == NONE {
            return;
        }
        let src = self.ai().towns.rec[usize::from(town)].resource_area;
        if src == 0 {
            return;
        }
        let area = self.ai_choose_expansion_area(p, src, mode);
        if area != 0 {
            self.spawn_ai_script_for_area(p as u32, bw, area, pos);
        }
    }

    fn area_center(&self, a: u8) -> Point {
        usize::from(a)
            .checked_sub(1)
            .and_then(|i| self.ai().resource_areas.areas.get(i))
            .map_or(Point::default(), |x| x.center)
    }

    /// `ai_choose_expansion_resource_area(p, src, mode)`: every free area is
    /// ranked in its category and in the catch-all one, by path distance where reachable (else,
    /// with a transport, straight distance); the first category of the row with a winner gives
    /// the area, which is reserved.
    fn ai_choose_expansion_area(&mut self, p: usize, src: u8, mode: u8) -> u8 {
        let mut path = [(UNSET, 0u8); 9];
        let mut fallback = [(UNSET, 0u8); 9];
        let done = |g: &Self, id: usize| g.players.completed.by_type[id][p] != 0;
        let transport = done(self, 0x45)
            || done(self, 0x0b)
            || (done(self, 0x2a) && self.players.upgrade_level(p as u8, 0x18) != 0);
        let count = self.ai().resource_areas.areas.len();
        for i in 0..count {
            let a = self.ai().resource_areas.areas[i];
            if a.occupied || a.reserved {
                continue;
            }
            let id = (i + 1) as u8;
            let (m, g) = (a.minerals, a.gas);
            let cat = if g > 1000 {
                Some(if m > 2000 {
                    0
                } else if m != 0 {
                    3
                } else {
                    5
                })
            } else if a.geysers != 0 {
                Some(if m > 2000 {
                    1
                } else if m != 0 {
                    4
                } else {
                    7
                })
            } else if m > 2000 {
                Some(2)
            } else if m != 0 {
                Some(6)
            } else {
                None
            };
            for c in std::iter::once(8).chain(cat) {
                self.consider_expansion_area(
                    p,
                    id,
                    src,
                    transport,
                    (&mut path[c], &mut fallback[c]),
                );
            }
        }
        let (m, g) = (self.players.minerals[p] as i32, self.players.gas[p] as i32);
        let d = if m <= g {
            g.wrapping_sub(m)
        } else {
            m.wrapping_sub(g)
        } as u32;
        let row = if mode == 1 {
            0
        } else if d > 500 && m > g {
            1
        } else {
            2
        };
        for &c in ROWS[row] {
            let area = if path[c].0 != UNSET {
                path[c].1
            } else if fallback[c].0 != UNSET {
                fallback[c].1
            } else {
                continue;
            };
            if area == 0 {
                return 0;
            }
            self.ai_mut().resource_areas.areas[usize::from(area) - 1].reserved = true;
            return area;
        }
        0
    }

    /// `consider_ai_expansion_resource_area`: ties go to the later area.
    fn consider_expansion_area(
        &mut self,
        p: usize,
        a: u8,
        src: u8,
        transport: bool,
        (path, fallback): (&mut (u32, u8), &mut (u32, u8)),
    ) {
        let (s, c) = (self.area_center(src), self.area_center(a));
        let (sr, cr) = (self.region_at_point(s), self.region_at_point(c));
        let mut use_path = self.ai_regions_are_reachable(p as u8, sr, cr);
        if !use_path {
            if !transport {
                return;
            }
        } else if sr != cr
            && self.same_region_group(sr, cr)
            && !self.route_is_safe(p as u8, sr, cr)
            && transport
        {
            use_path = false;
        }
        if use_path {
            let d = self.path_distance_tiles(s, c);
            if d <= path.0 {
                *path = (d, a);
            }
        } else {
            let d = approximate_distance(c.x as i32 - s.x as i32, c.y as i32 - s.y as i32) as u32;
            if d <= fallback.0 {
                *fallback = (d, a);
            }
        }
    }

    fn same_region_group(&self, a: u16, b: u16) -> bool {
        self.world.terrain().is_some_and(|t| {
            let r = t.regions().regions();
            r[usize::from(a)].group == r[usize::from(b)].group
        })
    }

    /// Whether the route between two regions' centers crosses only safe regions; a route of
    /// two regions or none counts as safe.
    fn route_is_safe(&mut self, p: u8, a: u16, b: u16) -> bool {
        let Some(terrain) = self.world.terrain_arc() else {
            return true;
        };
        let (ca, cb) = (self.region_center(a), self.region_center(b));
        let Some(searcher) = self.searcher.as_deref_mut() else {
            return true;
        };
        let Some(route) = searcher
            .regions
            .search_between(terrain.regions(), a, b, ca, cb)
        else {
            return true;
        };
        let ids = route.as_slice();
        ids.len() <= 2
            || ids[1..ids.len() - 1]
                .iter()
                .all(|&r| self.ai_region_is_safe(p, r))
    }

    /// `ai_regions_are_reachable(p, s, d)`: the player's flood from `s` over
    /// walkable neighbors, stopping at regions holding a target, kept for ten elapsed seconds
    /// per source region.
    pub(super) fn ai_regions_are_reachable(&mut self, p: u8, s: u16, d: u16) -> bool {
        if usize::from(p) >= PLAYERS || s == d {
            return true;
        }
        let Some(terrain) = self.world.terrain_arc() else {
            return false;
        };
        let regions = terrain.regions();
        let all = regions.regions();
        if all[usize::from(s)].group != all[usize::from(d)].group {
            return false;
        }
        let avail = regions.neighbors(s);
        let avail = &avail[..avail.len() - usize::from(regions.ignored_neighbors(s))];
        if avail.contains(&d) {
            return true;
        }
        let t = self.ai().region(p, s).air_target;
        if t.is_some() && self.air_weapon_of(t) != 0x82 {
            return true;
        }
        let now = self.triggers.elapsed_seconds;
        let i = usize::from(p);
        let base = i * REGION_SLOTS as usize;
        let ai = self.ai.as_deref_mut().expect("AI state");
        if now >= ai.reachability_ticks[i].wrapping_add(10)
            || ai.reachability_sources[i] != u32::from(s)
        {
            ai.reachability_ticks[i] = now;
            ai.reachability_sources[i] = u32::from(s);
            let n = usize::from(ai.region_count);
            let targets = &ai.regions[i * n..(i + 1) * n];
            let state = &mut ai.reachability[base..base + REGION_SLOTS as usize];
            reachability_flood(|r| regions.ground_neighbors(r), targets, state, s);
        }
        self.ai().reachability[base + usize::from(d)] == 2
    }
}

/// The flood behind `ai_regions_are_reachable`: `state` (one player's slots) is cleared, the
/// source marked 1, then every region marked 1 is expanded to 2, marking each unmarked ground
/// neighbor 2 if it holds a target (the flood stops there) and 1 otherwise. Only regions
/// `1..region count` are expanded; a 1 elsewhere stays 1.
///
/// The game rescans the slots in order until a pass marks nothing; a worklist reaches the same
/// array, since a slot's final value depends only on whether some path of expandable,
/// targetless regions leads to it (and on its own target, which the flood does not change),
/// not on the order regions are expanded in. Each region joins the worklist once at most, and
/// the regions number fewer than `REGION_SLOTS` (`merge_small`).
pub(super) fn reachability_flood<'a>(
    ground_neighbors: impl Fn(u16) -> &'a [u16],
    targets: &[AiRegion],
    state: &mut [u8],
    s: u16,
) {
    let count = targets.len();
    let expandable = |r: u16| (1..count).contains(&usize::from(r));
    state.fill(0);
    state[usize::from(s)] = 1;
    let mut queue = [0u16; REGION_SLOTS as usize];
    let mut len = 0;
    if expandable(s) {
        queue[0] = s;
        len = 1;
    }
    let mut next = 0;
    while next < len {
        let r = queue[next];
        next += 1;
        state[usize::from(r)] = 2;
        for &n in ground_neighbors(r) {
            let k = &mut state[usize::from(n)];
            if *k != 0 {
                continue;
            }
            if targets[usize::from(n)].has_target() {
                *k = 2;
            } else {
                *k = 1;
                if expandable(n) {
                    queue[len] = n;
                    len += 1;
                }
            }
        }
    }
}

impl Game {
    /// The air weapon a unit fires with (its turret's, if any).
    fn air_weapon_of(&self, u: Slot) -> u8 {
        let w = self.weapon_holder(u);
        broodling_rules::generated::units::AIR_WEAPON[self.units[w].unit_id.index()]
    }

    /// `spawn_ai_script_for_resource_area(s, a, t)`: a script at `t` for the
    /// area's center, carrying the area in its flags; the area's region is activated and its
    /// chokes marked.
    pub(super) fn spawn_ai_script_for_area(&mut self, player: u32, bw: bool, area: u8, t: u16) {
        let c = self.area_center(area);
        let (x, y) = (i32::from(c.x), i32::from(c.y));
        let Some(n) = self.scripts.pool.alloc_front(&mut self.scripts.head) else {
            return;
        };
        let new = &mut self.scripts.pool.rec[usize::from(n)];
        new.flags = (new.flags & 6) | u32::from(bw) | (u32::from(area) << 3);
        new.wait = 0;
        new.pos = u32::from(t);
        new.player = player;
        new.area = [x - 1, y - 1, x + 1, y + 1];
        new.center = (x, y);
        new.town = NONE;
        let p = player as u8;
        let r = self.region_at_point(c);
        self.activate_ai_region_for_player(p, r, false);
        if self.ai().players[usize::from(p)].flags & flag::CAMPAIGN == 0 {
            self.initialize_ai_town_choke_regions(p, c.x, c.y);
        }
    }

    /// `ai_town_transfer_workers(town, n)`: workers move to the town from the
    /// player's older towns that have more than one and spare ones (or from any when the town
    /// has none), oldest town first, each donor's workers in list order.
    pub(super) fn ai_town_transfer_workers(&mut self, t: u16, n: u32) {
        let town = self.ai().towns.rec[usize::from(t)];
        if town.in_battle != 0 {
            return;
        }
        let mut n = n;
        if town.worker_count != 0 {
            n = n.min(u32::from(
                town.worker_limit.saturating_sub(town.worker_count),
            ));
        }
        let p = usize::from(town.player);
        let mut donors = [NONE; super::TOWNS];
        let mut k = 0;
        {
            let ai = self.ai();
            for d in ai.towns.iter(ai.town_lists[p]) {
                donors[k] = d;
                k += 1;
            }
        }
        for &d in donors[..k].iter().rev() {
            if n == 0 {
                break;
            }
            let donor = self.ai().towns.rec[usize::from(d)];
            // The town's own count is read afresh for each donor.
            let empty = self.ai().towns.rec[usize::from(t)].worker_count == 0;
            if d == t
                || donor.worker_count <= 1
                || donor.main_building.is_none()
                || !self.is_active_town_hall(donor.main_building)
                || !(empty || donor.worker_count > donor.worker_limit)
            {
                continue;
            }
            let mut w = donor.workers;
            while w != NONE && n != 0 {
                let next = self.ai().workers.next[usize::from(w)];
                let u = self.ai().workers.rec[usize::from(w)].parent;
                let r = &self.units[u];
                let busy = matches!(
                    r.order.0,
                    0x19 | 0x1a | 0x1e | 0x1f | 0x21 | 0x46 | 0x53 | 0x57 | 0x58
                );
                if r.status_flags & status::COMPLETED != 0 && !busy {
                    self.ai_remove_unit_town(u);
                    self.add_town_unit_ai(t, u);
                    n -= 1;
                }
                w = next;
            }
        }
    }
}
