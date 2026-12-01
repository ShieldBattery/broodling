//! The Arbiter (`vision.md` 1.9, `spells-protoss.md`): Initializing Arbiter (0x82, every frame)
//! and the cloaking field, secondary order 0x83.

use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;

const ARBITER: usize = 0x47;
/// The cloaking field's secondary order.
const CLOAK_NEARBY: OrderId = OrderId(0x83);
/// A unit warping in is not cloaked.
const WARP_IN: OrderId = OrderId(0xae);
/// units.dat special ability flags read by the field.
const BUILDING: u32 = 0x1;
const SINGLE_ENTITY: u32 = 0x800;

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
                || flags & (BUILDING | SINGLE_ENTITY) != 0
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
}
