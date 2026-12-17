//! Canceling a Zerg building (`cancel_unit_construction`; `construction.md`
//! 1.5.6): a morph goes back to its old type, an Extractor gives back a Drone beside the geyser,
//! any other building turns back into its Drone.

use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::{OrderId, SpriteId, UnitId};

const DRONE: UnitId = UnitId(0x29);
/// The lone sprite a canceled building leaves.
const CANCEL_SPRITE: SpriteId = SpriteId(0xb6);
const EXTRACTOR: u16 = 0x95;

impl Game {
    /// `refund_unit_cost_to_player`: 75 % of each cost, truncated.
    fn refund_three_quarters(&mut self, player: u8, ty: UnitId) {
        let p = usize::from(player);
        let (minerals, gas) = (self.unit_minerals(ty.index()), self.unit_gas(ty.index()));
        let pl = &mut self.players;
        pl.minerals[p] = pl.minerals[p].wrapping_add(u32::from(minerals) * 3 / 4);
        pl.gas[p] = pl.gas[p].wrapping_add(u32::from(gas) * 3 / 4);
    }

    /// `unit_set_hp`: set and clamp to the maximum, then the damage flames and,
    /// for a completed unit, the strengths.
    pub(crate) fn set_hp(&mut self, unit: Slot, hp: i32) {
        self.wake_unit(unit);
        let max = self.unit_hit_points(self.units[unit].unit_id.index());
        self.units[unit].flingy.hp = hp.min(max);
        self.update_flames(unit);
        if self.units[unit].status_flags & status::COMPLETED != 0 {
            self.update_strength(unit);
        }
    }

    /// A canceled building other than an Extractor turns back into its Drone in the same slot
    /// (`cancel_unit_construction`..): a lone sprite 0xB6 above it, the transform,
    /// a computer's building AI handed back to its town as the Drone's (`ai`),
    /// completion where it stands, shadow offset 7, Reset Collision at once with the idle order
    /// queued behind it, the Drone's hit points back, and the footprint's creep starting to
    /// recede.
    fn cancel_into_drone(&mut self, unit: Slot, building: UnitId, h: i32) {
        let p = self.unit_pos(unit);
        if let Some(s) = self.create_lone_sprite(CANCEL_SPRITE, p.x.into(), p.y.into(), 0) {
            let e = self.sprites[self.units[unit].flingy.sprite].elevation;
            self.set_sprite_elevation(s, e.wrapping_add(1));
            self.update_visibility_point(s);
        }
        self.transform_unit(unit, DRONE);
        self.reassign_transformed_building_ai(unit);
        self.complete_unit_without_placement(unit);
        let sprite = self.units[unit].flingy.sprite;
        self.set_shadow_y_offset(sprite, 7);
        self.issue_immediate_order_without_target(unit, crate::orders::id::RESET_COLLISION);
        let idle = OrderId(units::RETURN_TO_IDLE[DRONE.index()]);
        self.issue_order_without_target(unit, idle, false);
        self.set_hp(unit, h);
        let p = self.unit_pos(unit);
        self.start_recession(building, p.x.into(), p.y.into(), false);
    }

    /// A canceled morph (`construction.md` 1.5.6): 3/4 of the morph's cost back, the queue
    /// slot emptied, and the building completed again as its old type with its hit points kept.
    fn cancel_building_morph(&mut self, unit: Slot, morph: UnitId) {
        let player = self.units[unit].player;
        self.refund_three_quarters(player, morph);
        let u = &mut self.units[unit];
        u.build_queue[usize::from(u.current_build_slot) % 5] = 0xe4;
        let h = u.flingy.hp;
        // The completed counters take the old type off; completion puts it back.
        u.status_flags |= status::COMPLETED;
        self.count_completed(unit, -1, true);
        self.units[unit].status_flags &= !status::COMPLETED;
        self.complete_unit_without_placement(unit);
        self.set_hp(unit, h);
        self.unit_set_animation(unit, Animation::AlmostBuilt, true);
    }

    /// `cancel_unit_construction`, reached from `cancel_unit` for an incomplete Zerg building.
    pub(crate) fn cancel_zerg_building(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let queued = u.build_queue[usize::from(u.current_build_slot) % 5];
        if u.status_flags & status::COMPLETED == 0 && crate::zerg::is_morph_result(queued) {
            let old = u.unit_id;
            self.event_canceled(unit, UnitId(queued), Some(old));
            return self.cancel_building_morph(unit, UnitId(queued));
        }
        let (id, player) = (u.unit_id, u.player);
        let h = i32::from(u.previous_hp) << 8;
        self.refund_three_quarters(player, id);
        self.players.scores.drone_returned(player);
        if id.0 != EXTRACTOR {
            self.event_canceled(unit, id, Some(DRONE));
            return self.cancel_into_drone(unit, id, h);
        }
        self.event_canceled(unit, id, None);
        let p = self.unit_pos(unit);
        if let Some(drone) = self.create_unit(DRONE, p.x, p.y, player) {
            self.event_created_by(drone, unit);
            self.complete_unit_without_placement(drone);
            self.set_hp(drone, h);
        }
        self.kill_unit(unit);
    }
}
