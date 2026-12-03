//! A prepared attack's regions (`computer-ai-attacks.md` 3, 4): the staging region gathers its
//! force (state 8), sends it to the target (state 1) or retargets it (state 9), and a
//! defending or attacking region (1, 2) follows the nearest enemy until none is left.

use super::military::noncombat_caster;
use super::{Context, NONE, UnitAi};
use crate::game::Game;
use crate::geom::approximate_distance;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// The force list's "nothing to train" id, and the mark of an entry a unit fulfilled.
const NO_UNIT: u16 = 0xe4;
const FULFILLED: u16 = 0xe5;
const SIEGE_MODE: u16 = 0x1e;
const TANK_MODE: u16 = 5;
/// Eggs, Cocoons and Lurker Eggs stand for the unit they hatch.
const EGGS: [u16; 3] = [0x24, 0x3b, 0x61];
/// The neutral structures an attack never targets (0xC2 to 0xC7).
const IGNORED: std::ops::RangeInclusive<u16> = 0xc2..=0xc7;
/// The static defences an air force leaves alone: Missile Turret, Bunker, Spore Colony,
/// Photon Cannon.
const AIR_DEFENCES: [u16; 4] = [0x7c, 0x7d, 0x90, 0xa2];
const SHUTTLE: usize = 0x45;
const DROPSHIP: usize = 0x0b;
const OVERLORD: usize = 0x2a;
const VENTRAL_SACS: u8 = 0x18;
const FAR: u32 = 0x98_967f;
const NO_WEAPON: u8 = 0x82;

impl Game {
    /// States 8 and 9 (`step_ai_attack_region`).
    pub(super) fn step_ai_attack_region(&mut self, p: u8, r: u16) {
        self.ai_region_update_strength(p, r);
        self.ai_region_update_target(p, r);
        if self.ai().region(p, r).flags & super::regions::rflag::UNSAFE != 0
            && self.ai_region_abandon_if_overwhelmed(p, r)
        {
            return;
        }
        let (_, _, ground) = self.ai_region_weapons(p, r);
        if (ground && !self.walkable_region(r)) || self.ai_region_cannot_reach_itself(p, r) {
            // Built, without a witness.
            self.ai_unbuilt("an AI attack region retargeting");
            self.change_ai_region_state(p, r, 0);
            let t = self.ai_region_pick_attack_target(p, r);
            if t.is_none() {
                self.move_region_military((p, r), |g, u| Some((p, g.unit_region(u))));
            } else {
                let to = self.unit_region(t);
                self.change_ai_region_state(p, to, 9);
                self.ai_region_hand_over(p, r, to);
            }
            return;
        }
        if !self.ai_attack_timeout_elapsed(p) {
            let mut missing = [0u16; 64];
            let n = self.collect_missing_attack_force(p, r, true, &mut missing);
            if missing[..n].iter().any(|&id| id < NO_UNIT) {
                return;
            }
            if self.ai_attack_force_straggling(p) {
                return;
            }
        }
        let target = self.ai().region(p, r).target_region;
        if target != 0 {
            self.change_ai_region_state(p, target, 1);
            self.ai_region_hand_over(p, r, target);
        }
        self.change_ai_region_state(p, r, 0);
    }

    /// Whether some unit of the player in a state-8 or 9 region stands outside its region,
    /// fighting nothing: the force waits for it.
    fn ai_attack_force_straggling(&self, p: u8) -> bool {
        self.units.player_units(p).any(|u| {
            let UnitAi::Military(m) = self.unit_ai(u) else {
                return false;
            };
            if self.removed_or_dying(u) {
                return false;
            }
            let (rp, rr) = self.ai().military.rec[usize::from(m)].region;
            let reg = self.ai().region(rp, rr);
            let x = &self.units[u];
            let t = x.order_target.unit;
            matches!(reg.state, 8 | 9)
                && (t.is_none() || !self.units_are_enemies(u, t))
                && x.previous_attacker.is_none()
                && self.unit_region(u) != reg.id
        })
    }

    /// States 1 and 2 of `ai_step_region`: the region follows its force's next target.
    pub(super) fn ai_region_step_defending(&mut self, p: u8, r: u16) {
        self.ai_region_update_target(p, r);
        let reg = *self.ai().region(p, r);
        if reg.military == NONE {
            return self.change_ai_region_state(p, r, 0);
        }
        if reg.state == 1 && reg.ground_unit_count >= 20 {
            return self.change_ai_region_state(p, r, 2);
        }
        if reg.slowest_military.is_none() {
            self.ai_region_update_slowest_military(p, r);
        }
        if self.ai().region(p, r).has_target() && !self.ai_region_cannot_reach_itself(p, r) {
            return;
        }
        let t = self.ai_region_pick_attack_target(p, r);
        if t.is_some() {
            let to = self.unit_region(t);
            let state = self.ai().region(p, r).state;
            self.change_ai_region_state(p, to, state);
            self.ai_region_hand_over(p, r, to);
        }
        self.change_ai_region_state(p, r, 0);
    }

    /// The region's detector, unless `to` has one, and its military but for noncombat casters
    /// and (without flag 0x20) units in a bunker, go to region `to`.
    fn ai_region_hand_over(&mut self, p: u8, r: u16, to: u16) {
        if self.ai().region(p, to).detector.is_none() {
            let d = self.ai().region(p, r).detector;
            self.ai_mut().region_mut(p, to).detector = d;
            self.ai_mut().region_mut(p, r).detector = Slot::NONE;
        }
        self.move_region_military((p, r), |g, u| {
            let x = &g.units[u];
            let stays = noncombat_caster(x.unit_id.0)
                || (x.status_flags & status::IN_BUNKER != 0 && !g.campaign(x.player));
            (!stays).then_some((p, to))
        });
    }

    /// The region's force: (no ground weapon, no air weapon, any ground unit).
    fn ai_region_weapons(&self, p: u8, r: u16) -> (bool, bool, bool) {
        let ai = self.ai();
        let (mut no_ground, mut no_air, mut ground) = (true, true, false);
        for m in ai.military.iter(ai.region(p, r).military) {
            let u = ai.military.rec[usize::from(m)].parent;
            no_ground &= self.ground_weapon(u) == NO_WEAPON;
            no_air &= self.ai_air_weapon(u) == NO_WEAPON;
            ground |= !self.unit_is_air(u);
        }
        (no_ground, no_air, ground)
    }

    /// `unit_air_weapon_id`: the type's, else its subunit's.
    fn ai_air_weapon(&self, u: Slot) -> u8 {
        let w = units::AIR_WEAPON[self.units[u].unit_id.index()];
        let sub = self.units[u].subunit;
        if w == NO_WEAPON && sub.is_some() {
            units::AIR_WEAPON[self.units[sub].unit_id.index()]
        } else {
            w
        }
    }

    /// `ai_update_region_threat_profile(R, R)` as the region steps call it, with
    /// the region as both arguments: a force with ground units, a player without transports
    /// and a first unit that cannot path to the region's own centre.
    fn ai_region_cannot_reach_itself(&mut self, p: u8, r: u16) -> bool {
        let head = self.ai().region(p, r).military;
        if head == NONE || !self.ai_region_weapons(p, r).2 || self.ai_player_has_transport(p) {
            return false;
        }
        let first = self.ai().military.rec[usize::from(head)].parent;
        let c = self.region_centre(r);
        !self.unit_can_path_to(first, c)
    }

    /// `ai_player_has_transport(p)`: a completed Shuttle or Dropship, or an
    /// Overlord with Ventral Sacs.
    fn ai_player_has_transport(&self, p: u8) -> bool {
        let c = |id: usize| self.players.completed.by_type[id][usize::from(p)] != 0;
        c(SHUTTLE)
            || c(DROPSHIP)
            || (self.players.upgrade_level(p, VENTRAL_SACS) != 0 && c(OVERLORD))
    }

    /// `ai_region_pick_attack_target(R)`: over the active units, the enemy
    /// building, else unit, nearest the region's centre that stands in a region of the player
    /// in state 0, that the force can reach and hit; else the last enemy standing in any other
    /// state's region, or the first in a state-0 one, if the force can reach it.
    fn ai_region_pick_attack_target(&mut self, p: u8, r: u16) -> Slot {
        let head = self.ai().region(p, r).military;
        if head == NONE {
            return Slot::NONE;
        }
        let (no_ground, no_air, ground) = self.ai_region_weapons(p, r);
        let first = self.ai().military.rec[usize::from(head)].parent;
        let c = self.region_centre(r);
        let mut fallback = Slot::NONE;
        let (mut building, mut unit) = ((FAR, Slot::NONE), (FAR, Slot::NONE));
        let mut u = self.units.active.head();
        while let Some(x) = u.get() {
            u = crate::list::next_of(&self.units.links, x);
            if self.removed_or_dying(x) || !self.player_is_enemy_of_unit(usize::from(p), x) {
                continue;
            }
            let at = self.unit_region(x);
            if self.ai().region(p, at).state != 0 {
                fallback = x;
                continue;
            }
            let id = self.units[x].unit_id.0;
            if IGNORED.contains(&id) {
                continue;
            }
            if fallback.is_none() {
                fallback = x;
            }
            let pos = self.units[x].flingy.position;
            if ground {
                if !self.walkable_region(at)
                    || (!self.ai_player_has_transport(p) && !self.unit_can_path_to(first, pos))
                {
                    continue;
                }
            } else if AIR_DEFENCES.contains(&id) {
                continue;
            }
            if if self.unit_is_air(x) {
                no_air
            } else {
                no_ground
            } {
                continue;
            }
            let d = approximate_distance(
                i32::from(c.x) - i32::from(pos.x),
                i32::from(c.y) - i32::from(pos.y),
            ) as u32;
            let best = if self.units[x].status_flags & status::GROUNDED_BUILDING != 0 {
                &mut building
            } else {
                &mut unit
            };
            if d < best.0 {
                *best = (d, x);
            }
        }
        if building.1.is_some() {
            return building.1;
        }
        if unit.1.is_some() {
            return unit.1;
        }
        if !ground || fallback.is_none() {
            return fallback;
        }
        if !self.walkable_region(self.unit_region(fallback)) {
            return Slot::NONE;
        }
        let pos = self.units[fallback].flingy.position;
        if self.ai_player_has_transport(p) || self.unit_can_path_to(first, pos) {
            fallback
        } else {
            Slot::NONE
        }
    }

    /// `ai_attack_region_timeout_elapsed(p)`: two minutes (three for a campaign
    /// AI) since the attack time, which then clears.
    fn ai_attack_timeout_elapsed(&mut self, p: u8) -> bool {
        let t = self.ai().players[usize::from(p)].last_attack_second;
        if t == 0 {
            return false;
        }
        let limit = if self.campaign(p) { 180 } else { 120 };
        let elapsed = self.triggers.elapsed_seconds.wrapping_sub(t) >= limit;
        if elapsed {
            self.ai_mut().players[usize::from(p)].last_attack_second = 0;
        }
        elapsed
    }

    /// `collect_missing_ai_attack_force_units(R, out, skip_unfinished)`: the force
    /// list's ids, each struck (to 0xE4) by one completed unit of the type (Siege Mode as Tank
    /// Mode) that already has military AI in `r`, unless units.dat AI flag 1 is set. Without
    /// `skip_unfinished`, an unfinished unit (an egg as what it hatches, twice for a pair)
    /// strikes too. Striking the last entry shortens the list.
    fn collect_missing_attack_force(
        &self,
        p: u8,
        r: u16,
        skip_unfinished: bool,
        out: &mut [u16; 64],
    ) -> usize {
        let mut n = 0;
        for &v in self.ai().players[usize::from(p)].attack_force.iter() {
            if v == 0 {
                break;
            }
            out[n] = v - 1;
            n += 1;
        }
        for u in self.units.player_units(p) {
            let x = &self.units[u];
            if self.removed_or_dying(u) || crate::collision::is_subunit_type(x.unit_id) {
                continue;
            }
            let mut id = if x.unit_id.0 == SIEGE_MODE {
                TANK_MODE
            } else {
                x.unit_id.0
            };
            let mut times = 1;
            let finished =
                x.status_flags & status::COMPLETED != 0 && !matches!(x.order.0, 0x6a | 0x96);
            if !finished {
                if skip_unfinished {
                    continue;
                }
                if EGGS.contains(&id) {
                    id = x.build_queue[usize::from(x.current_build_slot) % 5];
                    if units::SPECIAL_ABILITY_FLAGS[usize::from(id).min(227)]
                        & special_ability::TWO_UNITS_IN_ONE_EGG
                        != 0
                    {
                        times = 2;
                    }
                }
            }
            if units::AI_INTERNAL[usize::from(id).min(227)] & 1 != 0 {
                continue;
            }
            if finished {
                let UnitAi::Military(m) = x.held.ai else {
                    continue;
                };
                if self.ai().military.rec[usize::from(m)].region != (p, r) {
                    continue;
                }
            }
            for _ in 0..times {
                if let Some(i) = out[..n].iter().position(|&v| v == id) {
                    out[i] = NO_UNIT;
                    if i + 1 == n {
                        n -= 1;
                    }
                }
            }
        }
        n
    }

    /// `ai_train_military`'s state-8 branch: each missing unit of the force is taken from
    /// elsewhere (priority 0xA0 while a melee AI's guard requests may run, else 0x3C) or
    /// requested at priority 0x3C, bypassing the strength comparison.
    pub(super) fn ai_attack_force_training(&mut self, p: usize, r: u16) {
        let pl = p as u8;
        let campaign = self.campaign(pl);
        let mut missing = [0u16; 64];
        let n = self.collect_missing_attack_force(pl, r, !campaign, &mut missing);
        let stamp = self.ai().players[p].request_stamp_second;
        let guards_due = stamp == 0 || self.triggers.elapsed_seconds.wrapping_sub(stamp) >= 30;
        let priority = if !campaign && guards_due { 0xa0 } else { 0x3c };
        for &id in &missing[..n] {
            if id >= NO_UNIT {
                continue;
            }
            if !self.ai_add_military_to_region(pl, r, id, priority) {
                self.ai_request_unit(p, Context::Region(pl, r), id, 0x3c, true, true);
            }
        }
    }

    /// `mark_ai_attack_force_unit_fulfilled(p, id)`: the first of the first 63
    /// force entries for the type (Siege Mode as Tank Mode) becomes 0xE5.
    pub(super) fn mark_ai_attack_force_unit_fulfilled(&mut self, p: u8, id: u16) {
        let id = if id == SIEGE_MODE { TANK_MODE } else { id };
        let force = &mut self.ai_mut().players[usize::from(p)].attack_force;
        if let Some(v) = force[..63].iter_mut().find(|v| **v == id + 1) {
            *v = FULFILLED;
        }
    }

    /// `ai_player_has_attack_region(p)`, `wait_finishattack`'s test: a region in
    /// state 1, 2, 8 or 9.
    pub(super) fn ai_player_has_attack_region(&self, p: u8) -> bool {
        (1..self.ai().region_count).any(|r| matches!(self.ai().region(p, r).state, 1 | 2 | 8 | 9))
    }
}
