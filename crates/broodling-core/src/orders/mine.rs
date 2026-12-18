//! Spider mines (`special-units.md` 1.2): the Vulture's Place Mine and the mine's own order up
//! to its burrow.

use crate::events::{Action, Refusal};
use crate::finder::{Origin, Rect};
use crate::flingy::{Target, flags as fl};
use crate::game::Game;
use crate::geom::{DIRECTION_VECTORS, Point};
use crate::list::Slot;
use crate::orders::build::position_in_range;
use crate::orders::id as order;
use crate::sprite::sprite_flags;
use crate::unit::{NOT_COMPUTED, status};
use broodling_rules::generated::{flingy, units};
use broodling_rules::iscript::Animation;
use broodling_rules::{SpriteId, UnitId};

const SPIDER_MINE: UnitId = UnitId(0x0d);
const SPIDER_MINES_TECH: u8 = 3;
/// The chase gives up beyond this box distance (0x240).
const CHASE_RANGE: i32 = 0x240;
/// The mine detonates within this box distance (0x1E).
const DETONATION_RANGE: i32 = 0x1e;

impl Game {
    /// 0x84 Place Mine (`order_place_mine`), gated.
    pub(super) fn order_place_mine(&mut self, unit: Slot) {
        if self.units[unit].order_state == 0 {
            // A move a unit with AI refuses leaves the order in state 0.
            let t = self.units[unit].order_target.unit;
            if t.is_some() {
                if self.set_unit_move_target_unit(unit, t) {
                    self.units[unit].order_target.pos = self.unit_pos(t);
                    self.units[unit].order_state = 1;
                }
            } else {
                let p = self.units[unit].order_target.pos;
                if self.set_unit_move_target_position(unit, p) {
                    self.units[unit].order_state = 1;
                }
            }
            return;
        }
        let player = self.units[unit].player;
        let allowed = self.tech_use_not_refused(SPIDER_MINES_TECH, player, unit);
        if !allowed || self.reached(unit) == 2 {
            if self.events_enabled() {
                let reason = if allowed {
                    Refusal::Stuck
                } else {
                    self.check_refusal(Action::Use(SPIDER_MINES_TECH), player, unit)
                };
                self.event_cast_refused(unit, reason);
            }
            return self.begin_next_queued_or_idle_order(unit);
        }
        let target = self.units[unit].order_target.pos;
        if !position_in_range(self.units[unit].flingy.exact_position, target, 20) {
            // A unit with AI that stopped short gives up.
            if self.unit_ai(unit) != crate::ai::UnitAi::None && self.reached(unit) != 0 {
                return self.begin_next_queued_or_idle_order(unit);
            }
            return;
        }
        self.stop_moving_and_reset_target_waypoint(unit);
        let p = self.clamp_to_map(SPIDER_MINE, target);
        let Some(m) = self.create_unit(SPIDER_MINE, p.x, p.y, player) else {
            self.event_cast_refused(unit, Refusal::UnitLimit);
            return self.begin_next_queued_or_idle_order(unit);
        };
        self.event_created_by(m, unit);
        // No placement search: a mine may be laid on top of units.
        self.complete_unit_without_placement(m);
        let facing = self.units[unit].flingy.facing;
        self.set_unit_direction(m, facing);
        let u = &mut self.units[unit];
        u.mine_count = u.mine_count.wrapping_sub(1);
        self.begin_next_queued_or_idle_order(unit);
    }

    /// 0x14 Vulture Mine (`order_spider_mine`), gated: wait, burrow, search,
    /// unburrow, chase and detonate. Each state falls into the next unless it returns.
    pub(super) fn order_spider_mine(&mut self, mine: Slot) {
        loop {
            match self.units[mine].order_state {
                0 => {
                    self.units[mine].cooldowns[0] = 60;
                    self.units[mine].order_state = 1;
                }
                1 => {
                    if self.units[mine].cooldowns[0] != 0 {
                        return;
                    }
                    self.unit_set_animation(mine, Animation::Burrow, true);
                    self.units[mine].status_flags |= status::NO_COLLIDE;
                    self.units[mine].order_state = 2;
                }
                2 => {
                    if !self.take_signal(mine, 4) {
                        return;
                    }
                    if self.units[mine].status_flags & status::HALLUCINATION == 0 {
                        self.hide_spider_mine(mine);
                        self.unit_burrow(mine);
                    }
                    self.units[mine].order_state = 3;
                }
                3 => {
                    let Some(t) = self.find_spider_mine_target(mine) else {
                        return;
                    };
                    self.units[mine].order_target.unit = t;
                    self.units.note_ref(t);
                    self.unit_set_animation(mine, Animation::UnBurrow, true);
                    let sprite = self.units[mine].flingy.sprite;
                    self.sprites[sprite].flags &= !sprite_flags::BURROWED;
                    self.set_secondary_order(mine, order::NOTHING);
                    self.units[mine].order_state = 4;
                }
                4 => {
                    if !self.take_signal(mine, 4) {
                        return;
                    }
                    let sprite = self.units[mine].flingy.sprite;
                    let elevation = units::ELEVATION_LEVEL[self.units[mine].unit_id.index()];
                    self.set_sprite_elevation(sprite, elevation);
                    self.units[mine].status_flags &= !status::NO_COLLIDE;
                    let t = self.units[mine].order_target.unit;
                    if t.is_none() {
                        self.units[mine].order_state = 1;
                        return;
                    }
                    self.set_move_target_to_intercept(mine, t);
                    self.units[mine].order_state = 5;
                    return;
                }
                5 => {
                    self.reveal_spider_mine(mine);
                    let t = self.units[mine].order_target.unit;
                    if t.is_none() || !self.units_within(mine, t, CHASE_RANGE) {
                        self.stop_moving(mine);
                        self.units[mine].order_state = 1;
                        return;
                    }
                    self.set_move_target_to_intercept(mine, t);
                    if !self.units_within(mine, t, DETONATION_RANGE) {
                        if self.reached(mine) == 2 {
                            self.stop_moving(mine);
                            self.units[mine].order_state = 1;
                        }
                        return;
                    }
                    let pos = self.unit_pos(mine);
                    let u = &mut self.units[mine];
                    u.order_target = Target {
                        pos,
                        unit: Slot::NONE,
                    };
                    self.unit_set_animation(mine, Animation::SpecialState1, true);
                    self.units[mine].order_state = 6;
                }
                6 => {
                    // The signal is tested, not cleared: the dying mine keeps it.
                    if self.units[mine].flingy.order_signal & 1 != 0 {
                        self.kill_unit(mine);
                    }
                    return;
                }
                _ => return,
            }
        }
    }

    /// Test and clear an order signal bit.
    pub(super) fn take_signal(&mut self, unit: Slot, bit: u8) -> bool {
        let f = &mut self.units[unit].flingy;
        let set = f.order_signal & bit != 0;
        f.order_signal &= !bit;
        set
    }

    /// `hide_spider_mine`: burrowed with no cloak upkeep, the burrowed sprite at
    /// elevation 1.
    pub(crate) fn hide_spider_mine(&mut self, mine: Slot) {
        self.reset_unit_movement(mine);
        self.units[mine].status_flags |= status::BURROWED | status::PASSIVELY_CLOAKED;
        let sprite = self.units[mine].flingy.sprite;
        let lurker = self.units[mine].unit_id.0 == 0x67;
        let s = &mut self.sprites[sprite];
        s.flags |= sprite_flags::BURROWED;
        s.id = SpriteId(if lurker { 0x1f8 } else { 0x12c });
        self.set_sprite_elevation(sprite, 1);
    }

    /// `reveal_spider_mine`: burrowed and upkeep flags cleared, the flingy's
    /// sprite id back.
    fn reveal_spider_mine(&mut self, mine: Slot) {
        self.reset_unit_movement(mine);
        self.units[mine].status_flags &= !(status::BURROWED | status::PASSIVELY_CLOAKED);
        let fid = units::FLINGY[self.units[mine].unit_id.index()];
        let sprite = self.units[mine].flingy.sprite;
        self.sprites[sprite].id = SpriteId(flingy::SPRITE[usize::from(fid)]);
    }

    /// `unit_burrow`: cloaked at once, with the Cloak secondary order and its
    /// detection to be computed; `update_cloak_state` is not called.
    fn unit_burrow(&mut self, unit: Slot) {
        self.add_invisibility_effect(unit);
        self.units[unit].secondary_order_wait = 0;
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.set_unit_images_draw_function(sprite, 3, 0, 0);
        }
        self.units[unit].status_flags |= status::INVISIBILITY;
        self.set_secondary_order(unit, order::CLOAK);
        self.units[unit].detection_status = NOT_COMPUTED;
    }

    /// `find_spider_mine_target`: the nearest valid enemy within the mine's
    /// acquisition range (`find_nearest_unit_around_unit`, `unit-finder.md` 4.4).
    fn find_spider_mine_target(&mut self, mine: Slot) -> Option<Slot> {
        if self.units[mine].status_flags & crate::unit::status::CANNOT_ATTACK != 0 {
            return None;
        }
        let acq = units::TARGET_ACQUISITION_RANGE[self.units[mine].unit_id.index()];
        let r = (u16::from(acq) << 5) as i16;
        let p = self.unit_pos(mine);
        let area = Rect::new(
            p.x.wrapping_sub(r),
            p.y.wrapping_sub(r),
            p.x.wrapping_add(r),
            p.y.wrapping_add(r),
        );
        let origin = Origin {
            x: p.x,
            y: p.y,
            unit: Some(mine),
        };
        // The walk crosses every unit in a strip of the map; the few near the mine are listed
        // and the walk replayed over them.
        let mut near = self.query.take();
        let pos = |u: Slot| {
            let q = self.unit_pos(u);
            (q.x, q.y)
        };
        let accept = |c: Slot| self.valid_mine_target(mine, c);
        let extent = self.finder.extent();
        let listed = !self.finder.generation_window_open()
            && self
                .finder
                .nearest_candidates(origin, area, |u| near.push(u));
        let found = if listed {
            debug_assert!(self.finder_extent_holds());
            let found =
                self.finder
                    .nearest_among(origin, area, pos, near.iter().copied(), extent, accept);
            debug_assert_eq!(found, self.finder.nearest(origin, area, pos, accept));
            found
        } else {
            self.finder.nearest(origin, area, pos, accept)
        };
        near.clear();
        self.query.give(near);
        found
    }

    /// `is_valid_spider_mine_target`: an enemy ground unit, not invincible, not a
    /// landed building, and not of a type whose units.dat movement flags are 0xC1 (workers,
    /// Vultures, archons, mines).
    fn valid_mine_target(&self, mine: Slot, c: Slot) -> bool {
        let u = &self.units[c];
        self.units_are_enemies(mine, c)
            && u.status_flags & (status::INVINCIBLE | status::FLYING | status::GROUNDED_BUILDING)
                == 0
            && units::UNKNOWN_0[u.unit_id.index()] != 0xc1
    }

    /// `set_flingy_move_target_to_intercept(u, t)`: toward where `t` will be.
    pub(crate) fn set_move_target_to_intercept(&mut self, u: Slot, t: Slot) {
        let s = (self.units[u].flingy.top_speed as i32).wrapping_mul(2) >> 8;
        let tf = self.units[t].flingy;
        let tpos = self.unit_pos(t);
        let p = if tf.move_target.pos == tf.position || s <= 0 {
            tpos
        } else if tf.flags & fl::COASTING != 0 {
            tf.move_target.pos
        } else {
            let upos = self.unit_pos(u);
            let dist = intercept_distance(
                i32::from(tpos.x) - i32::from(upos.x),
                i32::from(tpos.y) - i32::from(upos.y),
            );
            let time = dist / s;
            let v = if self.units[u].flingy.movement_type == 2 {
                tf.top_speed as i32
            } else {
                (tf.next_speed + i32::from(tf.acceleration) * time / 2).min(tf.top_speed as i32)
            };
            let d = v.wrapping_mul(time);
            let (vx, vy) = DIRECTION_VECTORS[usize::from(tf.movement_direction)];
            let (mw, mh) = self.map_size_i32();
            let x = i32::from(tpos.x) + ((vx.wrapping_mul(d) >> 8) >> 8);
            let y = i32::from(tpos.y) + ((vy.wrapping_mul(d) >> 8) >> 8);
            let clamp = |v: i32, size: i32| {
                if v < 0 {
                    0
                } else if v >= size {
                    size - 1
                } else {
                    v
                }
            };
            Point::new(clamp(x, mw) as i16, clamp(y, mh) as i16)
        };
        // `set_flingy_move_target_and_waypoints`: each part only if it changes.
        self.set_flingy_move_target(u, p);
        self.set_facing_target(u, p);
    }
}

/// The distance estimate of the intercept, with `M` and `m` the larger and smaller
/// of `|dx|`, `|dy|` and `w = m / 2 + m`.
fn intercept_distance(dx: i32, dy: i32) -> i32 {
    let (a, b) = (dx.wrapping_abs(), dy.wrapping_abs());
    let (big, small) = if a >= b { (a, b) } else { (b, a) };
    let w = (small >> 1) + small;
    if big >> 2 >= small {
        big + (big >> 5) + (w >> 7)
    } else {
        big + (w >> 2) + (w >> 5) + (w >> 7) - (big >> 7)
    }
}

#[cfg(test)]
mod tests {
    use super::intercept_distance;

    #[test]
    fn the_intercept_estimate_has_two_regimes() {
        // M = 100, m = 10, w = 15: M >> 2 >= m, so 100 + 3 + 0.
        assert_eq!(intercept_distance(100, -10), 103);
        // M = 100, m = 60, w = 90: 100 + 22 + 2 + 0 - 0.
        assert_eq!(intercept_distance(-60, 100), 124);
    }

    /// A Scarab at (262, 580) intercepting an SCV moving right at (171, 338) and then
    /// (175, 338), giving times 280 / 32 = 8 and 278 / 16 = 17.
    #[test]
    fn a_scarab_intercepts_with_the_same_estimate() {
        assert_eq!(intercept_distance(171 - 262, 338 - 580), 280);
        assert_eq!(intercept_distance(175 - 262, 338 - 580), 278);
    }
}
