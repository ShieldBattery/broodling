//! Nukes (`special-units.md` 1.12): the silo's Nuke Train (0x7C), the Ghost's Nuke Paint, Unit,
//! Ground and Track (0x7E, 0x7F, 0x80, 0x81), and the missile's Nuke Launch (0x7D).

use super::build::position_in_range;
use crate::events::Refusal;
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::{Point, xy_direction};
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::{OrderId, SpriteId};

const NUCLEAR_SILO: u16 = 0x6c;
const NUCLEAR_MISSILE: usize = 0x0e;
const NUKE_UNIT: OrderId = OrderId(0x7f);
const NUKE_GROUND: OrderId = OrderId(0x80);
const NUKE_LAUNCH: OrderId = OrderId(0x7d);
const NUKE_TRACK: OrderId = OrderId(0x81);
/// The target dot a tracking Ghost keeps.
const NUKE_DOT: SpriteId = SpriteId(0xe7);
/// The Ghost's button set while it tracks a nuke.
const TRACKING_BUTTONS: u16 = 0xed;
/// The missile's climb: frames, and the point at which it is out of sight.
const CLIMB_TIME: u8 = 90;
const CLIMB_SIGHT: u8 = 45;
/// The missile reappears this far above its target.
const DROP_HEIGHT: i32 = 320;
/// The missile detonates within this many pixels of its target.
const DETONATE_RANGE: i32 = 10;

impl Game {
    /// 0x7C Nuke Train (`order_nuke_train`), every frame. State 0 adopts the missile
    /// in training (the secondary target) and links it back; state 1 waits for it to complete,
    /// marks the silo ready, and goes back to state 0. A missile lost meanwhile also returns to
    /// state 0. A silo with AI then takes Computer AI (0x9C) at once.
    pub(super) fn order_nuke_train(&mut self, silo: Slot) {
        match self.units[silo].order_state {
            0 => {
                let nuke = self.units[silo].secondary_order_target.unit;
                if nuke.is_some() {
                    self.units[silo].building.silo_nuke = nuke;
                    self.units[nuke].connected = silo;
                    self.units.note_ref(silo);
                    self.units[silo].order_state = 1;
                }
            }
            1 => {
                let nuke = self.units[silo].building.silo_nuke;
                if nuke.is_none() {
                    self.units[silo].order_state = 0;
                } else if self.units[nuke].status_flags & status::COMPLETED != 0 {
                    self.units[silo].building.silo_ready = 1;
                    self.units[silo].order_state = 0;
                    if self.unit_ai(silo) != crate::ai::UnitAi::None {
                        self.issue_immediate_order_without_target(silo, OrderId(0x9c));
                    }
                }
            }
            _ => {}
        }
    }

    /// 0x7E Nuke Paint (`order_nuke_paint`): Nuke Unit on a target unit, else Nuke
    /// Ground at the point, issued immediately.
    pub(super) fn order_nuke_paint(&mut self, ghost: Slot) {
        let t = self.units[ghost].order_target;
        if t.unit.is_some() {
            let target = Target {
                pos: self.unit_pos(t.unit),
                unit: t.unit,
            };
            self.issue_immediate_order(ghost, NUKE_UNIT, target, NO_FOW);
        } else {
            let target = Target {
                pos: t.pos,
                unit: Slot::NONE,
            };
            self.issue_immediate_order(ghost, NUKE_GROUND, target, NO_FOW);
        }
    }

    /// 0x7F Nuke Unit (`order_nuke_unit`): with no target, stop and begin next;
    /// else the target's position becomes the order target position and Nuke Ground runs.
    pub(super) fn order_nuke_unit(&mut self, ghost: Slot) {
        let t = self.units[ghost].order_target.unit;
        if t.is_none() {
            self.stop_moving(ghost);
            return self.begin_next_queued_or_idle_order(ghost);
        }
        self.units[ghost].order_target.pos = self.unit_pos(t);
        self.order_nuke_ground(ghost);
    }

    /// 0x80 Nuke Ground (`order_nuke_ground`): face the target; a unit with AI
    /// within three times sight range tries to cloak; out of sight range (`sight × 32`, from
    /// the exact position) move toward it when ready; within it stop, and once facing within
    /// one step of it launch from the player's first ready silo.
    pub(super) fn order_nuke_ground(&mut self, ghost: Slot) {
        let p = self.units[ghost].order_target.pos;
        self.set_facing_target(ghost, p);
        let range = i32::from(self.get_sight_range(ghost, false)) << 5;
        let at = self.units[ghost].flingy.exact_position;
        if self.unit_ai(ghost) != crate::ai::UnitAi::None && position_in_range(at, p, range * 3) {
            self.ai_try_cloak(ghost);
        }
        if !position_in_range(at, p, range) {
            if self.units[ghost].move_target_update_timer.0 == 0 {
                self.update_move_target_position(ghost, p);
            }
            return;
        }
        self.stop_moving(ghost);
        let f = &self.units[ghost].flingy;
        let at = f.position;
        let ft = f.facing_target;
        if ft != at {
            let dir = xy_direction(
                i32::from(ft.x) - i32::from(at.x),
                i32::from(ft.y) - i32::from(at.y),
            );
            let off = u32::from(f.facing)
                .wrapping_sub(u32::from(dir))
                .wrapping_add(1);
            if off > 2 {
                return;
            }
        }
        match self.ready_silo(ghost) {
            Some(silo) => self.launch_nuke(silo, ghost),
            None => {
                self.event_cast_refused(ghost, Refusal::NoNuke);
                self.begin_next_queued_or_idle_order(ghost);
            }
        }
    }

    /// `find_player_nuclear_silo_with_nuke(ghost, 0, none)`: the first of the
    /// player's units, in player list order, that is a silo with a ready missile.
    fn ready_silo(&self, ghost: Slot) -> Option<Slot> {
        self.units
            .player_units(self.units[ghost].player)
            .find(|&u| {
                let r = &self.units[u];
                r.unit_id.0 == NUCLEAR_SILO && r.building.silo_ready != 0
            })
    }

    /// `launch_nuke_missile`: the silo gives up its missile, which launches at
    /// the Ghost's target; the two are linked; the Ghost tracks it from where it stands.
    fn launch_nuke(&mut self, silo: Slot, ghost: Slot) {
        let n = self.units[silo].building.silo_nuke;
        let b = &mut self.units[silo].building;
        b.silo_nuke = Slot::NONE;
        b.silo_ready = 0;
        // The beam sound is local.
        let target = Target {
            pos: self.units[ghost].order_target.pos,
            unit: Slot::NONE,
        };
        self.issue_immediate_order(n, NUKE_LAUNCH, target, NO_FOW);
        self.units[n].connected = ghost;
        self.units.note_ref(ghost);
        let sprite = self.units[n].flingy.sprite;
        if sprite.is_some() {
            self.sprite_set_direction_index(sprite, 0);
        }
        self.show_unit(n);
        self.units[ghost].connected = n;
        self.units.note_ref(n);
        let here = Target {
            pos: self.unit_pos(ghost),
            unit: Slot::NONE,
        };
        self.issue_immediate_order(ghost, NUKE_TRACK, here, NO_FOW);
        self.set_buttons(ghost, TRACKING_BUTTONS);
    }

    /// 0x81 Nuke Track (`order_nuke_track`), every frame and before the disabled
    /// test. State 0 drops the target dot (the Ghost's player, one above the Ghost); state 6
    /// waits for the missile to be gone or falling (its state 5), then returns the Ghost to
    /// idle and the dot to its Death animation, and a Ghost with AI outside a town region
    /// retreats to the nearest (`ai_try_retreat_to_nearest_town_region`).
    pub(super) fn order_nuke_track(&mut self, ghost: Slot) {
        match self.units[ghost].order_state {
            0 => {
                self.unit_set_animation(ghost, Animation::SpecialState1, true);
                let n = self.units[ghost].connected;
                let p = self.units[n].order_target.pos;
                let player = self.units[ghost].player;
                let dot = self.create_lone_sprite(NUKE_DOT, i32::from(p.x), i32::from(p.y), player);
                self.units[ghost].nuke_dot = dot.unwrap_or(Slot::NONE);
                if let Some(dot) = dot {
                    let gs = self.units[ghost].flingy.sprite;
                    let e = self.sprites[gs].elevation.wrapping_add(1);
                    self.set_sprite_elevation(dot, e);
                    self.update_visibility_point(dot);
                }
                self.units[ghost].order_state = 6;
            }
            6 => {
                let n = self.units[ghost].connected;
                if n.is_some() && self.units[n].order_state != 5 {
                    return;
                }
                if self.units[ghost].order_queue.is_empty() {
                    let idle = OrderId(units::RETURN_TO_IDLE[self.units[ghost].unit_id.index()]);
                    self.issue_order_without_target(ghost, idle, false);
                }
                self.begin_next_clearing(ghost);
                let id = self.units[ghost].unit_id.0;
                self.set_buttons(ghost, id);
                self.unit_set_animation(ghost, Animation::WalkingToIdle, true);
                self.end_nuke_dot(ghost);
                self.ai_try_retreat_to_nearest_town_region(ghost);
            }
            _ => {}
        }
    }

    /// The Ghost's dot, if any, starts its Death animation and is forgotten (Nuke Track's end,
    /// and the Ghost's death).
    pub(crate) fn end_nuke_dot(&mut self, ghost: Slot) {
        let dot = self.units[ghost].nuke_dot;
        if dot.is_some() {
            self.sprite_set_animation(dot, Animation::Death, true);
            self.units[ghost].nuke_dot = Slot::NONE;
        }
    }

    /// 0x7D Nuke Launch (`order_nuke_launch`): gated while shown, every frame while
    /// hidden. Before it falls (state below 5), a missile whose Ghost link was cleared dies.
    pub(crate) fn order_nuke_launch(&mut self, n: Slot) {
        let s = self.units[n].order_state;
        if s < 5 && self.units[n].connected.is_none() {
            return self.kill_unit(n);
        }
        match s {
            0 => {
                // The launch sound is local. Up to the top of the map, 90 frames.
                let top = i32::from(units::BOUNDS[NUCLEAR_MISSILE][1]);
                let x = i32::from(self.unit_pos(n).x);
                self.set_unit_move_target_position(n, Point::new(x as i16, top as i16));
                let u = &mut self.units[n];
                u.order_timer.0 = CLIMB_TIME;
                u.order_state = 1;
            }
            1 => {
                if self.units[n].order_timer.0 > CLIMB_SIGHT && self.reached(n) == 0 {
                    return;
                }
                // The launch messages are local.
                self.units[n].order_state = 2;
            }
            2 => {
                if self.units[n].order_timer.0 != 0 && self.reached(n) == 0 {
                    return;
                }
                self.hide_unit(n);
                let ghost = self.units[n].connected;
                self.units[ghost].connected = n;
                self.units.note_ref(n);
                self.stop_moving(n);
                self.units[n].order_state = 3;
            }
            3 => {
                if self.units[n].flingy.flags & crate::flingy::flags::MOVING != 0 {
                    return;
                }
                self.unit_set_animation(n, Animation::WarpIn, true);
                self.units[n].order_state = 4;
            }
            4 => {
                if self.units[n].flingy.order_signal & 2 == 0 {
                    return;
                }
                self.units[n].flingy.order_signal &= !2;
                let [left, top, ..] = units::BOUNDS[NUCLEAR_MISSILE].map(i32::from);
                let t = self.units[n].order_target.pos;
                let y = (i32::from(t.y) - DROP_HEIGHT).max(top);
                let x = i32::from(t.x).max(left);
                self.move_unit(n, Point::new(x as i16, y as i16));
                self.set_unit_direction(n, 0x80);
                self.set_unit_move_target_position(n, t);
                self.show_unit(n);
                self.units[n].order_state = 5;
            }
            5 => {
                let mt = self.units[n].flingy.move_target.pos;
                if !position_in_range(self.units[n].flingy.exact_position, mt, DETONATE_RANGE) {
                    return;
                }
                self.units[n].order_target.unit = n;
                self.units.note_ref(n);
                // SpecialState1 casts weapon 0x1F and signals 1.
                self.unit_set_animation(n, Animation::SpecialState1, true);
                self.units[n].order_state = 6;
                self.nuke_detonated(n);
            }
            6 => self.nuke_detonated(n),
            _ => {}
        }
    }

    /// State 6: the cast signals 1, and the missile goes without a death animation.
    fn nuke_detonated(&mut self, n: Slot) {
        if self.units[n].flingy.order_signal & 1 != 0 {
            self.units[n].flingy.order_signal &= !1;
            self.kill_without_death_animation(n);
        }
    }
}
