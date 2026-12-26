//! The Arbiter (`vision.md` 1.9, `spells-protoss.md` 1.9, 1.12): Initializing Arbiter (0x82,
//! every frame), the cloaking field (secondary order 0x83) and Recall (0x89, gated).

use crate::events::{Refusal, Spell};
use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::special_ability;
use broodling_rules::{OrderId, SpriteId};

const ARBITER: usize = 0x47;
/// The cloaking field's secondary order.
const CLOAK_NEARBY: OrderId = OrderId(0x83);
/// A unit warping in is not cloaked.
const WARP_IN: OrderId = OrderId(0xae);
const RECALL_TECH: usize = 0x15;
/// The recall flash, at the target and at each arrival.
const RECALL_SPRITE: SpriteId = SpriteId(0x17b);
/// Half the side of the square recalled.
const RECALL_REACH: i16 = 0x40;

impl Game {
    /// 0x82 Initializing Arbiter (`order_init_arbiter`): with an empty queue the
    /// Arbiter's idle order is issued; a real Arbiter takes the cloaking field; then begin next.
    pub(super) fn order_init_arbiter(&mut self, unit: Slot) {
        if self.units[unit].order_queue.is_empty() {
            let idle = OrderId(units::RETURN_TO_IDLE[ARBITER]);
            self.issue_immediate_order_without_target(unit, idle);
        }
        if self.units[unit].status_flags & status::HALLUCINATION == 0 {
            self.set_secondary_order(unit, CLOAK_NEARBY);
        }
        self.begin_next_clearing(unit);
    }

    /// Secondary 0x83 (`order_cloaking_nearby_units`): every own unit in range that
    /// can be cloaked gets an invisibility effect this frame and the passive cloak flag.
    pub(super) fn order_cloaking_nearby_units(&mut self, unit: Slot) {
        let w = units::AIR_WEAPON[self.units[unit].unit_id.index()];
        let range = self.attack_range(unit, w);
        let d = range as i16;
        let p = self.unit_pos(unit);
        let (mw, mh) = self.map_size;
        let mut rect = Rect::new(
            p.x.wrapping_sub(d),
            p.y.wrapping_sub(d),
            p.x.wrapping_add(d),
            p.y.wrapping_add(d),
        );
        // Only an edge that was not clamped at 0 has its far side clamped to the map.
        if rect.left >= 0 {
            rect.right = rect.right.min(mw as i16);
        } else {
            rect.left = 0;
        }
        if rect.top >= 0 {
            rect.bottom = rect.bottom.min(mh as i16);
        } else {
            rect.top = 0;
        }
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let player = self.units[unit].player;
        for &i in &found {
            let u = &self.units[i];
            let id = u.unit_id;
            let flags = units::SPECIAL_ABILITY_FLAGS[id.index()];
            if matches!(id.0, 0x47 | 0x56 | 0x0e)
                || flags & (special_ability::BUILDING | special_ability::SINGLE_ENTITY) != 0
                || u.status_flags & status::HALLUCINATION != 0
                || u.order == WARP_IN
                || u.player != player
                || !self.units_within(unit, i, range as i32)
            {
                continue;
            }
            self.add_invisibility_effect(i);
            self.units[i].status_flags |= status::PASSIVELY_CLOAKED;
        }
        found.clear();
        self.query.give(found);
    }

    /// 0x89 Recall (`order_recall`), gated. State 0 pays, marks the target with a
    /// flash and waits 22 frames; state 1 at order timer 0 brings the caster's units near the
    /// target to it (`recall_area_callback`), then begins next. The two draws pick
    /// sounds.
    pub(super) fn order_recall(&mut self, unit: Slot) {
        if self.units[unit].order_state == 1 {
            if self.units[unit].order_timer.0 != 0 {
                return;
            }
            let p = self.units[unit].order_target.pos;
            let rect = Rect::new(
                p.x.wrapping_sub(RECALL_REACH),
                p.y.wrapping_sub(RECALL_REACH),
                p.x.wrapping_add(RECALL_REACH),
                p.y.wrapping_add(RECALL_REACH),
            );
            let mut found = self.query.take();
            self.finder.border_query(rect, &mut found);
            let player = self.units[unit].player;
            let mut moved = false;
            for &u in &found {
                let t = &self.units[u];
                let flags = units::SPECIAL_ABILITY_FLAGS[t.unit_id.index()];
                if self.sprite_hidden(u)
                    || t.player != player
                    || flags & special_ability::BUILDING != 0
                    || t.status_flags
                        & (status::INVINCIBLE | status::BURROWED | status::HALLUCINATION)
                        != 0
                    || matches!(t.unit_id.0, 0x23 | 0x24 | 0x61)
                    || u == unit
                {
                    continue;
                }
                moved |= self.recall_unit(u, unit);
            }
            found.clear();
            self.query.give(found);
            if moved {
                self.rng.draw();
            }
            return self.begin_next_queued_or_idle_order(unit);
        }
        let cost = self.tech_energy(RECALL_TECH) << 8;
        if self.lacks_energy(unit, cost) {
            self.event_cast_refused(unit, Refusal::Energy);
            return self.begin_next_queued_or_idle_order(unit);
        }
        self.spend_energy(unit, cost);
        let t = self.units[unit].order_target.unit;
        if t.is_some() {
            self.units[unit].order_target.pos = self.unit_pos(t);
        }
        self.event_spell(unit, Spell::Tech(RECALL_TECH as u8));
        let p = self.units[unit].order_target.pos;
        let elevation = self.sprites[self.units[unit].flingy.sprite].elevation;
        self.recall_flash(p, elevation);
        self.rng.draw();
        let u = &mut self.units[unit];
        u.order_timer.0 = 0x16;
        u.order_state = 1;
    }

    /// `move_unit_to_unit_position(unit, caster)`: placed near the caster's
    /// position or, failing that, left where it was. True if it moved.
    fn recall_unit(&mut self, u: Slot, caster: Slot) -> bool {
        let from = self.unit_pos(u);
        let to = self.unit_pos(caster);
        self.move_unit(u, to);
        let Some(out) = self.find_placement_near_point(u, to, false) else {
            self.move_unit(u, from);
            return false;
        };
        // The unit as it was caught: still where it came from.
        self.event_recalled(u, caster, from);
        // The caller skips hidden units, so the unhiding branch is not reached.
        self.remove_references(u, false);
        self.clear_bullet_references(u);
        self.end_collision_tracking(u);
        self.reset_unit_movement(u);
        self.units[u].order_target.unit = Slot::NONE;
        self.move_unit(u, out);
        let sub = self.turret_of(u);
        if sub.is_some() {
            // `flingy_set_exact_position(subunit, the unit's exact position)`.
            let exact = self.units[u].flingy.exact_position;
            let pos = crate::geom::Point {
                x: (exact.0 >> 8) as i16,
                y: (exact.1 >> 8) as i16,
            };
            let f = &mut self.units[sub].flingy;
            f.exact_position = exact;
            f.position = pos;
            let sprite = f.sprite;
            self.move_sprite(sprite, pos);
        }
        self.reveal_unit_area(u);
        self.update_unit_visibility(u);
        self.begin_collision_tracking(u);
        self.reset_unit_movement(u);
        if sub.is_some() {
            self.reset_unit_movement(sub);
        }
        if self.units[u].unit_id.0 != 0x3b {
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[u].unit_id.index()]);
            self.issue_immediate_order_without_target(u, idle);
        }
        let elevation = self.sprites[self.units[u].flingy.sprite].elevation;
        self.recall_flash(out, elevation);
        self.cancel_nuclear_strike(u);
        true
    }

    /// `unit_is_subunit(_, unit->subunit)`: the subunit if it is of a subunit
    /// type (units.dat flag 0x10).
    fn turret_of(&self, u: Slot) -> Slot {
        let sub = self.units[u].subunit;
        if sub.is_some()
            && units::SPECIAL_ABILITY_FLAGS[self.units[sub].unit_id.index()]
                & special_ability::SUBUNIT
                != 0
        {
            sub
        } else {
            Slot::NONE
        }
    }

    /// Lone sprite 0x17B at `p`, one elevation above `elevation`, with its visibility point.
    fn recall_flash(&mut self, p: crate::geom::Point, elevation: u8) {
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        if let Some(s) = self.create_lone_sprite(RECALL_SPRITE, x, y, 0) {
            self.sprites[s].elevation = elevation.wrapping_add(1);
            self.update_visibility_point(s);
        }
    }
}
