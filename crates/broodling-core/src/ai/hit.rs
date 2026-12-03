//! A computer's unit under attack (`computer-ai-military.md` 7): `ai_unit_was_hit`, its group
//! reaction and region bookkeeping, the flight from a threat, and the search a disabled unit
//! makes for the units with AI that could punish it.

use super::{PLAYERS, UnitAi};
use crate::finder::Origin;
use crate::finder::Rect;
use crate::flingy::Target;
use crate::game::{Game, Inexact};
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::unit::status;
use crate::unit::strength::{current_health, max_health, strength_wide};
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

const MARINE: u16 = 0x00;
const ZERGLING: u16 = 0x25;
const MEDIC: u16 = 0x22;
const LARVA: u16 = 0x23;
const OVERLORD: u16 = 0x2a;
const LURKER: u16 = 0x67;
const ARBITER: u16 = 0x47;
const CARRIER: u16 = 0x48;
const BUNKER: u16 = 0x7d;
const MOVE: OrderId = OrderId(0x06);
const BURROWING: OrderId = OrderId(0x74);
const UNBURROWING: u8 = 0x76;
const UNLOAD: u8 = 0x6f;
const AI_PATROL: u8 = 0x9f;
const COMPUTER_RETURN: OrderId = OrderId(0xa3);
/// The spell orders a unit hit without reacting keeps casting.
const SPELLS: [u8; 10] = [0x71, 0x73, 0x77, 0x79, 0x7a, 0x8e, 0x8f, 0x90, 0x92, 0x93];
/// The disruption web's status bit (`orders.md` 1.5).
const UNDER_WEB: u32 = 0x8000;

impl Game {
    /// `ai_unit_was_hit(victim, attacker, react, skip_group)`: a computer's unit
    /// hit (or, without `react`, threatened) by `a`. No draw of its own.
    pub(crate) fn ai_unit_was_hit(&mut self, v: Slot, a: Slot, react: bool, skip: bool) {
        let p = self.units[v].player;
        if usize::from(p) >= PLAYERS || !self.is_computer(p) || self.ai.is_none() {
            return;
        }
        if self.unit_is_building(v) && self.unit_ai(v) != UnitAi::None {
            let now = self.triggers.elapsed_seconds;
            self.ai_mut().players[usize::from(p)].request_stamp_second = now;
            self.mark_ai_town_under_attack(v);
            if react
                && a.is_some()
                && !self.unit_is_worker(a)
                && !self.removed_or_dying(v)
                && self.units[v].status_flags & status::COMPLETED == 0
            {
                let u = &self.units[v];
                if (current_health(u) as i32) < (max_health(self, u) as i32) / 4 {
                    self.cancel_unit(v);
                    return;
                }
            }
        }
        let mut t = self.ai_normalize_attack_target(v, a);
        if t.is_none() {
            return;
        }
        if self.units[t].status_flags & status::IN_BUNKER != 0 {
            t = self.units[t].connected;
            if t.is_none() {
                return;
            }
        }
        let f = self.units[t].status_flags;
        if f & status::PASSIVELY_CLOAKED != 0 && f & status::BURROWED == 0 {
            match self.nearest_enemy_arbiter(v) {
                Some(x) => t = x,
                None => return,
            }
        }
        if react {
            self.ai_hit_reflexes(v);
        }
        let (active, campaign_transport) = match self.ai_hit_classify(v, react) {
            Some(x) => x,
            None => return,
        };
        let r1 = self.unit_region(v);
        if !campaign_transport {
            if !skip {
                self.ai_group_reaction(v, t, active);
            }
            if !active {
                self.ai_hit_regions(v, t, r1, skip);
            }
        }
        self.ai_mut().region_mut(p, r1).flags |= super::regions::rflag::UNSAFE;
        self.ai_hit_unit_reaction(v, t, react);
    }

    /// `mark_ai_town_under_attack_for_unit`: the building's town is in battle.
    fn mark_ai_town_under_attack(&mut self, v: Slot) {
        let town = match self.unit_ai(v) {
            UnitAi::Building(b) => self.ai().buildings.rec[usize::from(b)].town,
            UnitAi::Worker(w) => self.ai().workers.rec[usize::from(w)].town,
            _ => {
                // The game has no defined result here.
                let why = "a computer building with guard or military AI hit";
                return self.mark_inexact(Inexact::NonStock(why));
            }
        };
        if town != super::NONE {
            self.ai_mut().towns.rec[usize::from(town)].in_battle = 1;
        }
    }

    /// `find_nearest_enemy_unit_of_type(v, Arbiter)`: the whole map's nearest
    /// enemy Arbiter to the victim, by the finder's point search.
    fn nearest_enemy_arbiter(&self, v: Slot) -> Option<Slot> {
        let (w, h) = self.map_size_i32();
        let at = self.unit_pos(v);
        let origin = Origin {
            x: at.x,
            y: at.y,
            unit: None,
        };
        let pos = |u: Slot| {
            let q = self.unit_pos(u);
            (q.x, q.y)
        };
        let area = Rect::new(0, 0, w as i16, h as i16);
        self.finder.nearest(origin, area, pos, |c| {
            self.units[c].unit_id.0 == ARBITER && self.units_are_enemies(v, c)
        })
    }

    /// The reflexes of a hit: cloak if the tech allows, a Lurker burrows.
    fn ai_hit_reflexes(&mut self, v: Slot) {
        self.ai_try_cloak(v);
        let u = &self.units[v];
        if u.unit_id.0 == LURKER && u.status_flags & status::BURROWED == 0 && u.order != BURROWING {
            self.issue_immediate_order_without_target(v, BURROWING);
        }
    }

    /// A unit not cloaked whose cloaking tech its player may use starts cloaking: a hit's
    /// reflex, and `ai_try_cloak_for_nuclear_strike` from Nuke Ground.
    pub(crate) fn ai_try_cloak(&mut self, v: Slot) {
        if self.units[v].status_flags & status::REQUIRES_DETECTOR != 0 {
            return;
        }
        let tech = self.cloaking_tech_of(v);
        let p = self.units[v].player;
        if tech != 0x2c && self.check_tech_use_requirements(tech, p, v) {
            self.start_cloaking(v);
        }
    }

    /// Whether a military record's region is defending or attacking (state 1, 2, 8 or 9).
    fn ai_in_active_region(&self, u: Slot) -> bool {
        let UnitAi::Military(m) = self.unit_ai(u) else {
            return false;
        };
        let (p, r) = self.ai().military.rec[usize::from(m)].region;
        matches!(self.ai().region(p, r).state, 1 | 2 | 8 | 9)
    }

    /// The victim's AI: a military record's defending region comes under fire (1 to 2); a
    /// transport hit unloads, or goes home or to a town region. `None` when the function ends
    /// here; else whether the record's region is active and whether a campaign transport stays.
    fn ai_hit_classify(&mut self, v: Slot, react: bool) -> Option<(bool, bool)> {
        let ai = self.unit_ai(v);
        if ai == UnitAi::None {
            return Some((false, false));
        }
        let mut active = false;
        if let UnitAi::Military(m) = ai {
            let rec = self.ai().military.rec[usize::from(m)];
            let (p, r) = rec.region;
            if self.ai().region(p, r).state == 1 && rec.parent == v && !self.unit_is_building(v) {
                self.change_ai_region_state(p, r, 2);
            }
            active = self.ai_in_active_region(v);
        }
        if !react
            || !self.can_transport_units(v)
            || self.units[v].status_flags & status::CAN_MOVE == 0
        {
            return Some((active, false));
        }
        if self.has_passengers(v) {
            if self.units[v].order.0 != UNLOAD {
                self.issue_immediate_order_without_target(v, OrderId(UNLOAD));
            }
            return None;
        }
        if !self.ai_return_home(v) && self.ai_try_retreat_to_nearest_town_region(v) {
            return None;
        }
        Some((active, self.campaign(self.units[v].player)))
    }

    /// `ai_try_return_home(unit, 0)`: a guard away from home goes back there
    /// (Computer Return).
    pub(crate) fn ai_return_home(&mut self, u: Slot) -> bool {
        if !self.ai_try_return_home(u) {
            return false;
        }
        let UnitAi::Guard(g) = self.unit_ai(u) else {
            return false;
        };
        let home = self.ai().guards.rec[usize::from(g)].home;
        let target = Target {
            pos: home,
            unit: Slot::NONE,
        };
        self.issue_immediate_order(u, COMPUTER_RETURN, target, crate::orders::NO_FOW);
        true
    }

    /// The region writes of a victim outside an active region: its own region on alert, the
    /// threat's region watched after the first minute, the threat's region recounted and its
    /// needs copied up.
    fn ai_hit_regions(&mut self, v: Slot, t: Slot, r1: u16, skip: bool) {
        let p = self.units[v].player;
        let reacts = match self.unit_ai(v) {
            UnitAi::None => false,
            UnitAi::Military(_) => !self.ai_in_active_region(v),
            UnitAi::Guard(_) => !self.campaign(p),
            _ => true,
        };
        let r2 = self.unit_region(t);
        if reacts {
            let mut s = self.ai().region(p, r1).state;
            if matches!(s, 4 | 5) {
                self.change_ai_region_state(p, r1, 6);
                s = self.ai().region(p, r1).state;
            }
            if s != 0 && self.ai().region(p, r2).state == 0 && self.triggers.elapsed_seconds > 60 {
                self.change_ai_region_state(p, r2, 5);
            }
        }
        if skip {
            return;
        }
        let air = self.ai_scan_region_enemy_strength(p, r2, true) as u16;
        self.ai_mut().region_mut(p, r2).enemy_air_strength = air;
        let ground = self.ai_scan_region_enemy_strength(p, r2, false) as u16;
        let ai = self.ai_mut();
        ai.region_mut(p, r2).enemy_ground_strength = ground;
        let src = *ai.region(p, r2);
        let dst = ai.region_mut(p, r1);
        dst.needed_air_strength = dst.needed_air_strength.max(src.needed_air_strength);
        dst.needed_ground_strength = dst.needed_ground_strength.max(src.needed_ground_strength);
    }

    /// `ai_scan_region_enemy_strength(p, region, air)`: over the units standing in
    /// the region on the given layer that are the player's enemies, the sum of the larger of
    /// each one's air and ground strength.
    fn ai_scan_region_enemy_strength(&mut self, p: u8, r: u16, air: bool) -> u32 {
        let Some(t) = self.world.terrain() else {
            return 0;
        };
        let a = t.regions().regions()[usize::from(r)].area;
        let mut found = self.query.take();
        self.finder
            .border_query(Rect::new(a.left, a.top, a.right, a.bottom), &mut found);
        let mut sum = 0u32;
        for &u in found.iter() {
            if self.unit_region(u) != r
                || self.unit_is_air(u) != air
                || !self.player_is_enemy_of_unit(usize::from(p), u)
            {
                continue;
            }
            let used = if self.units[u].unit_id.0 == BUNKER {
                self.transport_used_space(u)
            } else {
                0
            };
            let x = &self.units[u];
            let s = strength_wide(self, x, 0, used).max(strength_wide(self, x, 1, used));
            sum = sum.wrapping_add(s);
        }
        found.clear();
        self.query.give(found);
        sum
    }

    /// `build_unit_proximity_search_rect(v, t, active)`: the victim's own units
    /// near it that could fight or are threatened by `t` react too, without the group step. A
    /// military unit of an active region reacts twice, as read.
    fn ai_group_reaction(&mut self, v: Slot, t: Slot, active: bool) {
        let p = self.units[v].player;
        let half: i16 = match (self.unit_is_building(v), self.campaign(p)) {
            (true, true) => 0x120,
            (true, false) => 0x240,
            (false, true) => 0x60,
            (false, false) => 0x120,
        };
        let at = self.unit_pos(v);
        let rect = Rect::new(
            at.x.wrapping_sub(half),
            at.y.wrapping_sub(half),
            at.x.wrapping_add(half),
            at.y.wrapping_add(half),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let worker_threat = self.unit_is_worker(t);
        for &i in found.iter() {
            if i == v || self.units[i].player != p {
                continue;
            }
            // The defence lists are never empty (`ai_defenseuse_lists_are_empty` tests their
            // addresses), so a worker joins only against a worker.
            if self.unit_is_worker(i) && !worker_threat {
                continue;
            }
            if self.units[i].unit_id.0 == ARBITER {
                continue;
            }
            if !self.can_attack_unit(i, t, true)
                && (!self.can_attack_unit(t, i, true)
                    || self.units[i].status_flags & status::BURROWED != 0)
            {
                continue;
            }
            if active {
                if !self.ai_in_active_region(i) {
                    continue;
                }
                self.ai_unit_was_hit(i, t, false, true);
            }
            if let UnitAi::Guard(g) = self.unit_ai(i)
                && !self.ai_guard_in_reach(i, g, t)
            {
                continue;
            }
            self.ai_unit_was_hit(i, t, false, true);
        }
        found.clear();
        self.query.give(found);
    }

    /// The group reaction's guard test: the threat within the guard's weapon range (its own
    /// layer's weapon, as read) plus 0xC0 of its home.
    fn ai_guard_in_reach(&self, i: Slot, g: u16, t: Slot) -> bool {
        let home = self.ai().guards.rec[usize::from(g)].home;
        let tp = self.units[t].flingy.position;
        let d = approximate_distance(
            i32::from(tp.x) - i32::from(home.x),
            i32::from(tp.y) - i32::from(home.y),
        ) as u32;
        let w = self.weapon_holder(i);
        let weapon = if self.unit_is_air(i) {
            units::AIR_WEAPON[self.units[w].unit_id.index()]
        } else {
            self.ground_weapon(w)
        };
        weapon != 0x82 && d <= self.attack_range(w, weapon).wrapping_add(0xc0)
    }

    /// The tail of `ai_unit_was_hit`: what the victim itself does.
    fn ai_hit_unit_reaction(&mut self, v: Slot, t: Slot, react: bool) {
        let u = &self.units[v];
        if u.status_flags & status::COMPLETED == 0 {
            return;
        }
        let o = u.order.0;
        let id = u.unit_id.0;
        if matches!(o, 0x6a | 0x96 | 0x21)
            || (!react && SPELLS.contains(&o))
            || (id == MARINE && o == 0x5c)
        {
            return;
        }
        let unint = u.status_flags & (status::ORDER_NOT_INTERRUPTIBLE | status::NO_BREAK) != 0;
        if !unint && self.ai_spell_cast(v, react) {
            return;
        }
        if o == 0x42 || o == MOVE.0 {
            return;
        }
        if react && self.ai_hit_flight(v, t, o, unint) {
            return;
        }
        if self.units[v].order_target.unit == t {
            return;
        }
        if self.unit_is_worker(v) && !self.unit_is_worker(t) && self.units[t].unit_id.0 != ZERGLING
        {
            if react {
                self.ai_try_flee_from_unit(v, t);
            }
            return;
        }
        let p = self.units[v].player;
        if react && self.unit_ai(v) != UnitAi::None && self.invisible_to(t, p) {
            self.ai_request_detection(v, t);
        }
        if unint {
            return;
        }
        if self.can_attack_unit(v, t, true) {
            self.units[v].previous_attacker = t;
            let sub = self.units[v].subunit;
            if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
                self.units[sub].previous_attacker = t;
            }
            self.ai_update_attack_target(v, true);
            return;
        }
        if self.unit_ai(v) == UnitAi::None {
            return;
        }
        if o == AI_PATROL {
            let q = self.flee_point(t, v);
            if q != self.units[v].flingy.position {
                self.issue_move(v, q);
                return;
            }
        }
        if react && id != MEDIC {
            let ot = self.units[v].order_target.unit;
            if ot.is_none() || !self.can_attack_unit(ot, ot, true) {
                self.ai_try_flee_from_unit(v, t);
            }
        }
    }

    /// The reacting victim's retreats and flights: a Carrier short of Interceptors, a damaged
    /// Wraith, Mutalisk, Arbiter, Battlecruiser, Scout or Carrier hit by something immobile, an
    /// unburrowed Lurker, or a unit that cannot path to the threat. True ends the reaction.
    fn ai_hit_flight(&mut self, v: Slot, t: Slot, o: u8, unint: bool) -> bool {
        let id = self.units[v].unit_id.0;
        if id == CARRIER
            && self.hangar_child_count(v) <= 2
            && self.ai_try_retreat_to_nearest_town_region(v)
        {
            return true;
        }
        let mobile = self.units[t].status_flags & status::CAN_MOVE != 0;
        if !mobile && !self.campaign(self.units[v].player) {
            let u = &self.units[v];
            let (cur, max) = (current_health(u) as i32, max_health(self, u) as i32);
            if cur <= max.wrapping_mul(3) / 4
                && matches!(id, 0x08 | 0x2b | 0x47)
                && self.ai_try_retreat_to_nearest_town_region(v)
            {
                return true;
            }
            if cur <= max.wrapping_mul(2) / 3
                && matches!(id, 0x0c | 0x46 | 0x48)
                && self.ai_try_retreat_to_nearest_town_region(v)
            {
                return true;
            }
        }
        if id == LURKER
            && self.units[v].status_flags & status::BURROWED == 0
            && !matches!(o, 0x74 | UNBURROWING)
            && self.ai_try_flee_from_unit(v, t)
        {
            return true;
        }
        if !unint
            && self.units[v].status_flags & status::CAN_MOVE != 0
            && !self.unit_can_path_to(v, self.units[t].flingy.position)
            && self.ai_try_flee_from_unit(v, t)
        {
            return true;
        }
        false
    }

    /// `unit_can_path_to_position`: a non-ground pather always; else the point in
    /// the unit's region group.
    pub(super) fn unit_can_path_to(&self, u: Slot, to: Point) -> bool {
        if self.units[u].pathing_flags & 1 == 0 {
            return true;
        }
        let Some(t) = self.world.terrain() else {
            return true;
        };
        let p = self.units[u].flingy.position;
        let r = t.regions();
        r.group_at(p.x as u16, p.y as u16) == r.group_at(to.x as u16, to.y as u16)
    }

    fn issue_move(&mut self, u: Slot, to: Point) {
        let target = Target {
            pos: to,
            unit: Slot::NONE,
        };
        self.issue_immediate_order(u, MOVE, target, crate::orders::NO_FOW);
    }

    /// `ai_try_flee_from_unit(unit, threat)`: a caster or Overlord, or a Carrier
    /// short of Interceptors, retreats to a town region; otherwise the unit moves away from
    /// the threat if it finds somewhere to go.
    fn ai_try_flee_from_unit(&mut self, u: Slot, t: Slot) -> bool {
        let x = &self.units[u];
        let id = x.unit_id.0;
        if x.status_flags & status::CAN_MOVE == 0 || x.order.0 == UNBURROWING || id == LARVA {
            return false;
        }
        if id == LURKER && x.effects.irradiate != 0 {
            return false;
        }
        let caster = units::SPECIAL_ABILITY_FLAGS[usize::from(id)] & special_ability::SPELLCASTER
            != 0
            && x.status_flags & status::HALLUCINATION == 0;
        if (caster || id == OVERLORD) && self.ai_try_retreat_to_nearest_town_region(u) {
            return true;
        }
        if id == CARRIER
            && self.hangar_child_count(u) <= 4
            && self.ai_try_retreat_to_nearest_town_region(u)
        {
            return true;
        }
        let q = self.flee_point(t, u);
        if q == self.units[u].flingy.position {
            return false;
        }
        self.issue_move(u, q);
        true
    }

    /// `guard_ai_unit_at_home(unit)`: true unless the unit is a guard standing
    /// anywhere but exactly on its home.
    pub(crate) fn guard_ai_unit_at_home(&self, u: Slot) -> bool {
        match self.unit_ai(u) {
            UnitAi::Guard(g) => {
                self.units[u].flingy.position == self.ai().guards.rec[usize::from(g)].home
            }
            _ => true,
        }
    }

    /// The AI's part of a flee point (`find_reachable_position_near_target`): a ground victim's
    /// candidate must pass `ai_unit_can_reach_position`, the victim's player's
    /// reachability flood, whatever the player; and an accepted point becomes a guard's home
    /// (`set_guard_ai_home`). Without AI data nothing is kept and every point
    /// passes.
    pub(crate) fn ai_unit_can_reach_position(&mut self, u: Slot, to: Point) -> bool {
        if self.ai.is_none() {
            return true;
        }
        let p = self.units[u].player;
        let (s, d) = (self.unit_region(u), self.region_at_point(to));
        self.ai_regions_are_reachable(p, s, d)
    }

    pub(crate) fn set_guard_ai_home(&mut self, u: Slot, to: Point) {
        if let UnitAi::Guard(g) = self.unit_ai(u) {
            self.ai_mut().guards.rec[usize::from(g)].home = to;
        }
    }

    /// `update_ai_air_focus_for_unit`, at every unit's gated step whatever its
    /// owner: a unit under four acid spores or more draws the units with AI around it, and the
    /// first Interceptor of the frame to reach its gate draws them around its Carrier. Only
    /// units with AI react, so a game without AI data skips it. Witnessed: an Interceptor's
    /// Carrier with both passes (`aud-4342-f39290` f39298), a Scout under four spores
    /// (`aud-4342-f39545` f39550).
    pub(crate) fn update_ai_air_focus(&mut self, u: Slot) {
        if self.ai.is_none() {
            return;
        }
        if self.units[u].effects.acid_spore_count >= 4 {
            return self.ai_focus_air(u);
        }
        if self.ai().carrier_focus_done || self.units[u].unit_id.0 != 0x49 {
            return;
        }
        let carrier = self.units[u].hangar_parent;
        if carrier.is_some() {
            self.ai_focus_air(carrier);
            self.ai_mut().carrier_focus_done = true;
        }
    }

    /// `ai_focus_air`: the units with AI within 0x280, then the flyers with AI
    /// within 0x500, by a second query that tests a near flyer again.
    fn ai_focus_air(&mut self, f: Slot) {
        self.ai_focus_nearby(f, 0x280, false);
        self.ai_focus_nearby(f, 0x500, true);
    }

    /// A border query of half-size `half` around `f` (`find_unit_in_square_with_callback`):
    /// each unit with AI that is its enemy, has no previous attacker, can attack it and either
    /// moves or has it in range is threatened by it (`ai_focus_nearby_military_unit`).
    ///A ground unit only when `air_only` (`ai_focus_air_units_only`) is clear
    /// and `f` is not webbed.
    pub(crate) fn ai_focus_nearby(&mut self, f: Slot, half: i16, air_only: bool) {
        let at = self.unit_pos(f);
        let rect = Rect::new(
            at.x.wrapping_sub(half),
            at.y.wrapping_sub(half),
            at.x.wrapping_add(half),
            at.y.wrapping_add(half),
        );
        let webbed = self.units[f].status_flags & UNDER_WEB != 0;
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        for &c in found.iter() {
            if self.unit_ai(c) == UnitAi::None
                || (!self.unit_is_air(c) && (air_only || webbed))
                || !self.units_are_enemies(c, f)
                || self.units[c].previous_attacker.is_some()
                || !self.can_attack_unit(c, f, true)
            {
                continue;
            }
            if self.units[c].status_flags & status::CAN_MOVE == 0
                && !self.target_in_current_weapon_range(c, f)
            {
                continue;
            }
            self.ai_unit_was_hit(c, f, false, true);
        }
        found.clear();
        self.query.give(found);
    }
}
