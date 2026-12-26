//! Finishing a unit (`unit-creation.md` 4): the build-time reset and first direction, the
//! placement search, completion, showing a hidden unit and its first order. Also `move_unit`
//! and the movement reset that showing uses.

use super::create::rules_flags;
use super::status;
use crate::collision::{extents, is_subunit_type};
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::id as order;
use crate::setup::player_kind;
use crate::sprite::sprite_flags;
use broodling_rules::OrderId;
use broodling_rules::generated::{orders, units};
use broodling_rules::iscript::Animation;

/// units.dat flags read here.
const TWO_PER_EGG: u32 = 0x400;
const POWERUP: u32 = 0x800;
const INITIALLY_CLOAKED: u32 = 0x40_0000;
/// Scanner Sweep and Map Revealer: finished onto the revealer list.
const REVEALERS: [u16; 2] = [0x21, 0x65];
/// Interceptor and Scarab stay hidden when finished.
const HANGAR_CHILDREN: [u16; 2] = [0x49, 0x55];

impl Game {
    /// `finish_unit`: the build-time reset, the placement search for a hidden
    /// unit (no fallback) and completion. False if the unit could not be placed; it then stays
    /// hidden and unfinished.
    pub fn finish_unit(&mut self, unit: Slot) -> bool {
        self.finish_unit_pre(unit);
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() && self.sprites[sprite].flags & sprite_flags::HIDDEN != 0 {
            let origin = self.sprites[sprite].pos;
            let Some(pos) = self.find_placement_near_point(unit, origin, false) else {
                return false;
            };
            self.move_unit(unit, pos);
            self.finish_placed_subunit(unit, pos);
        }
        self.finish_unit_post(unit);
        true
    }

    /// `complete_unit_without_placement`: the two halves of finishing with no
    /// search.
    pub fn complete_unit_without_placement(&mut self, unit: Slot) {
        self.finish_unit_pre(unit);
        self.finish_unit_post(unit);
    }

    /// `finish_unit_pre`.
    fn finish_unit_pre(&mut self, unit: Slot) {
        let id = self.units[unit].unit_id;
        let (hp, shields) = (
            self.unit_hit_points(id.index()),
            self.unit_shields(id.index()),
        );
        let u = &mut self.units[unit];
        if u.remaining_build_time != 0 {
            u.flingy.hp = hp;
            u.shields = i32::from(shields) << 8;
            u.remaining_build_time = 0;
        }
        self.set_buttons(unit, id.0);
        let u = &mut self.units[unit];
        if u.status_flags & status::GROUNDED_BUILDING != 0 {
            u.parasites = 0;
            u.blind = 0;
            self.switch_construction_image(unit, false);
            self.unit_set_animation(unit, Animation::Built, false);
        } else if u.status_flags & status::CAN_TURN != 0 {
            let mut dir = units::UNIT_DIRECTION[id.index()];
            if dir == 32 {
                dir = (self.rng.draw() & 0x1f) as u8;
            }
            self.set_unit_direction(unit, dir.wrapping_mul(8));
        }
        // Map traps and doors (0xCB to 0xD5) are shown here, before `finish_unit` would search for
        // a place: they stay at their map position whatever the terrain
        // (`unit_is_map_trap_or_door`).
        let id = self.units[unit].unit_id.0;
        if self.units[unit].status_flags & status::GROUNDED_BUILDING == 0
            && (0xcb..=0xd5).contains(&id)
        {
            self.show_unit(unit);
        }
    }

    /// `finish_unit_post`.
    fn finish_unit_post(&mut self, unit: Slot) {
        self.event_unit_completed(unit);
        let id = self.units[unit].unit_id;
        let rf = rules_flags(id);
        if rf & TWO_PER_EGG != 0 {
            self.count_unit(unit, -1);
            self.units[unit].status_flags |= status::COMPLETED;
            self.count_unit(unit, 1);
        } else {
            self.units[unit].status_flags |= status::COMPLETED;
        }
        self.count_completed(unit, 1, true);
        if rf & INITIALLY_CLOAKED != 0 {
            // While still hidden (vision.md 1.9).
            self.cloak_unit(unit);
        }
        let sprite = self.units[unit].flingy.sprite;
        let hidden = sprite.is_some() && self.sprites[sprite].flags & sprite_flags::HIDDEN != 0;
        if REVEALERS.contains(&id.0) {
            self.units.hidden.unlink(&mut self.units.links, unit);
            self.units
                .revealers
                .insert_second(&mut self.units.links, unit);
            self.reveal_unit_area(unit);
        } else if hidden && !HANGAR_CHILDREN.contains(&id.0) {
            self.show_unit(unit);
        }
        if matches!(id.0, 0xcb | 0xd1..=0xd5) {
            // Map traps: 0xCB and 0xD1 to 0xD5 (`unit_is_map_trap`).
            let u = &mut self.units[unit];
            u.status_flags |= status::INVISIBILITY;
            u.detection_status = 0x8000_0000;
            u.secondary_order_wait = 0;
            self.units.wake_mover(unit);
        }
        let kind = self.players.kinds[usize::from(self.units[unit].player)];
        let first = match kind {
            player_kind::RESCUE_PASSIVE => order::RESCUABLE,
            player_kind::NEUTRAL => order::NEUTRAL,
            player_kind::COMPUTER => OrderId(units::COMPUTER_AI_IDLE[id.index()]),
            _ => OrderId(units::HUMAN_AI_IDLE[id.index()]),
        };
        self.issue_immediate_order_without_target(unit, first);
        if rf & POWERUP != 0 {
            // The powerup's home: where it was completed.
            self.units[unit].powerup.origin = self.unit_pos(unit);
            let idle = OrderId(units::HUMAN_AI_IDLE[id.index()]);
            self.issue_immediate_order_without_target(unit, idle);
        }
        self.update_strength(unit);
    }

    /// `show_unit` (placement.md 1.10).
    pub(crate) fn show_unit(&mut self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_none() || self.sprites[sprite].flags & sprite_flags::HIDDEN == 0 {
            return;
        }
        self.clear_sprite_hidden(sprite);
        let sub = self.units[unit].subunit;
        if sub.is_some() && is_subunit_type(self.units[sub].unit_id) {
            let s = self.units[sub].flingy.sprite;
            if s.is_some() {
                self.clear_sprite_hidden(s);
            }
        }
        self.reveal_unit_area(unit);
        self.update_unit_visibility(unit);
        self.begin_collision_tracking(unit);
        self.reset_unit_movement(unit);
        if sub.is_some() {
            self.reset_unit_movement(sub);
        }
        self.units.hidden.unlink(&mut self.units.links, unit);
        self.activate_unit_second(unit);
        self.note_unit_refs(unit);
    }

    /// The subunit of a unit `finish_unit` placed: counted, completed, given its
    /// type's hit points (it was created with 1/256; a map's `UNIx` may raise them) and moved
    /// with its parent.
    pub(crate) fn finish_placed_subunit(&mut self, unit: Slot, pos: Point) {
        let sub = self.units[unit].subunit;
        if sub.is_none() || is_subunit_type(self.units[unit].unit_id) {
            return;
        }
        self.count_completed(sub, 1, false);
        self.units[sub].status_flags |= status::COMPLETED;
        self.units[sub].flingy.hp = self.unit_hit_points(self.units[sub].unit_id.index());
        self.move_unit(sub, pos);
    }

    /// `unhide_unit_and_activate`: the subunit put at the unit's exact position; a
    /// hidden unit shown and moved to the active list; then, hidden or not, its area revealed,
    /// its visibility updated, collision tracking begun and movement reset, the subunit's too.
    pub(crate) fn unhide_and_activate(&mut self, unit: Slot) {
        let sub = self.units[unit].subunit;
        let has_sub = sub.is_some() && is_subunit_type(self.units[sub].unit_id);
        if has_sub {
            let exact = self.units[unit].flingy.exact_position;
            let pos = Point::new((exact.0 >> 8) as i16, (exact.1 >> 8) as i16);
            let f = &mut self.units[sub].flingy;
            f.exact_position = exact;
            f.position = pos;
            let s = f.sprite;
            self.move_sprite(s, pos);
        }
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() && self.sprites[sprite].flags & sprite_flags::HIDDEN != 0 {
            self.clear_sprite_hidden(sprite);
            if has_sub {
                let s = self.units[sub].flingy.sprite;
                if s.is_some() {
                    self.clear_sprite_hidden(s);
                }
            }
            self.units.hidden.unlink(&mut self.units.links, unit);
            self.activate_unit_second(unit);
            self.note_unit_refs(unit);
        }
        self.reveal_unit_area(unit);
        self.update_unit_visibility(unit);
        self.begin_collision_tracking(unit);
        self.reset_unit_movement(unit);
        if has_sub {
            self.reset_unit_movement(sub);
        }
    }

    /// `reset_unit_movement` (movement.md 7.1): no path, state Init, and the ground
    /// pather bit from the sprite's elevation.
    pub(crate) fn reset_unit_movement(&mut self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        let elevation = if sprite.is_some() {
            self.sprites[sprite].elevation
        } else {
            units::ELEVATION_LEVEL[self.units[unit].unit_id.index()]
        };
        self.free_unit_path(unit);
        let u = &mut self.units[unit];
        u.movement_state = 0;
        u.pathing_flags = (u.pathing_flags & 0xfe) | u8::from(elevation < 12);
        self.units.wake_mover(unit);
    }

    /// `move_unit` (unit-finder.md 3.4): clamp to the map, move, retarget unless
    /// dying, update the finder (not for subunits) and, if shown, mark overlaps.
    pub(crate) fn move_unit(&mut self, unit: Slot, pos: Point) {
        let pos = self.clamp_to_map(self.units[unit].unit_id, pos);
        self.units.wake_mover(unit);
        let sprite = self.units[unit].flingy.sprite;
        let old = self.sprites[sprite].pos;
        let f = &mut self.units[unit].flingy;
        f.position = pos;
        f.exact_position = (i32::from(pos.x) << 8, i32::from(pos.y) << 8);
        self.move_sprite(sprite, pos);
        if self.units[unit].order != order::DIE {
            self.update_move_target_position(unit, pos);
            self.units[unit].flingy.facing_target = pos;
        }
        if !is_subunit_type(self.units[unit].unit_id) {
            let (dx, dy) = (
                i32::from(pos.x) - i32::from(old.x),
                i32::from(pos.y) - i32::from(old.y),
            );
            self.finder.shift(unit, dx, dy);
            if self.sprites[sprite].flags & sprite_flags::HIDDEN == 0 {
                self.mark_overlapping_units(unit);
            }
        }
    }

    /// The move-target clamp: x to `left..=W - right - 1`, y to `top..=H - bottom - 33`.
    pub(crate) fn clamp_to_map(&self, id: broodling_rules::UnitId, p: Point) -> Point {
        let [l, t, r, b] = extents(id).map(i32::from);
        let (mw, mh) = self.map_size_i32();
        let x = i32::from(p.x).max(l).min(mw - r - 1);
        let y = i32::from(p.y).max(t).min(mh - b - 33);
        Point::new(x as i16, y as i16)
    }

    /// `unit_update_move_target_position` (movement.md 7.1): a unit with AI may
    /// refuse the move for a transport; otherwise the unit's path is marked (flag 1) and the
    /// clamped target set. False only when the move is refused.
    pub(crate) fn update_move_target_position(&mut self, unit: Slot, target: Point) -> bool {
        if self.units[unit].flingy.move_target.pos == target {
            return true;
        }
        if self.units[unit].ai != crate::ai::UnitAi::None && self.ai_refuses_move(unit, target) {
            return false;
        }
        if let Some(p) = self.units[unit].path {
            self.paths.get_mut(p).flags |= 1;
        }
        let target = self.clamp_to_map(self.units[unit].unit_id, target);
        self.set_flingy_move_target(unit, target);
        self.finish_move_target_update(unit);
        true
    }

    /// The tail both move-target setters share: the update timer, immovable cleared and the
    /// "queued order follows" flag from the queue head.
    pub(crate) fn finish_move_target_update(&mut self, unit: Slot) {
        self.wake_unit(unit);
        let queued = self.order_queue(unit).next().map(|o| o.order);
        let u = &mut self.units[unit];
        u.move_target_update_timer.0 = 15;
        u.status_flags &= !status::IMMOVABLE;
        // Set when the queue's head order has rules column 7 at 0, else cleared (both setters
        // inline it: `unit_update_move_target_position` and
        // `unit_update_move_target_unit`).
        let follows = queued.is_some_and(|o| orders::UNKNOWN_7[o.index()] == 0);
        let q = crate::flingy::flags::QUEUED_ORDER_FOLLOWS;
        u.flingy.flags = if follows {
            u.flingy.flags | q
        } else {
            u.flingy.flags & !q
        };
    }
}
