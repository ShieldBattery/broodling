//! The per-behaviour part of bullet creation (`weapons.md` 1.4 steps 3 and 6): launch spin, the
//! miss roll and where each behaviour starts.

use super::spread_offset;
use crate::game::{Game, Inexact};
use crate::geom::{DIRECTION_VECTORS, Point};
use crate::list::Slot;
use crate::terrain::flags::bit;
use crate::unit::status;
use crate::vision::Elevation;
use broodling_rules::WeaponId;
use broodling_rules::generated::{units, weapons};

/// units.dat special ability flag 0x1: a building.
const BUILDING: u32 = 0x1;
/// The Dark Swarm unit.
const DARK_SWARM: usize = 0xca;
/// How far a missed bullet is pulled back along the firing direction, in pixels.
const MISS_PULL: i32 = 30;

/// `(dirvec[d] * length) >> 8` per axis, signed, arithmetic shift.
fn along(direction: u8, length: i32) -> (i32, i32) {
    let (vx, vy) = DIRECTION_VECTORS[usize::from(direction)];
    (vx.wrapping_mul(length) >> 8, vy.wrapping_mul(length) >> 8)
}

/// `p - along(direction, 30)`, each axis wrapped to 16 bits as the game stores it.
fn pulled_back(p: Point, direction: u8) -> Point {
    let (dx, dy) = along(direction, MISS_PULL);
    Point {
        x: (i32::from(p.x) - dx) as i16,
        y: (i32::from(p.y) - dy) as i16,
    }
}

const fn elevation_rank(e: Elevation) -> u8 {
    match e {
        Elevation::Low => 0,
        Elevation::Middle => 1,
        Elevation::High => 2,
    }
}

impl Game {
    /// Launch spin (1.4 step 3): the side alternates for consecutive bullets from one spawner,
    /// else one draw picks it; side 1 adds the spin to the movement direction, side 0 subtracts
    /// it, and the facing follows. Velocity is not recomputed.
    pub(super) fn apply_launch_spin(&mut self, bullet: Slot, w: WeaponId, firing: Slot) {
        let spin = weapons::LAUNCH_SPIN[w.index()];
        if spin == 0 {
            return;
        }
        let side = if self.bullets.last_spawner == firing {
            self.bullets.last_side ^ 1
        } else {
            (self.rng.draw_from(crate::rng::source::LAUNCH_SPIN) & 1) as u8
        };
        self.bullets.last_spawner = firing;
        self.bullets.last_side = side;
        let f = &mut self.bullets[bullet].flingy;
        f.movement_direction = if side == 1 {
            f.movement_direction.wrapping_add(spin)
        } else {
            f.movement_direction.wrapping_sub(spin)
        };
        f.facing = f.movement_direction;
    }

    /// The behaviour's creation step (1.4 step 6). `direction` is the creation direction (the
    /// firing unit's facing, before spin); `firing` the unit that fired.
    pub(super) fn bullet_behaviour_on_create(
        &mut self,
        bullet: Slot,
        w: WeaponId,
        direction: u8,
        firing: Slot,
    ) {
        match weapons::BULLET_TYPE[w.index()] {
            b @ (0 | 1 | 7) => {
                if b == 7 {
                    self.bullets[bullet].bounces_remaining = 3;
                }
                if self.bullet_misses(bullet) {
                    let r = &mut self.bullets[bullet];
                    r.flags |= 0x1;
                    r.target.pos = pulled_back(r.target.pos, direction);
                }
                let r = &mut self.bullets[bullet];
                let p = r.target.pos;
                r.flingy.set_move_target(p);
            }
            2 | 4 => {
                if self.bullet_misses(bullet) {
                    self.bullets[bullet].flags |= 0x1;
                    let sprite = self.bullets[bullet].flingy.sprite;
                    let p = pulled_back(self.sprites[sprite].pos, direction);
                    self.set_bullet_position(bullet, p);
                }
            }
            3 => {
                let p = self.bullets[bullet].target.pos;
                self.set_bullet_position(bullet, p);
            }
            5 => {}
            6 => {
                let parent = self.bullets[bullet].parent;
                if parent.is_some() {
                    self.units[parent].status_flags |= crate::death::SELF_DESTRUCTED;
                    self.kill_without_death_animation(parent);
                }
            }
            8 => {
                let i = self.units[firing].spread_index;
                let (dx, dy) = spread_offset(i);
                let r = &mut self.bullets[bullet];
                r.spread_seed = i;
                r.target.pos.x = r.target.pos.x.wrapping_sub(dx as i16);
                r.target.pos.y = r.target.pos.y.wrapping_sub(dy as i16);
                let p = r.target.pos;
                r.flingy.set_move_target(p);
                let next = i.wrapping_add(1);
                self.units[firing].spread_index = if spread_offset(next).0 == 0 { 0 } else { next };
            }
            9 => {
                let range = weapons::MAXIMUM_RANGE[w.index()] as i32;
                let facing = self.bullets[bullet].flingy.facing;
                let (vx, vy) = DIRECTION_VECTORS[usize::from(facing)];
                let len = range.wrapping_add(20).wrapping_shl(8);
                let (dx, dy) = (
                    (vx.wrapping_mul(len) >> 8) >> 8,
                    (vy.wrapping_mul(len) >> 8) >> 8,
                );
                let origin = self.unit_pos(firing);
                let p = Point {
                    x: (i32::from(origin.x) + dx) as i16,
                    y: (i32::from(origin.y) + dy) as i16,
                };
                let r = &mut self.bullets[bullet];
                r.target.pos = p;
                r.flingy.set_move_target(p);
            }
            _ => self.mark_inexact(Inexact::NonStock("a bullet behaviour above 9")),
        }
    }

    /// The miss roll: with a target unit and a parent, one draw; a miss when its low byte is at
    /// most the parent's miss chance against the target.
    fn bullet_misses(&mut self, bullet: Slot) -> bool {
        let b = &self.bullets[bullet];
        let (Some(target), Some(parent)) = (b.target.unit.get(), b.parent.get()) else {
            return false;
        };
        let r = self.rng.draw_from(crate::rng::source::MISS) & 0xff;
        r <= u16::from(self.miss_chance(parent, target))
    }

    /// `unit_attack_miss_chance`.
    pub(crate) fn miss_chance(&mut self, attacker: Slot, target: Slot) -> u8 {
        let c = self.cover_score(target);
        let air = |u: Slot| self.units[u].status_flags & status::FLYING != 0;
        if air(attacker) || air(target) {
            return c;
        }
        let height = |u: Slot| elevation_rank(self.elevation_at(self.unit_pos(u)));
        if height(attacker) >= height(target) {
            c
        } else {
            c.max(0x77)
        }
    }

    /// `unit_existing_cover_score`: 0 in the air; 0xFF for a non-building under a
    /// neutral Dark Swarm; 0x77 on a cover tile; else 0.
    pub(crate) fn cover_score(&mut self, target: Slot) -> u8 {
        let u = &self.units[target];
        if u.status_flags & status::FLYING != 0 {
            return 0;
        }
        let building = units::SPECIAL_ABILITY_FLAGS
            .get(u.unit_id.index())
            .is_some_and(|f| f & BUILDING != 0);
        if !building
            && self.players.completed.by_type[DARK_SWARM][11] != 0
            && self.dark_swarm_covers(target)
        {
            return 0xff;
        }
        let p = self.unit_pos(target);
        match self.world.tile_at(i32::from(p.x), i32::from(p.y)) {
            Some(i) if self.world.flags[i] & bit::COVER != 0 => 0x77,
            _ => 0,
        }
    }

    /// `find_first_unit_id_in_area`: the area query over the target's collision box finds a
    /// Dark Swarm.
    fn dark_swarm_covers(&mut self, target: Slot) -> bool {
        let b = self.unit_box(target);
        let rect =
            crate::finder::Rect::new(b.left as i16, b.top as i16, b.right as i16, b.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        let hit = found
            .iter()
            .any(|&u| self.units[u].unit_id.index() == DARK_SWARM);
        found.clear();
        self.query.give(found);
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_miss_pulls_back_thirty_pixels_against_the_direction() {
        // Facing down (128): the vector is (0, 256), so the point moves 30 up.
        assert_eq!(
            pulled_back(Point { x: 100, y: 100 }, 128),
            Point { x: 100, y: 70 }
        );
        assert_eq!(
            pulled_back(Point { x: 100, y: 100 }, 64),
            Point { x: 70, y: 100 }
        );
    }

    #[test]
    fn elevations_rank_low_to_high() {
        assert!(elevation_rank(Elevation::Low) < elevation_rank(Elevation::Middle));
        assert!(elevation_rank(Elevation::Middle) < elevation_rank(Elevation::High));
    }
}
