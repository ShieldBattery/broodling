//! Spider mines (`special-units.md` 1.2): the Vulture's Place Mine and the mine's own order up
//! to its burrow.

use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::orders::build::position_in_range;
use crate::unit::status;
use broodling_rules::UnitId;
use broodling_rules::iscript::Animation;

const SPIDER_MINE: UnitId = UnitId(0x0d);
const SPIDER_MINES_TECH: u8 = 3;

impl Game {
    /// 0x84 Place Mine (`order_place_mine`), gated.
    pub(super) fn order_place_mine(&mut self, unit: Slot) {
        if self.units[unit].order_state == 0 {
            let t = self.units[unit].order_target.unit;
            if t.is_some() {
                self.set_unit_move_target_unit(unit, t);
                self.units[unit].order_target.pos = self.unit_pos(t);
            } else {
                let p = self.units[unit].order_target.pos;
                self.set_unit_move_target_position(unit, p);
            }
            self.units[unit].order_state = 1;
            return;
        }
        let player = self.units[unit].player;
        if !self.check_tech_use_requirements(SPIDER_MINES_TECH, player, unit)
            || self.reached(unit) == 2
        {
            return self.begin_next_queued_or_idle_order(unit);
        }
        let target = self.units[unit].order_target.pos;
        if !position_in_range(self.units[unit].flingy.exact_position, target, 20) {
            return;
        }
        self.stop_moving_and_reset_target_waypoint(unit);
        let p = self.clamp_to_map(SPIDER_MINE, target);
        let Some(m) = self.create_unit(SPIDER_MINE, p.x, p.y, player) else {
            return self.begin_next_queued_or_idle_order(unit);
        };
        // No placement search: a mine may be laid on top of units.
        self.complete_unit_without_placement(m);
        let facing = self.units[unit].flingy.facing;
        self.set_unit_direction(m, facing);
        let u = &mut self.units[unit];
        u.mine_count = u.mine_count.wrapping_sub(1);
        self.begin_next_queued_or_idle_order(unit);
    }

    /// 0x14 Vulture Mine (`order_spider_mine`), gated, up to the burrow.
    pub(super) fn order_spider_mine(&mut self, mine: Slot) {
        if self.units[mine].order_state == 0 {
            self.units[mine].cooldowns[0] = 60;
            self.units[mine].order_state = 1;
        }
        if self.units[mine].order_state == 1 {
            if self.units[mine].cooldowns[0] != 0 {
                return;
            }
            self.unit_set_animation(mine, Animation::Burrow, true);
            self.units[mine].status_flags |= status::NO_COLLIDE;
            self.units[mine].order_state = 2;
        }
        if self.units[mine].order_state == 2 && self.units[mine].flingy.order_signal & 4 != 0 {
            // later: `hide_spider_mine` and `unit_burrow`, the armed states and detonation.
            self.mark_inexact(Inexact::Unsupported("a spider mine burrowing"));
        } else if self.units[mine].order_state > 2 {
            self.mark_inexact(Inexact::Unsupported("an armed spider mine"));
        }
    }
}
