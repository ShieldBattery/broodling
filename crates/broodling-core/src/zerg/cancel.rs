//! Cancelling a Zerg building (`cancel_unit_construction`; `construction.md`
//! 1.5.6): a morph goes back to its old type, an Extractor gives back a Drone beside the geyser,
//! any other building turns back into its Drone.

use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::UnitId;
use broodling_rules::generated::{images, units};

const DRONE: UnitId = UnitId(0x29);
const EXTRACTOR: u16 = 0x95;

impl Game {
    /// `refund_unit_cost_to_player`: 75 % of each cost, truncated.
    fn refund_three_quarters(&mut self, player: u8, ty: UnitId) {
        let p = usize::from(player);
        let pl = &mut self.players;
        pl.minerals[p] =
            pl.minerals[p].wrapping_add(u32::from(units::MINERAL_COST[ty.index()]) * 3 / 4);
        pl.gas[p] = pl.gas[p].wrapping_add(u32::from(units::VESPENE_COST[ty.index()]) * 3 / 4);
    }

    /// `unit_set_hp`: set and clamp to the maximum. A completed unit whose main
    /// image has damage overlays would update its flames, which are not kept yet.
    pub(crate) fn set_hp(&mut self, unit: Slot, hp: i32) {
        let u = &mut self.units[unit];
        u.flingy.hp = hp.min(units::HIT_POINTS[u.unit_id.index()]);
        let sprite = u.flingy.sprite;
        let completed = u.status_flags & status::COMPLETED != 0;
        let main = if sprite.is_some() {
            self.sprites[sprite].main_image.get()
        } else {
            None
        };
        if completed && main.is_some_and(|m| images::DAMAGE_OVERLAY[self.images[m].id.index()] != 0)
        {
            self.mark_inexact(Inexact::Unsupported("building damage flames"));
        }
    }

    /// `cancel_unit_construction`, reached from `cancel_unit` for an incomplete Zerg building.
    pub(crate) fn cancel_zerg_building(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let queued = u.build_queue[usize::from(u.current_build_slot) % 5];
        if u.status_flags & status::COMPLETED == 0 && crate::zerg::is_morph_result(queued) {
            // later: the morph's refund and the building completing as its old type.
            return self.mark_inexact(Inexact::Unsupported("cancelling a building morph"));
        }
        let (id, player) = (u.unit_id, u.player);
        let h = i32::from(u.previous_hp) << 8;
        self.refund_three_quarters(player, id);
        if id.0 != EXTRACTOR {
            // later: lone sprite 0xB6, the building turning back into its Drone and the
            // footprint's creep starting to recede.
            return self.mark_inexact(Inexact::Unsupported("cancelling a Zerg building"));
        }
        let p = self.unit_pos(unit);
        if let Some(drone) = self.create_unit(DRONE, p.x, p.y, player) {
            self.complete_unit_without_placement(drone);
            self.set_hp(drone, h);
        }
        self.kill_unit(unit);
    }
}
