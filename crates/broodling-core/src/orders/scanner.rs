//! Scanner Sweep (`special-units.md` 1.1): the Comsat Station's Place Scanner and the sweep's own
//! order.

use crate::events::{Refusal, Spell};
use crate::game::Game;
use crate::list::Slot;
use broodling_rules::UnitId;

const SCANNER_SWEEP: UnitId = UnitId(0x21);
const SCANNER_TECH: usize = 4;

impl Game {
    /// 0x8B Place Scanner (`order_scanner_sweep`), gated: a sweep at the order
    /// target, anywhere on the map, for 50 energy.
    pub(super) fn order_scanner_sweep(&mut self, unit: Slot) {
        // `unit_has_insufficient_energy`: energy below the cost, unsigned.
        let cost = self.tech_energy(SCANNER_TECH) << 8;
        if self.lacks_energy(unit, cost) {
            self.event_cast_refused(unit, Refusal::Energy);
            return self.begin_next_queued_or_idle_order(unit);
        }
        // The point is clamped to the sweep's move bounds; the order target is not written.
        let p = self.clamp_to_map(SCANNER_SWEEP, self.units[unit].order_target.pos);
        let player = self.units[unit].player;
        let Some(s) = self.create_unit(SCANNER_SWEEP, p.x, p.y, player) else {
            self.event_cast_refused(unit, Refusal::UnitLimit);
            return self.begin_next_queued_or_idle_order(unit);
        };
        self.event_created_by(s, unit);
        self.event_spell(unit, Spell::Tech(SCANNER_TECH as u8));
        // Completion issues the sweep's idle order 0x8C and moves it to the revealer list.
        self.complete_unit_without_placement(s);
        // `unit_spend_energy`: a plain subtraction, covered by the test above.
        self.spend_energy(unit, cost);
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
