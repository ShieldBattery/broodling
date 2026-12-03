//! Splash (`weapons.md` 5.3, 5.4): the radial, enemy and nuclear explosions (effects 2, 3, 5),
//! the Lurker's spines with their hit ring, and the air splash (effect 0x18), each over the
//! bullet's position.
//!
//! Read from `do_missile_damage`, `apply_splash_damage_to_unit` (the
//! body of `splash_full` and `splash_air_secondary`), `splash_lurker` and
//! `collect_air_splash_target`; the Pole Star branch's independent reading of
//! effects 2 and 3 agrees with it.

use crate::finder::Rect;
use crate::game::Game;
use crate::geom::approximate_distance;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::{units, weapons};

const PSIONIC_STORM: usize = 0x54;
const SUBTERRANEAN_SPINES: usize = 0x6d;
const INTERCEPTOR: u16 = 0x49;
/// units.dat special ability flags the targeting test reads.
const BUILDING: u32 = 0x1;
const ORGANIC: u32 = 0x1_0000;
/// `unit_is_robotic`; 0x20000 is "requires creep".
const ROBOTIC: u32 = 0x4000;
const MECHANICAL: u32 = 0x4000_0000;

/// The lurker hit ring: 32 rows of 16 (lurker, unit) pairs, one row per frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LurkerRing {
    rows: [[(Slot, Slot); 16]; 32],
    row: u8,
    fill: u8,
}

impl Default for LurkerRing {
    fn default() -> Self {
        Self {
            rows: [[(Slot::NONE, Slot::NONE); 16]; 32],
            row: 0,
            fill: 0,
        }
    }
}

impl LurkerRing {
    /// A ring in a given state (state import).
    pub(crate) fn from_parts(rows: [[(Slot, Slot); 16]; 32], row: u8, fill: u8) -> Self {
        Self { rows, row, fill }
    }

    /// The rows, the current row and its fill.
    pub(crate) fn parts(&self) -> (&[[(Slot, Slot); 16]; 32], u8, u8) {
        (&self.rows, self.row, self.fill)
    }

    /// `advance_lurker_hit_tracking_frame`: the next row, emptied.
    pub(crate) fn advance(&mut self) {
        self.row = (self.row + 1) % 32;
        self.rows[usize::from(self.row)] = [(Slot::NONE, Slot::NONE); 16];
        self.fill = 0;
    }

    /// Whether the pair is anywhere in the ring; if not, it is recorded in the current row if
    /// that row has room. True when the hit may land.
    fn record(&mut self, lurker: Slot, unit: Slot) -> bool {
        if self.rows.iter().flatten().any(|&p| p == (lurker, unit)) {
            return false;
        }
        if self.fill != 16 {
            self.rows[usize::from(self.row)][usize::from(self.fill)] = (lurker, unit);
            self.fill += 1;
        }
        true
    }
}

/// Which pass of `apply_splash_damage_to_unit` runs: the full splash, or the air splash's
/// secondary pass (no inner hit; the target and Interceptors skipped).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Full,
    AirSecondary,
}

impl Game {
    /// `check_weapon_targeting_flags(u, w, u)` as splash calls it, on the unit
    /// itself, so the own-player flag 0x100 always passes.
    pub(crate) fn weapon_can_target(&self, w: usize, u: Slot) -> bool {
        let unit = &self.units[u];
        if w >= 0x82 || unit.status_flags & status::INVINCIBLE != 0 {
            return false;
        }
        let f = weapons::TARGET_FLAGS[w];
        let air = unit.status_flags & status::FLYING != 0;
        if f & if air { 0x1 } else { 0x2 } == 0 {
            return false;
        }
        let a = units::SPECIAL_ABILITY_FLAGS[unit.unit_id.index()];
        !((f & 0x4 != 0 && a & MECHANICAL == 0)
            || (f & 0x8 != 0 && a & ORGANIC == 0)
            || (f & 0x10 != 0 && a & BUILDING != 0)
            || (f & 0x20 != 0 && a & ROBOTIC != 0)
            || (f & 0x80 != 0 && a & (ORGANIC | MECHANICAL) == 0))
    }

    /// `bullet_is_within_distance_of_unit`: the gap from the point to the unit's
    /// collision box (right and bottom + 1), unsigned.
    fn point_within(&self, p: (i32, i32), u: Slot, r: u32) -> bool {
        let b = self.unit_box(u);
        let gap = |l: i32, right: i32, v: i32| {
            let g = v - (right + 1);
            if g >= 0 { g } else { (l - v).max(0) }
        };
        (approximate_distance(gap(b.left, b.right, p.0), gap(b.top, b.bottom, p.1)) as u32) <= r
    }

    /// The bullet's position and the `± outer` area query, in x-array order, into the splash
    /// buffer.
    fn splash_area(&mut self, bullet: Slot) -> ((i32, i32), Vec<Slot>) {
        let b = &self.bullets[bullet];
        let p = self.sprites[b.flingy.sprite].pos;
        let o = weapons::OUTER_SPLASH_RADIUS[b.weapon.index()] as i16;
        let rect = Rect::new(
            p.x.wrapping_sub(o),
            p.y.wrapping_sub(o),
            p.x.wrapping_add(o),
            p.y.wrapping_add(o),
        );
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        ((i32::from(p.x), i32::from(p.y)), found)
    }

    fn return_splash_area(&mut self, mut found: Vec<Slot>) {
        found.clear();
        self.query.give(found);
    }

    /// The tests every splash shares: not the parent, an enemy (or the target) for effects 3
    /// and 0x18 and the Lurker, a valid target of the weapon, and within `r`.
    fn splash_candidate(&self, bullet: Slot, at: (i32, i32), u: Slot, r: u32, storm: bool) -> bool {
        let b = &self.bullets[bullet];
        let w = b.weapon.index();
        if u == b.parent && !storm {
            return false;
        }
        let enemy_only = matches!(weapons::HIT_TYPE[w], 3 | 0x18) || w == SUBTERRANEAN_SPINES;
        if enemy_only && self.units[u].player == b.player && u != b.target.unit {
            return false;
        }
        self.weapon_can_target(w, u) && self.point_within(at, u, r)
    }

    /// Effects 2, 3 and 5: `splash_full` over the area, or `splash_lurker` for weapon 0x6D.
    pub(super) fn ground_splash(&mut self, bullet: Slot) {
        let (at, found) = self.splash_area(bullet);
        let spines = self.bullets[bullet].weapon.index() == SUBTERRANEAN_SPINES;
        for &u in &found {
            if spines {
                self.lurker_splash(bullet, at, u);
            } else {
                self.apply_splash(bullet, at, u, Pass::Full);
            }
        }
        self.return_splash_area(found);
    }

    /// `apply_splash_damage_to_unit`.
    fn apply_splash(&mut self, bullet: Slot, at: (i32, i32), u: Slot, pass: Pass) {
        let b = self.bullets[bullet];
        let w = b.weapon.index();
        let storm = w == PSIONIC_STORM;
        let outer = u32::from(weapons::OUTER_SPLASH_RADIUS[w]);
        if !self.splash_candidate(bullet, at, u, outer, storm) {
            return;
        }
        if storm {
            let e = &mut self.units[u].effects;
            if e.storm != 0 {
                return;
            }
            e.storm = 1;
        }
        let inner = u32::from(weapons::INNER_SPLASH_RADIUS[w]);
        if pass == Pass::Full && self.point_within(at, u, inner) {
            return self.hit_unit(u, bullet, 1);
        }
        if self.units[u].status_flags & status::BURROWED != 0 {
            return;
        }
        if pass == Pass::AirSecondary
            && (u == b.target.unit || self.units[u].unit_id.0 == INTERCEPTOR)
        {
            return;
        }
        let medium = u32::from(weapons::MEDIUM_SPLASH_RADIUS[w]);
        let divisor = if self.point_within(at, u, medium) {
            2
        } else {
            4
        };
        self.hit_unit(u, bullet, divisor);
    }

    /// `splash_lurker`: within inner only, burrowed units included, and a pair
    /// the ring already holds is not hit again.
    fn lurker_splash(&mut self, bullet: Slot, at: (i32, i32), u: Slot) {
        let inner = u32::from(weapons::INNER_SPLASH_RADIUS[SUBTERRANEAN_SPINES]);
        if !self.splash_candidate(bullet, at, u, inner, false) {
            return;
        }
        let parent = self.bullets[bullet].parent;
        if parent.is_some() && !self.lurker_ring.record(parent, u) {
            return;
        }
        self.hit_unit(u, bullet, 1);
    }

    /// Effect 0x18: one unit of the area is hit in full (the target, if it is within inner,
    /// else one picked at random, source 0x3A), then the rest of the area takes the secondary
    /// splash.
    pub(super) fn air_splash(&mut self, bullet: Slot) {
        let (at, found) = self.splash_area(bullet);
        let w = self.bullets[bullet].weapon.index();
        let (inner, outer) = (
            u32::from(weapons::INNER_SPLASH_RADIUS[w]),
            u32::from(weapons::OUTER_SPLASH_RADIUS[w]),
        );
        let target = self.bullets[bullet].target.unit;
        // `collect_air_splash_target`: the candidates in query order, until the target within
        // inner, which becomes the only one.
        let mut count = 0u32;
        let mut only = None;
        for &u in &found {
            if !self.splash_candidate(bullet, at, u, outer, false) {
                continue;
            }
            if u == target && self.point_within(at, u, inner) {
                only = Some(u);
                break;
            }
            count += 1;
        }
        let pick = match only {
            Some(u) => Some(u),
            None if count == 0 => None,
            None => {
                let n = if count == 1 {
                    0
                } else {
                    u32::from(self.rng.draw()) % count
                };
                found
                    .iter()
                    .copied()
                    .filter(|&u| self.splash_candidate(bullet, at, u, outer, false))
                    .nth(n as usize)
            }
        };
        if let Some(u) = pick {
            self.hit_unit(u, bullet, 1);
        }
        for &u in &found {
            self.apply_splash(bullet, at, u, Pass::AirSecondary);
        }
        self.return_splash_area(found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_holds_a_pair_for_32_frames_and_16_a_row() {
        let mut r = LurkerRing::default();
        let (l, u) = (Slot::new(1), Slot::new(2));
        assert!(r.record(l, u));
        assert!(!r.record(l, u));
        for _ in 0..31 {
            r.advance();
            assert!(!r.record(l, u));
        }
        r.advance();
        assert!(r.record(l, u), "its row was emptied");
        for i in 0..20 {
            assert!(
                r.record(l, Slot::new(10 + i)),
                "a full row still lets hits land"
            );
        }
        assert!(
            r.record(l, Slot::new(29)),
            "the 16th of the row was not recorded"
        );
    }
}
