//! Combat decisions (`combat-orders.md` 1.1, 1.2): weapons and ranges, who may attack whom, and
//! target acquisition with its priority buckets. The attack orders are in `combat/attack.rs`.

mod acid;
#[cfg(debug_assertions)]
mod acquire_check;
mod attack;
mod fire;
mod lockdown;
mod patrol;
mod pursuit;
mod spells;
mod splash;
mod stasis;
mod stationary;

pub(crate) use attack::AUTO_ATTACK;
pub(crate) use splash::LurkerRing;

use crate::finder::{FinderBox, Rect};
use crate::game::Game;
use crate::geom::{approximate_distance, xy_direction};
use crate::list::Slot;
use crate::orders::idle::{acquisition_range, box_distance};
use crate::sprite::sprite_flags;
use crate::timers::is_disabled;
use crate::unit::status;
use crate::unit::strength::current_health;
use broodling_rules::UnitId;
use broodling_rules::generated::{units, weapons};
use broodling_rules::special_ability;

/// No weapon.
pub(crate) const NO_WEAPON: u8 = 0x82;
const COMMAND_CENTER: u16 = 0x6a;

/// `unit_can_be_infested` (`spells.md` 3.7): a completed Command Center below half
/// its displayed hit points (signed division; the maximum is the Command Center's, or the
/// displayed hit points, or 1, when that is 0).
pub(crate) fn can_be_infested(g: &Game, u: &crate::unit::Unit) -> bool {
    if u.status_flags & status::COMPLETED == 0 || u.unit_id.0 != COMMAND_CENTER {
        return false;
    }
    let displayed = (u.flingy.hp + 0xff) >> 8;
    let mut max = g.unit_hit_points(usize::from(COMMAND_CENTER)) >> 8;
    if max == 0 {
        max = if displayed != 0 { displayed } else { 1 };
    }
    displayed.wrapping_mul(100).wrapping_div(max) < 50
}
const LURKER: u16 = 0x67;
/// The finder key of a player-11 unit whose sprite has another owner.
const FOREIGN_SPRITE: u8 = 12;
const SCOURGE: u16 = 0x2f;
/// The buckets and their capacity.
const BUCKETS: usize = 6;
const BUCKET_SIZE: usize = 16;
type Bucket = [Slot; BUCKET_SIZE];

/// The circular distance between two directions.
pub(crate) const fn circular_distance(a: u8, b: u8) -> u8 {
    let d = a.wrapping_sub(b);
    if d > 128 { 0u8.wrapping_sub(d) } else { d }
}

/// Box-to-point distance (`unit_collision_rect_distance_to_point`).
pub(crate) fn box_point_distance(b: FinderBox, x: i32, y: i32) -> u32 {
    let gap = |l: i32, r: i32, p: i32| {
        let g = l - p;
        if g < 0 { (p - (r + 1)).max(0) } else { g }
    };
    approximate_distance(gap(b.left, b.right, x), gap(b.top, b.bottom, y)) as u32
}

/// A type's raw ground weapon (`unit_ground_weapon_id`): none for an unburrowed Lurker.
fn ground_weapon_of(id: UnitId, burrowed: bool) -> u8 {
    if id.0 == LURKER && !burrowed {
        NO_WEAPON
    } else {
        units::GROUND_WEAPON[id.index()]
    }
}

impl Game {
    /// `unit_ground_weapon_id`.
    pub(crate) fn ground_weapon(&self, unit: Slot) -> u8 {
        let u = &self.units[unit];
        ground_weapon_of(u.unit_id, u.status_flags & status::BURROWED != 0)
    }

    /// The unit that holds the weapons: its turret if it has one, else itself.
    pub(crate) fn weapon_holder(&self, unit: Slot) -> Slot {
        let sub = self.units[unit].subunit;
        if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
            sub
        } else {
            unit
        }
    }

    /// The key the finder counts `c` under (`unit-finder.md` 8): its player, but for a unit of
    /// player 11 whose sprite belongs to another player, [`FOREIGN_SPRITE`]. A player-11 unit
    /// keyed 11 is one [`Self::units_are_enemies`] judges by player 11's alliance.
    pub(crate) fn finder_key(&self, c: Slot) -> u8 {
        let cu = &self.units[c];
        let sprite = cu.flingy.sprite;
        if cu.player == 11 && sprite.is_some() && self.sprites[sprite].player != 11 {
            FOREIGN_SPRITE
        } else {
            cu.player
        }
    }

    /// Give the finder `c`'s current [`Self::finder_key`]. Wherever `c`'s player or its sprite's
    /// player changes while `c` is in the finder. A sprite that goes away leaves a key of
    /// [`FOREIGN_SPRITE`] standing for player 11, which only makes acquisition look more often.
    pub(crate) fn refresh_finder_key(&mut self, c: Slot) {
        let k = self.finder_key(c);
        let flying = self.units[c].status_flags & status::FLYING != 0;
        self.finder.set_key_with_domain(c, k, flying);
    }

    /// `units_are_enemies(a, c)`: `c`'s player, or its sprite's when `c` is
    /// player 11's, is not allied to `a`'s.
    pub(crate) fn units_are_enemies(&self, a: Slot, c: Slot) -> bool {
        let cu = &self.units[c];
        let p = if cu.player == 11 && cu.flingy.sprite.is_some() {
            self.sprites[cu.flingy.sprite].player
        } else {
            cu.player
        };
        let row = &self.players.alliances[usize::from(self.units[a].player)];
        row.get(usize::from(p)) == Some(&0)
    }

    /// `unit_is_invisible_to(u, player)`: cloaked or requiring detection, and not detected.
    pub(crate) fn invisible_to(&self, u: Slot, player: u8) -> bool {
        let r = &self.units[u];
        r.status_flags & status::INVISIBILITY != 0
            && r.detection_status & (1u32 << u32::from(player.min(31))) == 0
    }

    /// `can_attack_unit(attacker, target, detect)`.
    pub(crate) fn can_attack_unit(&self, a: Slot, t: Slot, detect: bool) -> bool {
        if t.is_none() || is_disabled(&self.units[a]) {
            return false;
        }
        let tu = &self.units[t];
        if tu.status_flags & status::INVINCIBLE != 0 || self.sprite_hidden(t) {
            return false;
        }
        if detect && self.invisible_to(t, self.units[a].player) {
            return false;
        }
        match self.units[a].unit_id.0 {
            0x48 | 0x52 => true,
            0x53 | 0x51 => {
                self.units[t].status_flags & status::FLYING == 0 && self.same_group_units(a, t)
            }
            // The queen family (`unit_is_queen_family`) attacks only what it can
            // infest.
            0x2d | 0x31 => can_be_infested(self, &self.units[t]),
            // An Arbiter (0x47 only) whose AI pointer is set attacks nothing.
            0x47 if self.units[a].ai != crate::ai::UnitAi::None => false,
            _ => {
                let w = self.weapon_holder(a);
                if self.units[t].status_flags & status::FLYING != 0 {
                    units::AIR_WEAPON[self.units[w].unit_id.index()] != NO_WEAPON
                } else {
                    self.ground_weapon(w) != NO_WEAPON
                }
            }
        }
    }

    /// `get_attack_range(unit, w)`: the weapon's maximum range plus the bunker and
    /// upgrade bonuses.
    pub(crate) fn attack_range(&self, unit: Slot, w: u8) -> u32 {
        let mut r = if usize::from(w) < weapons::COUNT && w < NO_WEAPON {
            weapons::MAXIMUM_RANGE[usize::from(w)]
        } else {
            0
        };
        let u = &self.units[unit];
        let level = |up: u8| self.players.upgrade_level(u.player, up) != 0;
        if u.status_flags & status::IN_BUNKER != 0 {
            r += 0x40;
        }
        r += match u.unit_id.0 {
            0x00 if level(0x10) => 0x20,
            0x26 if level(0x1e) => 0x20,
            0x42 if level(0x21) => 0x40,
            0x4e if self.brood_war => 0x40,
            0x03 | 0x04 if w == 8 && level(0x36) => 0x60,
            0x11 | 0x12 if w == 0x0a && self.brood_war => 0x60,
            _ => 0,
        };
        r
    }

    /// `get_target_acquisition_range`: the derived acquisition range plus the
    /// upgrade bonuses, in tiles; 0 for a cloaked ghost not holding position.
    pub(crate) fn acquisition_range_of(&self, unit: Slot) -> u8 {
        let u = &self.units[unit];
        if matches!(u.unit_id.0, 0x01 | 0x10 | 0x63 | 0x64 | 0x68)
            && u.status_flags & status::INVISIBILITY != 0
            && u.order.0 != 0x6b
        {
            return 0;
        }
        let level = |up: u8| self.players.upgrade_level(u.player, up) != 0;
        let bonus = match u.unit_id.0 {
            0x00 if level(0x10) => 1,
            0x26 if level(0x1e) => 1,
            0x42 if level(0x21) => 2,
            0x4e if self.brood_war => 2,
            0x03 | 0x04 if level(0x36) => 3,
            0x11 | 0x12 if self.brood_war => 3,
            _ => 0,
        };
        acquisition_range(u.unit_id).wrapping_add(bonus)
    }

    /// `unit_has_attack_capability`.
    pub(crate) fn has_attack_capability(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        let id = u.unit_id;
        if self.ground_weapon(unit) != NO_WEAPON || units::AIR_WEAPON[id.index()] != NO_WEAPON {
            return true;
        }
        // A Carrier with any Interceptor, a Reaver with a Scarab inside.
        if matches!(id.0, 0x48 | 0x52) && self.hangar_child_count(unit) != 0 {
            return true;
        }
        if matches!(id.0, 0x53 | 0x51) && self.hangar_inside_count(unit) != 0 {
            return true;
        }
        let u = &self.units[unit];
        let sub = u.subunit;
        sub.is_some()
            && units::SPECIAL_ABILITY_FLAGS[self.units[sub].unit_id.index()]
                & special_ability::SUBUNIT
                != 0
            && (units::GROUND_WEAPON[self.units[sub].unit_id.index()] != NO_WEAPON
                || units::AIR_WEAPON[self.units[sub].unit_id.index()] != NO_WEAPON)
    }

    /// The acquisition priority of a candidate (`unit_attack_target_priority`).
    fn target_priority(&self, attacker: Slot, c: Slot) -> u8 {
        let id = self.units[c].unit_id.0;
        let s = if id == 0x7d {
            // A bunker ranks by its first loaded unit.
            let first = (0..8).map(|i| self.passenger(c, i)).find(|p| p.is_some());
            first.unwrap_or(c)
        } else if matches!(id, 0x23 | 0x24 | 0x3b | 0x61) {
            return 5;
        } else {
            c
        };
        let mut p = if units::SPECIAL_ABILITY_FLAGS[self.units[s].unit_id.index()]
            & special_ability::WORKER
            != 0
        {
            2
        } else if self.can_attack_unit(s, attacker, true) {
            0
        } else if !self.has_attack_capability(s) {
            if self.units[s].status_flags & status::CAN_MOVE != 0 {
                3
            } else {
                4
            }
        } else {
            2
        };
        if self.units[s].status_flags & status::COMPLETED == 0 || s != c {
            p += 1;
        }
        if p == 0 && self.units[s].status_flags & status::CANNOT_ATTACK != 0 {
            p = 1;
        }
        p
    }

    /// The minimum range of a unit's weapons for acquisition (combat-orders 1.2 step 3).
    fn acquisition_min_range(&self, unit: Slot) -> u32 {
        let u = &self.units[unit];
        let sub = u.subunit;
        let pick = |own: u8, of_sub: u8| if own != NO_WEAPON { own } else { of_sub };
        let sub_id = sub.is_some().then(|| self.units[sub].unit_id);
        let g = pick(
            self.ground_weapon(unit),
            sub_id.map_or(NO_WEAPON, |s| units::GROUND_WEAPON[s.index()]),
        );
        let a = pick(
            units::AIR_WEAPON[u.unit_id.index()],
            sub_id.map_or(NO_WEAPON, |s| units::AIR_WEAPON[s.index()]),
        );
        [g, a]
            .into_iter()
            .filter(|&w| w != NO_WEAPON)
            .map(|w| weapons::MINIMUM_RANGE[usize::from(w)])
            .min()
            .unwrap_or(0)
    }

    /// `pick_auto_target(unit)`: the nearest candidate of the best priority found
    /// by the border query around the unit, ties to the first found. A unit with AI (outside a
    /// Bunker) searches as far as its units.dat sight range if that is further, and a Scourge
    /// with AI takes the healthiest candidate instead. No draws.
    pub(crate) fn pick_auto_target(&mut self, unit: Slot) -> Option<Slot> {
        self.pick_auto_target_below(unit, BUCKETS as u8)
            .map(|(c, _)| c)
    }

    /// [`Self::pick_auto_target`], returning `None` unless the best priority found is strictly
    /// below `ceiling`. Also returns that priority.
    pub(crate) fn pick_auto_target_below(&mut self, unit: Slot, ceiling: u8) -> Option<(Slot, u8)> {
        let mut max = u32::from(self.acquisition_range_of(unit));
        let id = self.units[unit].unit_id;
        let ai = self.units[unit].ai != crate::ai::UnitAi::None;
        if self.units[unit].status_flags & status::IN_BUNKER != 0 {
            max += 2;
        } else if ai {
            max = max.max(u32::from(units::SIGHT_RANGE[id.index()]));
        }
        let max = max << 5;
        let pos = self.unit_pos(unit);
        let (bucket, count, prio) = self.acquisition_best_bucket(unit, pos, true, max, ceiling);
        if count == 0 {
            return None;
        }
        let mut best = bucket[0];
        if count > 1 && ai && id.0 == SCOURGE {
            let mut most = current_health(&self.units[best]);
            for &c in &bucket[1..count] {
                let h = current_health(&self.units[c]);
                if h > most {
                    most = h;
                    best = c;
                }
            }
        } else if count > 1 {
            let mut best_d = u32::MAX;
            for &c in &bucket[..count] {
                let p = self.unit_pos(c);
                let d = approximate_distance(
                    i32::from(p.x) - i32::from(pos.x),
                    i32::from(p.y) - i32::from(pos.y),
                ) as u32;
                if d < best_d {
                    best_d = d;
                    best = c;
                }
            }
        }
        Some((best, prio))
    }

    /// The border query of half-size `max + 0x40` around the unit, keeping only the lowest
    /// priority bucket strictly below `ceiling` (combat-orders 1.2 step 4).
    fn acquisition_best_bucket(
        &mut self,
        unit: Slot,
        pos: crate::geom::Point,
        with_min_range: bool,
        max: u32,
        ceiling: u8,
    ) -> (Bucket, usize, u8) {
        if ceiling == 0 {
            return ([Slot::NONE; BUCKET_SIZE], 0, ceiling);
        }
        let u = &self.units[unit];
        let owner = u.player;
        let id = u.unit_id.0;
        let window_open = self.finder.generation_window_open();
        let holder = self.weapon_holder(unit);
        let holder_u = &self.units[holder];
        let has_ground_w = self.ground_weapon(holder) != NO_WEAPON;
        let has_air_w = units::AIR_WEAPON[holder_u.unit_id.index()] != NO_WEAPON;
        let special_attacker = matches!(id, 0x48 | 0x52 | 0x53 | 0x51 | 0x2d | 0x31 | 0x47);
        let disabled = is_disabled(u);
        if !window_open
            && (disabled
                || (!special_attacker && !has_ground_w && !has_air_w)
                || (id == 0x47 && u.ai != crate::ai::UnitAi::None))
        {
            return ([Slot::NONE; BUCKET_SIZE], 0, ceiling);
        }
        let half = (max + 0x40) as i16;
        let rect = Rect::new(
            pos.x.wrapping_sub(half),
            pos.y.wrapping_sub(half),
            pos.x.wrapping_add(half),
            pos.y.wrapping_add(half),
        );
        // Every candidate that is not an enemy is dropped, and the tests up to that one have no
        // effects, so only enemy owners in the attackable domain(s) need be looked at.
        let row = &self.players.alliances[usize::from(owner)];
        let mut enemies = 0xf000u16;
        for (q, &a) in row.iter().enumerate() {
            enemies |= u16::from(a == 0) << q;
        }
        let want_ground = if special_attacker {
            id != 0x47 || has_ground_w
        } else {
            has_ground_w
        };
        let want_air = if special_attacker {
            matches!(id, 0x48 | 0x52 | 0x2d | 0x31) || (id == 0x47 && has_air_w)
        } else {
            has_air_w
        };
        let active = if !window_open {
            let a = self
                .finder
                .may_hold_mask_domain(rect, enemies, want_ground, want_air);
            if a == 0 {
                #[cfg(debug_assertions)]
                self.assert_acquisition_scan_complete(unit, rect, 0);
                return ([Slot::NONE; BUCKET_SIZE], 0, ceiling);
            }
            a
        } else {
            enemies
        };
        let can_turn = self.units[holder].status_flags & status::CAN_TURN != 0;
        let is_lurker = !can_turn && self.units[holder].unit_id.0 == LURKER;
        let check_ai_ignore =
            self.units[unit].status_flags & status::FLYING == 0 && self.is_computer(owner);
        if window_open || is_lurker || check_ai_ignore {
            return self.acquisition_best_bucket_slow(
                unit,
                rect,
                enemies,
                with_min_range,
                max,
                ceiling,
            );
        }
        let min = if with_min_range {
            self.acquisition_min_range(unit)
        } else {
            0
        };
        let abox = self.attacker_box(unit);
        let owner_vis_bit = 1u32 << owner;
        let owner_det_bit = 1u32 << u32::from(owner.min(31));
        let want_mask = status::INVINCIBLE
            | if has_ground_w != has_air_w {
                status::FLYING
            } else {
                0
            };
        let want_val = if !has_ground_w { status::FLYING } else { 0 };
        let mut bucket = [Slot::NONE; BUCKET_SIZE];
        let mut best_prio = ceiling;
        let mut count = 0usize;
        let game: &Game = self;
        let bucket_ref = &mut bucket;
        let best_prio_ref = &mut best_prio;
        let count_ref = &mut count;
        game.finder
            .border_each_active_while(rect, active, move |c| {
                if c == unit {
                    return true;
                }
                let cu = &game.units[c];
                let cf = cu.status_flags;
                if !special_attacker
                    && (cf & want_mask != want_val
                        || (cf & status::INVISIBILITY != 0
                            && cu.detection_status & owner_det_bit == 0))
                {
                    debug_assert!(!game.can_attack_unit(unit, c, true));
                    return true;
                }
                if cu.player == 11 && !game.units_are_enemies(unit, c) {
                    return true;
                }
                debug_assert!(game.units_are_enemies(unit, c));
                let sprite = cu.flingy.sprite;
                if sprite.is_none() {
                    return true;
                }
                let sp = &game.sprites[sprite];
                if u32::from(sp.visibility) & owner_vis_bit == 0
                    || sp.flags & sprite_flags::HIDDEN != 0
                {
                    return true;
                }
                if special_attacker {
                    if !game.can_attack_unit(unit, c, true) {
                        return true;
                    }
                } else {
                    debug_assert!(game.can_attack_unit(unit, c, true));
                }
                let [l, t, r, b] = units::BOUNDS[cu.unit_id.index()].map(i32::from);
                let (cx, cy) = (i32::from(sp.pos.x), i32::from(sp.pos.y));
                let cbox = FinderBox {
                    left: cx - l,
                    top: cy - t,
                    right: cx + r,
                    bottom: cy + b,
                };
                let d = box_distance(abox, cbox);
                if (min != 0 && d <= min) || d > max {
                    return true;
                }
                if !can_turn {
                    let w = game.ground_weapon(holder);
                    if !game.target_in_attack_angle(holder, w, c) {
                        return true;
                    }
                }
                if *best_prio_ref == 0 && *count_ref != 0 {
                    let cid = cu.unit_id;
                    if cid.0 == 0x7d
                        || matches!(cid.0, 0x23 | 0x24 | 0x3b | 0x61)
                        || cf & status::COMPLETED == 0
                        || cf & status::CANNOT_ATTACK != 0
                        || units::SPECIAL_ABILITY_FLAGS[cid.index()] & special_ability::WORKER != 0
                    {
                        debug_assert!(game.target_priority(unit, c) > 0);
                        return true;
                    }
                }
                let p = game.target_priority(unit, c);
                if p < *best_prio_ref {
                    *best_prio_ref = p;
                    bucket_ref[0] = c;
                    *count_ref = 1;
                } else if p == *best_prio_ref && *count_ref != 0 && *count_ref < BUCKET_SIZE {
                    bucket_ref[*count_ref] = c;
                    *count_ref += 1;
                    if *best_prio_ref == 0 && *count_ref == BUCKET_SIZE {
                        return false;
                    }
                }
                true
            });
        #[cfg(debug_assertions)]
        self.assert_acquisition_scan_complete(unit, rect, active);
        (bucket, count, best_prio)
    }

    #[cold]
    #[inline(never)]
    fn acquisition_best_bucket_slow(
        &mut self,
        unit: Slot,
        rect: Rect,
        enemies: u16,
        with_min_range: bool,
        max: u32,
        ceiling: u8,
    ) -> (Bucket, usize, u8) {
        let mut bucket = [Slot::NONE; BUCKET_SIZE];
        let u = &self.units[unit];
        let owner = u.player;
        let id = u.unit_id.0;
        let window_open = self.finder.generation_window_open();
        let holder = self.weapon_holder(unit);
        let holder_u = &self.units[holder];
        let has_ground_w = self.ground_weapon(holder) != NO_WEAPON;
        let has_air_w = units::AIR_WEAPON[holder_u.unit_id.index()] != NO_WEAPON;
        let special_attacker = matches!(id, 0x48 | 0x52 | 0x53 | 0x51 | 0x2d | 0x31 | 0x47);
        let disabled = is_disabled(u);
        let min = if with_min_range {
            self.acquisition_min_range(unit)
        } else {
            0
        };
        let abox = self.attacker_box(unit);
        let owner_vis_bit = 1u32 << owner;
        let owner_det_bit = 1u32 << u32::from(owner.min(31));
        let can_turn = self.units[holder].status_flags & status::CAN_TURN != 0;
        let is_lurker = !can_turn && self.units[holder].unit_id.0 == LURKER;
        let check_ai_ignore =
            self.units[unit].status_flags & status::FLYING == 0 && self.is_computer(owner);

        let mut found = self.query.take();
        if window_open {
            self.finder.border_query(rect, &mut found);
        } else {
            self.finder.border_query_keyed(rect, enemies, &mut found);
            #[cfg(debug_assertions)]
            {
                // Without a buffer: a debug build's step must not allocate either.
                let mut kept = 0;
                self.finder.border_each(rect, |c| {
                    if found.get(kept) == Some(&c) {
                        kept += 1;
                    } else {
                        assert!(c == unit || !self.units_are_enemies(unit, c));
                    }
                });
                assert_eq!(kept, found.len());
            }
        }
        if found.is_empty() || disabled {
            found.clear();
            self.query.give(found);
            return (bucket, 0, ceiling);
        }
        let mut best_prio = ceiling;
        let mut count = 0usize;
        for &c in &found {
            if c == unit || !self.units_are_enemies(unit, c) {
                continue;
            }
            let cu = &self.units[c];
            let cf = cu.status_flags;
            if !special_attacker
                && (cf & status::INVINCIBLE != 0
                    || if cf & status::FLYING != 0 {
                        !has_air_w
                    } else {
                        !has_ground_w
                    }
                    || (cf & status::INVISIBILITY != 0 && cu.detection_status & owner_det_bit == 0))
            {
                continue;
            }
            let sprite = cu.flingy.sprite;
            if sprite.is_none() {
                continue;
            }
            let sp = &self.sprites[sprite];
            if u32::from(sp.visibility) & owner_vis_bit == 0 || sp.flags & sprite_flags::HIDDEN != 0
            {
                continue;
            }
            if special_attacker && !self.can_attack_unit(unit, c, true) {
                continue;
            }
            let [l, t, r, b] = units::BOUNDS[cu.unit_id.index()].map(i32::from);
            let (cx, cy) = (i32::from(sp.pos.x), i32::from(sp.pos.y));
            let cbox = FinderBox {
                left: cx - l,
                top: cy - t,
                right: cx + r,
                bottom: cy + b,
            };
            let d = box_distance(abox, cbox);
            if (min != 0 && d <= min) || d > max {
                continue;
            }
            if !can_turn {
                if is_lurker {
                    // `unit_target_in_attack_angle` turns a Lurker's facing byte toward the
                    // candidate and passes.
                    let (p, q) = (self.unit_pos(holder), self.unit_pos(c));
                    self.units[holder].flingy.facing = xy_direction(
                        i32::from(q.x) - i32::from(p.x),
                        i32::from(q.y) - i32::from(p.y),
                    );
                } else {
                    let w = self.ground_weapon(holder);
                    if !self.target_in_attack_angle(holder, w, c) {
                        continue;
                    }
                }
            }
            if check_ai_ignore && self.ai_should_ignore_target(unit, c) {
                continue;
            }
            // When only priority 0 can enter the bucket, skip candidates that cannot reach 0.
            if best_prio == 0 && count != 0 {
                if count == BUCKET_SIZE && !is_lurker {
                    break;
                }
                let cid = self.units[c].unit_id;
                let cf = self.units[c].status_flags;
                if cid.0 == 0x7d
                    || matches!(cid.0, 0x23 | 0x24 | 0x3b | 0x61)
                    || cf & status::COMPLETED == 0
                    || cf & status::CANNOT_ATTACK != 0
                    || units::SPECIAL_ABILITY_FLAGS[cid.index()] & special_ability::WORKER != 0
                {
                    continue;
                }
            }
            let p = self.target_priority(unit, c);
            if p < best_prio {
                best_prio = p;
                bucket[0] = c;
                count = 1;
            } else if p == best_prio && count != 0 && count < BUCKET_SIZE {
                bucket[count] = c;
                count += 1;
                if best_prio == 0 && count == BUCKET_SIZE && !is_lurker {
                    break;
                }
            }
        }
        found.clear();
        self.query.give(found);
        (bucket, count, best_prio)
    }

    /// `pick_random_target(unit)`: the same search with no minimum range; in the
    /// first nonempty bucket one candidate, or with two or more a draw (source 0x13) picks.
    pub(crate) fn pick_random_target(&mut self, unit: Slot) -> Option<Slot> {
        let mut max = u32::from(self.acquisition_range_of(unit)) << 5;
        if self.units[unit].status_flags & status::IN_BUNKER != 0 {
            max += 0x40;
        }
        let pos = self.unit_pos(unit);
        let (bucket, count, _) = self.acquisition_best_bucket(unit, pos, false, max, BUCKETS as u8);
        if count == 0 {
            return None;
        }
        if count == 1 {
            return Some(bucket[0]);
        }
        let r = self.rng.draw();
        Some(bucket[(u32::from(r) % count as u32) as usize])
    }

    /// `unit_target_in_attack_angle(unit, w, target)`.
    fn target_in_attack_angle(&self, unit: Slot, w: u8, t: Slot) -> bool {
        let (p, q) = (self.unit_pos(unit), self.unit_pos(t));
        let dir = xy_direction(
            i32::from(q.x) - i32::from(p.x),
            i32::from(q.y) - i32::from(p.y),
        );
        let angle = weapons::ATTACK_ANGLE
            .get(usize::from(w))
            .copied()
            .unwrap_or(0);
        circular_distance(self.units[unit].flingy.facing, dir) <= angle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circular_distance_wraps() {
        assert_eq!(circular_distance(10, 250), 16);
        assert_eq!(circular_distance(250, 10), 16);
        assert_eq!(circular_distance(0, 128), 128);
    }

    #[test]
    fn a_point_one_past_the_right_edge_touches() {
        let b = FinderBox {
            left: 10,
            top: 10,
            right: 20,
            bottom: 20,
        };
        assert_eq!(box_point_distance(b, 21, 15), 0);
        assert_eq!(box_point_distance(b, 9, 15), 1);
    }
}
