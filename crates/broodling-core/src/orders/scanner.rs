//! Scanner Sweep (`special-units.md` 1.1): the Comsat Station's Place Scanner and the sweep's own
//! order.

use crate::game::Game;
use crate::list::Slot;
use broodling_rules::UnitId;
use broodling_rules::generated::techdata;

const SCANNER_SWEEP: UnitId = UnitId(0x21);
const SCANNER_TECH: usize = 4;

impl Game {
    /// 0x8B Place Scanner (`order_scanner_sweep`), gated: a sweep at the order
    /// target, anywhere on the map, for 50 energy.
    pub(super) fn order_scanner_sweep(&mut self, unit: Slot) {
        // `unit_has_insufficient_energy`: energy below the cost, unsigned.
        let cost = techdata::ENERGY_COST[SCANNER_TECH] << 8;
        if self.units[unit].energy < cost {
            return self.begin_next_queued_or_idle_order(unit);
        }
        // The point is clamped to the sweep's move bounds; the order target is not written.
        let p = self.clamp_to_map(SCANNER_SWEEP, self.units[unit].order_target.pos);
        let player = self.units[unit].player;
        let Some(s) = self.create_unit(SCANNER_SWEEP, p.x, p.y, player) else {
            return self.begin_next_queued_or_idle_order(unit);
        };
        // Completion issues the sweep's idle order 0x8C and moves it to the revealer list.
        self.complete_unit_without_placement(s);
        // `unit_spend_energy`: a plain subtraction, covered by the test above.
        self.units[unit].energy -= cost;
        self.begin_next_queued_or_idle_order(unit);
    }

    /// 0x8C Scanner, gated: the sweep dies once its script signals 4.
    pub(super) fn order_scanner(&mut self, unit: Slot) {
        let f = &mut self.units[unit].flingy;
        if f.order_signal & 4 != 0 {
            f.order_signal &= !4;
            self.kill_unit(unit);
        }
    }
}
