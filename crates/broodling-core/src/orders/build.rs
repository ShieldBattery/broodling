//! Terran construction (`construction.md` 1.3.1 to 1.3.3): the SCV's Build order, the
//! building's Build Self and the SCV's Constructing loop with its wander and its draws.

use super::{QueuedOrder, id};
use crate::events::{Action, Phase, Refusal, point};
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::{Point, approximate_distance, xy_direction};
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::unit::status;
use broodling_rules::generated::{units, weapons};
use broodling_rules::iscript::Animation;
use broodling_rules::{OrderId, UnitId};

/// Build Self (Terran) and Constructing.
const BUILD_SELF: OrderId = OrderId(0x2c);
const CONSTRUCTING: OrderId = OrderId(0x21);
const HARVEST: OrderId = OrderId(0x4f);
/// An empty build queue slot.
const NO_UNIT: u16 = 0xe4;
const REFINERY: u16 = 0x6e;
/// How near the wander point counts as arrived, and how far toward the building the SCV's
/// order target then moves.
const WANDER_RANGE: i32 = 20;

/// `unit_position_in_range(unit, r, p)`: the distance from the exact position to
/// `p` in 1/256 pixels, shifted back, at most `r`.
pub(crate) fn position_in_range(exact: (i32, i32), p: Point, r: i32) -> bool {
    let dx = exact.0.wrapping_sub(i32::from(p.x) << 8);
    let dy = exact.1.wrapping_sub(i32::from(p.y) << 8);
    approximate_distance(dx, dy) >> 8 <= r
}

/// `k * M / 5` as the binary computes it: unsigned 32-bit, compared with the signed hp.
fn hp_milestone(k: u32, max: i32) -> i64 {
    i64::from(k.wrapping_mul(max as u32) / 5)
}

impl Game {
    /// 0x1E SCV Build (`order_scv_build`), every frame.
    pub(super) fn order_scv_build(&mut self, scv: Slot) {
        self.ai_builder_gathering(scv);
        if self.units[scv].order_state == 0 {
            let t = self.units[scv].order_target.unit;
            if t.is_some() {
                self.units[scv].order_target.pos = self.unit_pos(t);
            }
            let p = self.units[scv].order_target.pos;
            // Each step of 0x1E and 0x21 waits on its move target being set.
            if self.set_unit_move_target_position(scv, p) {
                self.units[scv].order_state = 1;
            }
            return;
        }
        match self.reached(scv) {
            0 => {}
            2 => {
                let u = &self.units[scv];
                let (ty, site) = (
                    UnitId(u.build_queue[usize::from(u.current_build_slot)]),
                    u.order_target.pos,
                );
                let action = Action::Build(ty.0);
                self.event_refused(scv, action, point(site), Phase::Arrival, Refusal::Stuck);
                self.begin_next_queued_or_idle_order(scv)
            }
            _ => self.scv_arrived(scv),
        }
    }

    /// 0x1E state 1 at the move target: range, cost, placement, then the building.
    fn scv_arrived(&mut self, scv: Slot) {
        let u = &self.units[scv];
        let target = u.order_target.pos;
        let player = u.player;
        let ty = UnitId(u.build_queue[usize::from(u.current_build_slot)]);
        let (action, site) = (Action::Build(ty.0), point(target));
        if !position_in_range(u.flingy.exact_position, target, 128) {
            self.event_refused(scv, action, site, Phase::Arrival, Refusal::OutOfRange);
            return self.begin_next_queued_or_idle_order(scv);
        }
        if !self.can_afford_queued(player, ty) {
            self.event_unaffordable(scv, ty, site, Phase::Arrival);
            return self.begin_next_queued_or_idle_order(scv);
        }
        let [pw, ph] = units::PLACEBOX_SIZE[ty.index()].map(i32::from);
        let tx = ((i32::from(target.x) - pw / 2) / 32) as i16;
        let ty_tile = ((i32::from(target.y) - ph / 2) / 32) as i16;
        let code = self.placement_state(scv, player, tx, ty_tile, ty, true);
        if code != 0 {
            let reason = Refusal::Placement(code);
            self.event_refused(scv, action, site, Phase::Arrival, reason);
            return self.begin_next_queued_or_idle_order(scv);
        }
        self.spend_unit_cost(player, ty);
        self.units[scv].status_flags &= !status::GROUND_UNIT;
        self.raise_sprite(scv);
        if self.units[scv].order_queue.is_empty() {
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[scv].unit_id.index()]);
            for o in [id::RESET_COLLISION, idle] {
                self.append_order(scv, untargeted(o));
            }
        } else {
            self.prepend_order(scv, id::RESET_COLLISION, Target::default());
        }
        let building = if ty.0 == REFINERY {
            self.build_refinery(scv, ty)
        } else {
            self.create_unit(ty, target.x, target.y, player)
        };
        let u = &mut self.units[scv];
        u.build_queue[usize::from(u.current_build_slot)] = NO_UNIT;
        let Some(b) = building else {
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[scv].unit_id.index()]);
            return self.issue_immediate_order_without_target(scv, idle);
        };
        self.units[b].connected = scv;
        self.units.note_ref(scv);
        self.event_construction(scv, b, ty);
        let u = &mut self.units[scv];
        u.order = CONSTRUCTING;
        u.order_state = 3;
        u.order_target.unit = b;
        self.units.note_ref(b);
        self.issue_immediate_order_without_target(b, BUILD_SELF);
        self.add_building_ai(scv, b);
    }

    /// The builder's sprite one elevation above its type's.
    fn raise_sprite(&mut self, unit: Slot) {
        let e = units::ELEVATION_LEVEL[self.units[unit].unit_id.index()];
        let sprite = self.units[unit].flingy.sprite;
        self.set_sprite_elevation(sprite, e.wrapping_add(1));
    }

    /// 0x2C Build Self, Terran (`order_terran_build_self`), every frame.
    pub(super) fn order_terran_build_self(&mut self, b: Slot) {
        let u = &self.units[b];
        let max = self.unit_hit_points(u.unit_id.index());
        let hp = i64::from(u.flingy.hp);
        match u.order_state {
            0 if hp > hp_milestone(1, max) => self.units[b].order_state = 1,
            1 => {
                self.unit_set_animation(b, Animation::SpecialState1, true);
                self.units[b].order_state = 2;
            }
            2 if hp > hp_milestone(2, max) => self.units[b].order_state = 3,
            3 => {
                self.unit_set_animation(b, Animation::SpecialState2, true);
                self.units[b].order_state = 4;
            }
            4 if hp > hp_milestone(3, max) => self.units[b].order_state = 5,
            5 => {
                self.switch_construction_image(b, false);
                self.unit_set_animation(b, Animation::AlmostBuilt, true);
                self.units[b].order_state = 6;
            }
            6 if hp > hp_milestone(4, max) => {
                self.issue_immediate_order_without_target(b, id::NOTHING);
            }
            _ => {}
        }
    }

    /// 0x21 Constructing (`order_constructing_building`), every frame.
    pub(super) fn order_constructing(&mut self, scv: Slot) {
        let b = self.units[scv].order_target.unit;
        if b.is_none() || self.units[b].status_flags & status::COMPLETED != 0 {
            return self.construction_done(scv, b);
        }
        match self.units[scv].order_state {
            0 => {
                if self.set_unit_move_target_unit(scv, b) {
                    self.units[scv].order_state = 2;
                    self.constructing_claim(scv, b);
                }
            }
            2 => self.constructing_claim(scv, b),
            3 => {
                if self.at_move_target(scv) {
                    self.units[scv].order_state = 4;
                }
            }
            4 => {
                if self.wander(scv, b) {
                    self.units[scv].order_state = 5;
                    self.construction_progress(scv, b);
                }
            }
            5 => {
                self.units[scv].order_state = 6;
                self.construction_progress(scv, b);
            }
            6 => {
                let t = self.units[scv].order_target.pos;
                if position_in_range(self.units[scv].flingy.exact_position, t, WANDER_RANGE) {
                    self.stop_moving(scv);
                    let bpos = self.unit_pos(b);
                    self.set_facing_target(scv, bpos);
                    let pos = self.units[scv].flingy.position;
                    let d = xy_direction(
                        i32::from(bpos.x) - i32::from(pos.x),
                        i32::from(bpos.y) - i32::from(pos.y),
                    );
                    let o = super::gather::direction_offset(d, WANDER_RANGE);
                    self.units[scv].order_target.pos =
                        Point::new(pos.x.wrapping_add(o.x), pos.y.wrapping_add(o.y));
                    self.units[scv].order_state = 7;
                }
                self.construction_progress(scv, b);
            }
            7 => {
                if self.faces_target(scv) {
                    let r = self.rng.draw();
                    self.units[scv].order_timer.0 = ((r & 0x3f) + 30) as u8;
                    self.unit_set_animation(scv, Animation::AlmostBuilt, true);
                    self.units[scv].order_state = 8;
                }
                self.construction_progress(scv, b);
            }
            8 => {
                if self.units[scv].order_timer.0 == 0 {
                    self.unit_set_animation(scv, Animation::GndAttkToIdle, true);
                    self.units[scv].order_state = 4;
                }
                self.construction_progress(scv, b);
            }
            _ => self.construction_progress(scv, b),
        }
    }

    /// 0x21 state 2: at the building, claim it unless another SCV is building it.
    fn constructing_claim(&mut self, scv: Slot, b: Slot) {
        match self.reached(scv) {
            0 => {}
            2 => self.begin_next_queued_or_idle_order(scv),
            _ => {
                let r = self.units[b].connected;
                if r.is_none() || r == scv || self.units[r].order_target.unit != b {
                    self.units[b].connected = scv;
                    self.units.note_ref(scv);
                    self.units[scv].status_flags &= !status::GROUND_UNIT;
                    self.raise_sprite(scv);
                    let idle = OrderId(units::RETURN_TO_IDLE[self.units[scv].unit_id.index()]);
                    for o in [id::RESET_COLLISION, idle] {
                        self.prepare_issue_order(scv, o, Target::default(), NO_FOW, false);
                    }
                    let p = self.unit_pos(b);
                    if self.set_unit_move_target_position(scv, p) {
                        self.units[scv].order_state = 3;
                    }
                } else {
                    self.begin_next_queued_or_idle_order(scv);
                }
            }
        }
    }

    /// The wander point (state 4): a random point over the building's sprite box, or over the
    /// inner box if the first is blocked for the SCV; two or four draws (source 9). True when
    /// the move target is set.
    fn wander(&mut self, scv: Slot, b: Slot) -> bool {
        let bpos = self.unit_pos(b);
        // The building's sprite's width and height bytes (`sprites.md` 2).
        let (sw, sh) = crate::sprite::unit_sprite_size(self.units[b].unit_id);
        let (sw, sh) = (i32::from(sw), i32::from(sh));
        let [pw, ph] = units::PLACEBOX_SIZE[self.units[b].unit_id.index()].map(i32::from);
        let [l, t, r, bo] = units::BOUNDS[self.units[scv].unit_id.index()].map(i32::from);
        let (bx, by) = (i32::from(bpos.x), i32::from(bpos.y));
        let w16 = |v: i32| i32::from(v as i16);
        let sx0 = w16(bx - (sw >> 1));
        let sx1 = w16(sx0 + sw - 1);
        let sy0 = w16(by - (sh >> 1));
        let sy1 = w16(sy0 + sh - 1);
        let px0 = w16(bx - pw / 2);
        let px1 = w16(px0 + pw - 1);
        let py0 = w16(by - ph / 2);
        let py1 = w16(py0 + ph - 1);
        let id = self.units[scv].unit_id;
        let x = self.rng.draw_range(sx0, sx1);
        let y = self.rng.draw_range(sy0, sy1);
        let mut target = self.clamp_type_to_map(id, Point::new(x as i16, y as i16));
        self.units[scv].order_target.pos = target;
        let pos = self.unit_pos(scv);
        let delta = (target.x.wrapping_sub(pos.x), target.y.wrapping_sub(pos.y));
        // `unit_pathing_blocks_movement_delta` itself, not the movement wrapper that sends
        // non-ground units to the map-bounds test: the SCV has lost its ground flag here, yet
        // its clearance rect is refreshed.
        if self.pathing_blocks_delta(scv, delta) {
            let ix0 = w16(px0 + l + 1).max(sx0);
            let ix1 = w16(px1 - r - 1).min(sx1);
            let iy0 = w16(py0 + t + 1).max(sy0);
            let iy1 = w16(py1 - bo - 1).min(sy1);
            let x = self.rng.draw_range(ix0, ix1);
            let y = self.rng.draw_range(iy0, iy1);
            target = self.clamp_type_to_map(id, Point::new(x as i16, y as i16));
            self.units[scv].order_target.pos = target;
        }
        self.set_unit_move_target_position(scv, target)
    }

    /// `clamp_unit_type_position_to_map_bounds`: the move-target clamp of the type.
    fn clamp_type_to_map(&self, id: UnitId, p: Point) -> Point {
        let [l, t, r, b] = units::BOUNDS[id.index()].map(i32::from);
        let (mw, mh) = self.map_size_i32();
        let x = i32::from(p.x).max(l).min(mw - r - 1);
        let y = i32::from(p.y).max(t).min(mh - b - 33);
        Point::new(x as i16, y as i16)
    }

    /// State 7's turn test: the facing target is the position, or the facing is within the
    /// ground weapon's attack angle of the direction to it.
    pub(super) fn faces_target(&self, scv: Slot) -> bool {
        let f = &self.units[scv].flingy;
        if f.facing_target == f.position {
            return true;
        }
        let want = xy_direction(
            i32::from(f.facing_target.x) - i32::from(f.position.x),
            i32::from(f.facing_target.y) - i32::from(f.position.y),
        );
        let d = f.facing.wrapping_sub(want);
        let w = units::GROUND_WEAPON[self.units[scv].unit_id.index()];
        let angle = weapons::ATTACK_ANGLE
            .get(usize::from(w))
            .copied()
            .unwrap_or(0);
        d.min(0u8.wrapping_sub(d)) <= angle
    }

    /// Progress (`complete_building_construction`): `step_train(B, gain, false)`;
    /// a completed building ends the order.
    fn construction_progress(&mut self, scv: Slot, b: Slot) {
        let max = self.unit_hit_points(self.units[b].unit_id.index());
        let gain = i32::from(self.effective_build_gain(self.units[b].build_gain.0));
        let step = self.build_time_step();
        let u = &mut self.units[b];
        u.flingy.hp = u.flingy.hp.wrapping_add(gain).min(max);
        if u.remaining_build_time != 0 {
            u.remaining_build_time = u.remaining_build_time.saturating_sub(step);
            return;
        }
        self.complete_unit_without_placement(b);
        if matches!(self.units[b].unit_id.0, 0x6a | 0x71 | 0x72 | 0x74)
            && let Some(a) = self.find_matching_addon(b)
        {
            self.link_building_to_addon(b, a);
        }
        if self.units[b].status_flags & status::COMPLETED != 0 {
            self.construction_done(scv, b);
        }
    }

    /// The done path: WalkingToIdle; the building forgets its SCV; harvest a gas building or a
    /// mineral field, else the next order.
    fn construction_done(&mut self, scv: Slot, b: Slot) {
        self.unit_set_animation(scv, Animation::WalkingToIdle, true);
        if b.is_none() {
            return self.begin_next_queued_or_idle_order(scv);
        }
        self.units[b].connected = Slot::NONE;
        let harvest = (self.is_gas_building_for(b, scv)
            && self.units[b].status_flags & status::COMPLETED != 0)
            || crate::command::is_mineral_field(self.units[b].unit_id.0);
        if harvest {
            let pos = self.unit_pos(b);
            self.issue_immediate_order(scv, HARVEST, Target { pos, unit: b }, NO_FOW);
        } else {
            self.begin_next_queued_or_idle_order(scv);
        }
    }
}

fn untargeted(order: OrderId) -> QueuedOrder {
    QueuedOrder {
        order,
        fow: NO_FOW,
        target: Target::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_is_measured_from_the_exact_position() {
        let exact = (100 << 8, 100 << 8);
        assert!(position_in_range(exact, Point::new(228, 100), 128));
        assert!(!position_in_range(exact, Point::new(229, 100), 128));
    }

    #[test]
    fn milestones_are_unsigned_fifths() {
        // A Supply Depot's 500 hp in 1/256.
        let m = 500 * 256;
        assert_eq!(hp_milestone(1, m), 25600);
        assert_eq!(hp_milestone(4, m), 102400);
    }
}
