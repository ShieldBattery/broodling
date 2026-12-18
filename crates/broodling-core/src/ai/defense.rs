//! Defense (`computer-ai-military.md` 3): `ai_train_military`'s region walk, which reassigns
//! military to the regions that need it and requests the rest, and the two finders it shares
//! with the attack training.

use super::{Context, UnitAi, flag};
use crate::game::Game;
use crate::geom::{Point, approximate_distance};
use crate::list::Slot;
use crate::unit::status;
use crate::unit::strength::{current_health, max_health, type_strength};

/// What a pass credits for an empty list or a small state-4 target.
const EMPTY_PASS: u32 = 999;
/// The finders' starting distance.
const FAR: u32 = 0x98_967f;

/// A finder's pick: a guard or a military record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Guard(u16),
    Military(u16),
}

/// A player's completed military and guard units indexed by unit type for one
/// `ai_train_military` pass, in `player_units` order. Tank Mode (5) and Siege Mode (0x1E) share
/// bucket 5 so queries for type 5 preserve `player_units` order across both forms.
pub(super) struct MilitaryIndex {
    offsets: [u16; 229],
    slots: Vec<Slot>,
}

impl MilitaryIndex {
    fn bucket(id: u16) -> usize {
        if id == 0x1e { 5 } else { usize::from(id) }
    }

    fn slice(&self, id: u16) -> Option<&[Slot]> {
        let b = Self::bucket(id);
        (b < 228)
            .then(|| &self.slots[usize::from(self.offsets[b])..usize::from(self.offsets[b + 1])])
    }
}

impl Game {
    fn build_military_index(&mut self, p: u8) -> MilitaryIndex {
        let mut counts = [0u16; 228];
        let mut total = 0usize;
        for u in self.units.player_units(p) {
            let x = &self.units[u];
            if !self.removed_or_dying(u)
                && !crate::collision::is_subunit_type(x.unit_id)
                && matches!(x.ai, UnitAi::Military(_) | UnitAi::Guard(_))
                && x.status_flags & status::COMPLETED != 0
                && x.unit_id.0 < 228
            {
                counts[MilitaryIndex::bucket(x.unit_id.0)] += 1;
                total += 1;
            }
        }
        let mut offsets = [0u16; 229];
        let mut sum = 0u16;
        for i in 0..228 {
            offsets[i] = sum;
            sum += counts[i];
        }
        offsets[228] = sum;
        let mut slots = self.query.take();
        slots.resize(total, Slot::NONE);
        let mut write = offsets;
        for u in self.units.player_units(p) {
            let x = &self.units[u];
            if !self.removed_or_dying(u)
                && !crate::collision::is_subunit_type(x.unit_id)
                && matches!(x.ai, UnitAi::Military(_) | UnitAi::Guard(_))
                && x.status_flags & status::COMPLETED != 0
                && x.unit_id.0 < 228
            {
                let b = MilitaryIndex::bucket(x.unit_id.0);
                let pos = usize::from(write[b]);
                slots[pos] = u;
                write[b] += 1;
            }
        }
        MilitaryIndex { offsets, slots }
    }

    /// `ai_request_unit(p, context, id, priority, preserve, bypass)`: dropped
    /// under flag 0x200 unless bypassed; else flag 0x1 cleared unless preserved, flag 0x40
    /// set, the cost added, a military request enqueued, then the unit's prerequisites one
    /// priority lower.
    pub(super) fn ai_request_unit(
        &mut self,
        p: usize,
        ctx: Context,
        id: u16,
        pri: u8,
        keep: bool,
        bypass: bool,
    ) {
        let a = &mut self.ai_mut().players[p];
        if !bypass && a.flags & flag::ARMY_COMPARED != 0 {
            return;
        }
        if !keep {
            a.flags &= !flag::SPENT;
        }
        a.flags |= flag::REQUESTED;
        self.add_request_cost(p, 1, id);
        self.enqueue_request(p, 1, id, pri, ctx);
        self.ai_enqueue_unit_prerequisites(p, id, pri, ctx);
    }

    /// `ai_enqueue_unit_prerequisites(p, id, priority, context)`: the units a
    /// morph or meld consumes, as military requests one priority lower, each cost added.
    pub(super) fn ai_enqueue_unit_prerequisites(
        &mut self,
        p: usize,
        id: u16,
        pri: u8,
        ctx: Context,
    ) {
        let (pre, n) = match id {
            0x2c | 0x3e => (0x2b, 1),
            0x44 => (0x43, 2),
            0x3f => (0x3d, 2),
            0x67 => (0x26, 1),
            _ => return,
        };
        for _ in 0..n {
            self.add_request_cost(p, 1, pre);
            self.enqueue_request(p, 1, pre, pri.wrapping_sub(1), ctx);
        }
    }

    /// `decay_ai_defense_priority(p)`: after a request, the defense priority
    /// drops by one and flag 0x40 clears.
    fn decay_ai_defense_priority(&mut self, p: usize) {
        let a = &mut self.ai_mut().players[p];
        if a.flags & flag::REQUESTED == 0 {
            return;
        }
        a.defense_priority_base = a.defense_priority_base.saturating_sub(1);
        a.flags &= !flag::REQUESTED;
    }

    /// `ai_train_military`: every region above state 3 but 8 in index order
    /// serves its own needs (states 4 to 6) or its target's (7, 9), air then ground, then
    /// decays the defense priority; the tail asks for Observers and transports.
    pub(super) fn ai_train_military(&mut self, p: usize) {
        let pl = p as u8;
        let index = self.build_military_index(pl);
        // The last region served that defends itself (state 4 or 5), where transports go.
        let mut defending = None;
        for r in 1..self.ai().region_count {
            let s = self.ai().region(pl, r).state;
            if s <= 3 {
                continue;
            }
            if s == 8 {
                self.ai_attack_force_training(p, r, &index);
                continue;
            }
            if matches!(s, 4 | 5) {
                defending = Some(r);
            }
            let t = if s < 7 {
                r
            } else {
                self.ai().region(pl, r).target_region
            };
            self.ai_defense_passes(p, r, t, &index);
            self.decay_ai_defense_priority(p);
        }
        self.query.give(index.slots);
        let flags = self.ai().players[p].flags;
        if flags & flag::TRANSPORTS_OFF != 0 {
            return;
        }
        // A Terran with a completed Control Tower wants Dropships; a Protoss two Observers,
        // then Shuttles.
        let pl = &self.players;
        let transport = match pl.races[p] {
            1 if pl.completed.by_type[0x73][p] != 0 => 0x0b,
            2 => {
                self.ai_request_observers(p);
                0x45
            }
            _ => return,
        };
        // Up to five (two for a campaign AI) are asked for in the last defending region,
        // bypassing the army comparison; more urgently while there is none.
        let Some(r) = defending else {
            return;
        };
        let have = self.players.all.by_type[transport][p] as u32;
        let want = if flags & flag::CAMPAIGN != 0 { 2 } else { 5 };
        let pri = if have == 0 { 0x50 } else { 0x32 };
        for _ in have..want {
            self.ai_request_unit(
                p,
                Context::Region(p as u8, r),
                transport as u16,
                pri,
                true,
                true,
            );
        }
    }

    /// The air pass, then the ground pass, of region `r` for target `t`: passes repeat while
    /// the target's need (read again each time) exceeds what `r` has plus what was credited.
    fn ai_defense_passes(&mut self, p: usize, r: u16, t: u16, index: &MilitaryIndex) {
        let pl = p as u8;
        for air in [true, false] {
            let need = |g: &Self| {
                let reg = g.ai().region(pl, t);
                u32::from(if air {
                    reg.needed_air_strength
                } else {
                    reg.needed_ground_strength
                })
            };
            let own = self.ai().region(pl, r);
            let mut credited = u32::from(if air {
                own.all_air_strength
            } else {
                own.all_ground_strength
            });
            let mut n = need(self);
            if n == 0 || n <= credited {
                continue;
            }
            loop {
                let aa = air || self.ai().region(pl, t).enemy_air_strength != 0;
                let credit = self.ai_prepare_region_defense(p, r, t, aa, n - credited, index);
                if credit == 0 {
                    self.ai_unbuilt("an AI defense pass crediting nothing");
                    break;
                }
                n = need(self);
                credited = credited.wrapping_add(credit);
                if n <= credited {
                    break;
                }
            }
        }
    }

    /// One entry of a defense list read as the game reads it: a full list runs on into the
    /// next. Past the last list, `None`.
    pub(super) fn defense_entry(&self, p: usize, list: usize, k: usize) -> Option<u16> {
        let i = list * 20 + k;
        (i < 160).then(|| self.ai().players[p].defense_units[i / 20][i % 20])
    }

    /// `ai_prepare_region_defense(r, t, against_air, remaining)`: what the pass
    /// credits.
    fn ai_prepare_region_defense(
        &mut self,
        p: usize,
        r: u16,
        t: u16,
        aa: bool,
        left: u32,
        index: &MilitaryIndex,
    ) -> u32 {
        let pl = p as u8;
        let unwalkable = !self.walkable_region(r) || !self.walkable_region(t);
        let kind = 2 * usize::from(unwalkable) + usize::from(aa);
        if self.ai().region(pl, t).state != 4 {
            let got = self.ai_assign_existing_defenders(p, r, 4 + kind, aa, index);
            if got != 0 {
                return got;
            }
        } else {
            let tiles = self
                .world
                .terrain()
                .map_or(0, |x| x.regions().regions()[usize::from(t)].tile_count);
            if tiles < 16 {
                return EMPTY_PASS;
            }
        }
        if self.defense_entry(p, kind, 0) == Some(0) {
            return EMPTY_PASS;
        }
        let a = &self.ai().players[p];
        let pri = a
            .defense_priority_base
            .wrapping_add(self.ai().region(pl, r).defense_priority_add);
        let campaign = a.flags & flag::CAMPAIGN != 0;
        let mut credit = 0u32;
        for k in 0.. {
            let Some(e) = self.defense_entry(p, kind, k) else {
                self.ai_unbuilt("an AI defense list past its end");
                break;
            };
            if e == 0 {
                break;
            }
            let id = e - 1;
            self.ai_request_unit(p, Context::Region(pl, r), id, pri, false, false);
            credit = credit.wrapping_add(type_strength(id, usize::from(!aa)));
            if campaign && credit >= left {
                break;
            }
        }
        credit
    }

    /// `ai_assign_existing_defenders(r, _, list, against_air)`: for each entry of
    /// a use list, a unit of that type found elsewhere joins `r`, crediting the type's strength.
    fn ai_assign_existing_defenders(
        &mut self,
        p: usize,
        r: u16,
        list: usize,
        aa: bool,
        index: &MilitaryIndex,
    ) -> u32 {
        let mut credit = 0u32;
        for k in 0.. {
            let Some(e) = self.defense_entry(p, list, k) else {
                self.ai_unbuilt("an AI defense list past its end");
                break;
            };
            if e == 0 {
                break;
            }
            let id = e - 1;
            let priority = u32::from(self.ai().region(p as u8, r).defense_priority_add);
            if self.ai_add_military_to_region_indexed(p as u8, r, id, priority, Some(index)) {
                credit = credit.wrapping_add(type_strength(id, usize::from(!aa)));
            }
        }
        credit
    }

    /// The reassignment `ai_assign_existing_defenders` and `ai_add_military_to_region`
    /// share: the first finder, else the second; a guard's unit or a military
    /// record moves to `r` and the region it left recounts. True when one was found.
    pub(super) fn ai_add_military_to_region(
        &mut self,
        p: u8,
        r: u16,
        id: u16,
        priority: u32,
    ) -> bool {
        self.ai_add_military_to_region_indexed(p, r, id, priority, None)
    }

    /// [`Self::ai_add_military_to_region`] using a pre-built per-type candidate index when
    /// available.
    pub(super) fn ai_add_military_to_region_indexed(
        &mut self,
        p: u8,
        r: u16,
        id: u16,
        priority: u32,
        index: Option<&MilitaryIndex>,
    ) -> bool {
        let c = self.region_center(r);
        let x = self.ai().region(p, r).target_region;
        let pick = self.find_military_candidate(p, r, priority, id, c, x, index);
        #[cfg(debug_assertions)]
        {
            let expected = self
                .find_reassignable_military(p, r, id, c, x)
                .map(Pick::Military)
                .or_else(|| self.find_nearest_ai_unit(p, r, priority, id, c, x));
            debug_assert_eq!(pick, expected);
        }
        let Some(pick) = pick else {
            return false;
        };
        match pick {
            Pick::Guard(g) => {
                let u = self.ai().guards.rec[usize::from(g)].parent;
                self.units[u].ai = UnitAi::None;
                self.add_military_ai((p, r), u, true);
                self.ai_mut().guards.rec[usize::from(g)].parent = Slot::NONE;
                let here = self.unit_region(u);
                self.ai_region_update_strength(p, here);
            }
            Pick::Military(m) => {
                let (op, or) = self.ai().military.rec[usize::from(m)].region;
                let u = self.ai().military.rec[usize::from(m)].parent;
                self.move_military(m, (p, r));
                if self.units[u].status_flags & status::IN_BUNKER != 0 {
                    self.try_unload_unit(u);
                }
                self.ai_region_update_strength(op, or);
            }
        }
        true
    }

    /// Evaluates `find_reassignable_military` and `find_nearest_ai_unit` in a single pass,
    /// filtering by unit type, AI role, region, priority and distance before calling
    /// `ai_unit_available`.
    #[allow(clippy::too_many_arguments)] // Shared arguments of both finders.
    fn find_military_candidate(
        &mut self,
        p: u8,
        r: u16,
        priority: u32,
        id: u16,
        c: Point,
        x: u16,
        index: Option<&MilitaryIndex>,
    ) -> Option<Pick> {
        let slice = match index {
            Some(idx) => {
                let s = idx.slice(id)?;
                if s.is_empty() {
                    return None;
                }
                Some(s)
            }
            None => None,
        };
        let r_state = self.ai().region(p, r).state;
        let r_attacking = (7..=9).contains(&r_state);
        let campaign = self.campaign(p);
        let guard_ok = if campaign {
            r_state != 7
        } else {
            matches!(r_state, 8 | 9)
        };
        let allow_reassign = id != 5;
        let mut best_reassign: (u32, Option<u16>) = (FAR, None);
        let mut best_nearest: (u32, Option<Pick>) = (FAR, None);

        let mut check_unit = |g: &mut Self, unit: Slot| {
            let u = &g.units[unit];
            let t = u.unit_id.0;
            if (t != id && !(id == 5 && t == 0x1e))
                || u.status_flags & status::COMPLETED == 0
                || matches!(u.order.0, 0x6a | 0x96)
                || g.removed_or_dying(unit)
                || crate::collision::is_subunit_type(u.unit_id)
            {
                return;
            }
            let ai = u.ai;
            if ai == UnitAi::None {
                return;
            }
            let q = u.flingy.position;
            let dist = approximate_distance(
                i32::from(q.x) - i32::from(c.x),
                i32::from(q.y) - i32::from(c.y),
            ) as u32;
            let in_bunker = u.status_flags & status::IN_BUNKER != 0;

            let can_reassign = allow_reassign && dist < best_reassign.0 && !in_bunker && {
                if let UnitAi::Military(m) = ai {
                    let (dp, dr) = g.ai().military.rec[usize::from(m)].region;
                    let d = *g.ai().region(dp, dr);
                    let (a, gr) = g.units[unit].strength;
                    d.id != r
                        && !(7..=9).contains(&d.state)
                        && !(r_attacking && d.id == x)
                        && (a == 0
                            || i32::from(d.all_air_strength) - i32::from(a)
                                >= i32::from(d.needed_air_strength))
                        && (gr == 0
                            || i32::from(d.all_ground_strength) - i32::from(gr)
                                > i32::from(d.needed_ground_strength))
                } else {
                    false
                }
            };

            let nearest_pick = if best_reassign.1.is_none() && dist < best_nearest.0 {
                match ai {
                    UnitAi::Guard(guard) if guard_ok => Some(Pick::Guard(guard)),
                    UnitAi::Military(m) => {
                        let (dp, dr) = g.ai().military.rec[usize::from(m)].region;
                        let d = *g.ai().region(dp, dr);
                        let bunker_blocked = in_bunker
                            && (priority == 0x14
                                || (!g.campaign(g.units[unit].player)
                                    && !matches!(r_state, 8 | 9)));
                        if d.id != r
                            && !(matches!(d.state, 1 | 2) && !campaign)
                            && !bunker_blocked
                            && !(r_attacking && d.id == x)
                            && u32::from(d.defense_priority_add) < priority
                        {
                            Some(Pick::Military(m))
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            } else {
                None
            };

            if !can_reassign && nearest_pick.is_none() {
                return;
            }
            if !g.ai_unit_available_tail(unit, t) {
                return;
            }
            if can_reassign && let UnitAi::Military(m) = ai {
                best_reassign = (dist, Some(m));
            }
            if let Some(pick) = nearest_pick {
                best_nearest = (dist, Some(pick));
            }
        };

        if let Some(cands) = slice {
            for &unit in cands {
                check_unit(self, unit);
            }
        } else {
            let mut u = self.units.players[usize::from(p)].head();
            while let Some(unit) = u.get() {
                u = crate::list::next_of(&self.units.player_links, unit);
                check_unit(self, unit);
            }
        }

        best_reassign.1.map(Pick::Military).or(best_nearest.1)
    }

    /// The target-threat and health checks of `ai_unit_available`, run after cheap filters.
    fn ai_unit_available_tail(&mut self, u: Slot, t: u16) -> bool {
        if self.ai_can_target_attack_this(u, Slot::NONE) {
            return false;
        }
        let x = &self.units[u];
        match t {
            0 => x.order.0 != 0x5c,
            0x20 | 0x25 | 0x26 | 0x41 | 0x42 => true,
            _ => current_health(x) as i32 >= max_health(self, x) as i32 / 2,
        }
    }

    /// `ai_unit_is_available_for_region_assignment(unit, id, exclude_bunkered)`.
    #[cfg(debug_assertions)]
    fn ai_unit_available(&mut self, u: Slot, id: u16, exclude_bunkered: bool) -> bool {
        let x = &self.units[u];
        let t = x.unit_id.0;
        if self.removed_or_dying(u)
            || crate::collision::is_subunit_type(x.unit_id)
            || x.ai == UnitAi::None
            || (t != id && !(id == 5 && t == 0x1e))
            || x.status_flags & status::COMPLETED == 0
            || matches!(x.order.0, 0x6a | 0x96)
        {
            return false;
        }
        if self.ai_can_target_attack_this(u, Slot::NONE) {
            return false;
        }
        let x = &self.units[u];
        if exclude_bunkered && x.status_flags & status::IN_BUNKER != 0 {
            return false;
        }
        match t {
            0 => x.order.0 != 0x5c,
            0x20 | 0x25 | 0x26 | 0x41 | 0x42 => true,
            _ => current_health(x) as i32 >= max_health(self, x) as i32 / 2,
        }
    }

    /// `ai_can_target_attack_this(unit, target)`, the target defaulting to the
    /// unit's order target: an enemy, not a damaged hallucination, that can hit the unit and
    /// has it in range, or an enemy Bunker holding units.
    pub(super) fn ai_can_target_attack_this(&mut self, u: Slot, t: Slot) -> bool {
        let s = if t.is_some() {
            t
        } else {
            self.units[u].order_target.unit
        };
        if s.is_none() || !self.units_are_enemies(u, s) {
            return false;
        }
        let su = &self.units[s];
        if su.status_flags & status::HALLUCINATION != 0
            && current_health(su) != max_health(self, su)
        {
            return false;
        }
        if self.can_attack_unit(s, u, true) {
            return !self.outside_attack_range(s, u);
        }
        self.units[s].unit_id.0 == 0x7d && self.has_passengers(s)
    }

    /// `find_reassignable_military_ai_for_region(r, id, x, y, X)`: the nearest
    /// available military unit of the type whose region can spare its strength.
    #[cfg(debug_assertions)]
    fn find_reassignable_military(
        &mut self,
        p: u8,
        r: u16,
        id: u16,
        c: Point,
        x: u16,
    ) -> Option<u16> {
        if id == 5 {
            return None;
        }
        let r_state = self.ai().region(p, r).state;
        let mut best = (FAR, None);
        let mut u = self.units.players[usize::from(p)].head();
        while let Some(unit) = u.get() {
            u = crate::list::next_of(&self.units.player_links, unit);
            if !self.ai_unit_available(unit, id, true) {
                continue;
            }
            let UnitAi::Military(m) = self.unit_ai(unit) else {
                continue;
            };
            let (dp, dr) = self.ai().military.rec[usize::from(m)].region;
            let d = *self.ai().region(dp, dr);
            if d.id == r || (7..=9).contains(&d.state) || ((7..=9).contains(&r_state) && d.id == x)
            {
                continue;
            }
            let (a, g) = self.units[unit].strength;
            if a != 0
                && i32::from(d.all_air_strength) - i32::from(a) < i32::from(d.needed_air_strength)
            {
                continue;
            }
            if g != 0
                && i32::from(d.all_ground_strength) - i32::from(g)
                    <= i32::from(d.needed_ground_strength)
            {
                continue;
            }
            let q = self.units[unit].flingy.position;
            let dist = approximate_distance(
                i32::from(q.x) - i32::from(c.x),
                i32::from(q.y) - i32::from(c.y),
            ) as u32;
            if dist < best.0 {
                best = (dist, Some(m));
            }
        }
        best.1
    }

    /// `find_nearest_ai_unit_for_region_request(r, priority, id, x, y, X)`: the
    /// nearest available unit of the type whose guard or military record may be taken.
    #[cfg(debug_assertions)]
    fn find_nearest_ai_unit(
        &mut self,
        p: u8,
        r: u16,
        priority: u32,
        id: u16,
        c: Point,
        x: u16,
    ) -> Option<Pick> {
        let r_state = self.ai().region(p, r).state;
        let campaign = self.campaign(p);
        let mut best = (FAR, None);
        let mut u = self.units.players[usize::from(p)].head();
        while let Some(unit) = u.get() {
            u = crate::list::next_of(&self.units.player_links, unit);
            if !self.ai_unit_available(unit, id, false) {
                continue;
            }
            let q = self.units[unit].flingy.position;
            let dist = approximate_distance(
                i32::from(q.x) - i32::from(c.x),
                i32::from(q.y) - i32::from(c.y),
            ) as u32;
            if dist >= best.0 {
                continue;
            }
            let pick = match self.unit_ai(unit) {
                UnitAi::Guard(g) => {
                    let take = if campaign {
                        r_state != 7
                    } else {
                        matches!(r_state, 8 | 9)
                    };
                    if !take {
                        continue;
                    }
                    Pick::Guard(g)
                }
                UnitAi::Military(m) => {
                    let (dp, dr) = self.ai().military.rec[usize::from(m)].region;
                    let d = *self.ai().region(dp, dr);
                    if d.id == r || (matches!(d.state, 1 | 2) && !campaign) {
                        continue;
                    }
                    if self.units[unit].status_flags & status::IN_BUNKER != 0
                        && (priority == 0x14
                            || (!self.campaign(self.units[unit].player)
                                && !matches!(r_state, 8 | 9)))
                    {
                        continue;
                    }
                    if ((7..=9).contains(&r_state) && d.id == x)
                        || u32::from(d.defense_priority_add) >= priority
                    {
                        continue;
                    }
                    Pick::Military(m)
                }
                _ => continue,
            };
            best = (dist, Some(pick));
        }
        best.1
    }
}
