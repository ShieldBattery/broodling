//! Changing a unit's type and owner in place (`construction.md` 2.3, 2.5; `death.md` 1.8):
//! `transform_unit`, `unit_changing_player`, and the geyser becoming a Refinery.

use super::status;
use crate::collision::is_subunit_type;
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::sprite::Placement;
use broodling_rules::generated::{orders, units};
use broodling_rules::{ImageId, UnitId};

const VESPENE_GEYSER: u16 = 0xbc;
/// The image a converted geyser gets on top of its new type's.
const GAS_BUILDING_BASE: ImageId = ImageId(0x159);

impl Game {
    /// `transform_unit`: a new type in the same slot,
    /// keeping order, queue, timers and the second unit-specific block (resource amount,
    /// larva weights, gather links).
    pub(crate) fn transform_unit(&mut self, unit: Slot, to: UnitId) {
        let hidden = self.sprite_hidden(unit);
        if !hidden {
            self.end_collision_tracking(unit);
        }
        self.count_unit(unit, -1);
        let completed = self.units[unit].status_flags & status::COMPLETED != 0;
        if completed {
            self.count_completed(unit, -1);
        }
        let u = &self.units[unit];
        let (order, state, target) = (u.order, u.order_state, u.order_target);
        let (old, old_hp) = (u.unit_id, u.flingy.hp);
        let (resource, larva) = (u.resource, u.larva_weights);
        let w = u.worker;
        self.units[unit].previous_unit_id = old.0;
        self.units[unit].previous_hp = ((old_hp >> 8) as u16).max(1);
        let sprite = self.units[unit].flingy.sprite;
        let visibility = sprite.is_some().then(|| self.sprites[sprite].visibility);
        if sprite.is_some() {
            self.destroy_sprite(sprite);
            self.units[unit].flingy.sprite = Slot::NONE;
        }
        self.free_unit_path(unit);
        let pos = self.units[unit].flingy.position;
        let player = self.units[unit].player;
        if !self.initialize_unit_type(unit, to, pos.x, pos.y, player) {
            return self.mark_inexact(Inexact::Unsupported("a type change with no sprite"));
        }
        // Step 8 restores the draw state: the new sprite keeps the old one's visibility mask
        // (witnessed: a converted geyser seen only by its builder's player, Pole Star 3777).
        let new_sprite = self.units[unit].flingy.sprite;
        if let Some(v) = visibility
            && new_sprite.is_some()
        {
            self.set_sprite_visibility(new_sprite, v);
        }
        let u = &mut self.units[unit];
        u.resource = resource;
        u.larva_weights = larva;
        u.worker.harvest_target = w.harvest_target;
        u.worker.prev_awaiting = w.prev_awaiting;
        u.worker.next_awaiting = w.next_awaiting;
        u.status_flags &= !status::DISABLED;
        let m_new = units::HIT_POINTS[to.index()] >> 8;
        let m_old = (units::HIT_POINTS[old.index()] >> 8).max(1);
        let hp = ((m_new.wrapping_mul(old_hp >> 8)) / m_old) << 8;
        u.flingy.hp = if hp == 0 { 1 } else { hp };
        if orders::INTERRUPTIBLE[order.index()] == 0 {
            u.status_flags |= status::ORDER_NOT_INTERRUPTIBLE;
        } else {
            u.status_flags &= !status::ORDER_NOT_INTERRUPTIBLE;
        }
        u.status_flags &= !status::NO_BREAK;
        if u.status_flags & status::GROUNDED_BUILDING != 0 {
            let slot = usize::from(u.current_build_slot) % 5;
            u.build_queue[slot] = 0xe4;
        }
        u.order = order;
        u.order_state = state;
        u.order_target = target;
        self.count_unit(unit, 1);
        if completed {
            self.count_completed(unit, 1);
        }
        if self.units[unit].status_flags & status::INVISIBILITY != 0 {
            self.mark_inexact(Inexact::Unsupported("an invisible unit changing type"));
        }
        let clamped = self.clamp_type_position(to, pos);
        if clamped != pos {
            self.move_unit(unit, clamped);
        }
        if !hidden {
            self.begin_collision_tracking(unit);
        }
        if self.units[unit].subunit.is_some() {
            self.mark_inexact(Inexact::Unsupported("a type change with a turret"));
        }
    }

    /// The position clamp of a type's extents to the map (`move_unit`'s).
    pub(crate) fn clamp_type_position(&self, id: UnitId, p: Point) -> Point {
        let [l, t, r, b] = units::BOUNDS[id.index()].map(i32::from);
        let (mw, mh) = self.map_size_i32();
        let x = i32::from(p.x).max(l).min(mw - r - 1);
        let y = i32::from(p.y).max(t).min(mh - b - 33);
        Point::new(x as i16, y as i16)
    }

    /// `unit_changing_player(unit, q)`: counters off the old owner, to the head
    /// of the new owner's list, counters on, the turret likewise.
    pub(crate) fn change_unit_player(&mut self, unit: Slot, q: u8) {
        let old = self.units[unit].player;
        if old == q {
            return;
        }
        let completed = self.units[unit].status_flags & status::COMPLETED != 0;
        self.count_unit(unit, -1);
        if completed {
            self.count_completed(unit, -1);
        }
        self.units.players[usize::from(old)].unlink(&mut self.units.player_links, unit);
        self.units.players[usize::from(q)].push_head(&mut self.units.player_links, unit);
        self.units[unit].player = q;
        self.count_unit(unit, 1);
        if completed {
            self.count_completed(unit, 1);
        }
        // `clear_stale_weapon_target_references` acts only on orders that target with weapons,
        // and a resource has no attackers in a human game; reported if it could matter.
        if self.units[unit].order_target.unit.is_some() {
            self.mark_inexact(Inexact::Unsupported(
                "stale weapon targets on an owner change",
            ));
        }
        let sub = self.units[unit].subunit;
        if sub.is_some() && is_subunit_type(self.units[sub].unit_id) {
            self.change_unit_player(sub, q);
        }
    }

    /// `build_refinery(builder, type)` (inline in the SCV's Build): the geyser at
    /// the builder's target becomes the gas building, same slot, resources kept.
    pub(crate) fn build_refinery(&mut self, builder: Slot, ty: UnitId) -> Option<Slot> {
        let t = self.units[builder].order_target;
        let geyser = if t.unit.is_some() && self.units[t.unit].unit_id.0 == VESPENE_GEYSER {
            t.unit
        } else {
            self.geyser_in_tile(t.pos)?
        };
        self.count_completed(geyser, -1);
        self.units[geyser].status_flags &= !status::COMPLETED;
        let player = self.units[builder].player;
        self.change_unit_player(geyser, player);
        self.transform_unit(geyser, ty);
        let sprite = self.units[geyser].flingy.sprite;
        if sprite.is_some() {
            self.create_image(sprite, GAS_BUILDING_BASE, (0, 0), Placement::AfterMain);
        }
        self.units[geyser].flingy.hp = (units::HIT_POINTS[ty.index()] as u32 / 10) as i32;
        Some(geyser)
    }

    /// The death of a visible gas building (`unit_death_cleanup`; `orders.md` 1.6.1
    /// step 5): an Extractor's footprint loses its creep at once, then the unit becomes a
    /// completed Vespene Geyser of player 11 with full hit points and its idle order set raw.
    pub(crate) fn gas_building_to_geyser(&mut self, unit: Slot) {
        let id = self.units[unit].unit_id;
        if id.0 == 0x95 {
            let p = self.unit_pos(unit);
            self.with_creep(|creep, _| creep.remove_unit_creep_area(id, p.x.into(), p.y.into()));
        }
        if self.units[unit].status_flags & status::COMPLETED != 0 {
            self.count_completed(unit, -1);
        }
        self.units[unit].status_flags &= !status::COMPLETED;
        let geyser = UnitId(VESPENE_GEYSER);
        self.transform_unit(unit, geyser);
        let u = &mut self.units[unit];
        u.order = broodling_rules::OrderId(units::HUMAN_AI_IDLE[geyser.index()]);
        u.order_target = crate::flingy::Target::default();
        u.order_state = 0;
        u.order_fow_unit = crate::orders::NO_FOW;
        u.flingy.hp = units::HIT_POINTS[geyser.index()];
        self.change_unit_player(unit, 11);
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.sprites[sprite].player = 11;
        }
        self.units[unit].status_flags |= status::COMPLETED;
        self.count_completed(unit, 1);
    }

    /// `find_unit_of_type_at_point_in_same_tile(0xBC, p)`: the first geyser of the
    /// point query whose position is in `p`'s tile.
    pub(crate) fn geyser_in_tile(&mut self, p: Point) -> Option<Slot> {
        let rect = crate::finder::Rect::new(p.x, p.y, p.x, p.y);
        let mut found = core::mem::take(&mut self.query);
        self.finder.area_query(rect, &mut found);
        let hit = found.iter().copied().find(|&u| {
            let q = self.unit_pos(u);
            self.units[u].unit_id.0 == VESPENE_GEYSER
                && q.x / 32 == p.x / 32
                && q.y / 32 == p.y / 32
        });
        found.clear();
        self.query = found;
        hit
    }
}
