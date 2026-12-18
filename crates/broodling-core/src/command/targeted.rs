//! Targeted order (0x15, 0x61; `commands.md` 4.3): `issue_targeted_order_to_command_selection`.

use crate::flingy::Target;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::{orders, units};

/// Burrow and unburrow, refused before anything else.
const BURROW: u8 = 0x74;
const UNBURROW: u8 = 0x76;
/// Orders 0x00..=0x9b a targeted order may not carry (a byte table in the executable).
const REFUSED: [u8; 23] = [
    0x00, 0x0f, 0x14, 0x19, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x24, 0x2e, 0x47, 0x48, 0x49, 0x50, 0x51,
    0x52, 0x53, 0x55, 0x56, 0x57, 0x58, 0x59,
];
const RALLY_TO_UNIT: u8 = 0x27;
const RALLY_TO_POINT: u8 = 0x28;
const ATTACK: u8 = 0x08;
const NOTHING: u8 = 0x17;
const MEDIC: u16 = 0x22;
/// orders.dat "no tech" value.
const NO_TECH: u8 = 0x2c;

/// Whether a targeted order may carry `order` (the refusal table; above 0x9b all are allowed).
pub(crate) fn targeted_order_allowed(order: u8) -> bool {
    order > 0x9b || !REFUSED.contains(&order)
}

impl Game {
    /// `issue_targeted_order_to_command_selection`.
    pub(crate) fn command_targeted_order(
        &mut self,
        player: u8,
        pos: Point,
        target_tag: u32,
        fow: u16,
        order: OrderId,
        queued: bool,
    ) {
        let (w, h) = self.map_size_i32();
        if i32::from(pos.x as u16) >= w || i32::from(pos.y as u16) >= h {
            return;
        }
        if matches!(order.0, BURROW | UNBURROW) {
            return;
        }
        let target = self.unit_from_command_tag(target_tag).unwrap_or(Slot::NONE);
        let (sel, n) = self.command_selection();
        let obstructable = orders::UNKNOWN_10
            .get(order.index())
            .is_some_and(|&b| b != 0);
        let group = self.prepare_group_move(&sel[..n], pos, obstructable);
        if !targeted_order_allowed(order.0) {
            return;
        }
        let tech = orders::TECH.get(order.index()).copied().unwrap_or(NO_TECH);
        for &unit in &sel[..n] {
            let at = Some(Target { pos, unit: target });
            let passed = if tech != NO_TECH {
                self.command_may_use(tech, player, unit, at)
            } else {
                self.command_may_order(order, player, unit, at)
            };
            if !passed {
                continue;
            }
            let u = &self.units[unit];
            let landed = u.status_flags & status::GROUNDED_BUILDING != 0;
            if unit == target {
                let id = u.unit_id.0;
                let allowed = (landed && matches!(order.0, RALLY_TO_UNIT | RALLY_TO_POINT))
                    || (matches!(id, 0x2e | 0x34) && order.0 == 0x77)
                    || (units::SPACE_PROVIDED[u.unit_id.index()] != 0 && order.0 == 0x70);
                if !allowed {
                    continue;
                }
            }
            let acts = self.right_click_action(unit) != 0
                || (landed && matches!(order.0, RALLY_TO_UNIT | RALLY_TO_POINT | 0x43 | 0x5f));
            if !acts {
                continue;
            }
            if self.units[unit].order.0 == 0x7d && order.0 != 0x00 {
                continue;
            }
            let mut o = order;
            let id = self.units[unit].unit_id;
            let mut sub_order = None;
            if id.0 == MEDIC && matches!(o.0, 0x0e | ATTACK) {
                o = OrderId(0xb1);
            } else if o.0 == ATTACK {
                let column = if target.is_some() {
                    &units::ATTACK_UNIT
                } else {
                    &units::ATTACK_MOVE
                };
                o = OrderId(column[id.index()]);
                if o.0 == NOTHING {
                    continue;
                }
                // The turret makes the same choice from its own type.
                let sub = self.units[unit].subunit;
                if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
                    sub_order = Some((sub, OrderId(column[self.units[sub].unit_id.index()])));
                }
            }
            match o.0 {
                RALLY_TO_UNIT => {
                    if crate::command::can_rally(id.0) {
                        self.set_rally_to_unit(unit, target);
                    }
                }
                RALLY_TO_POINT => {
                    if crate::command::can_rally(id.0) {
                        self.units[unit].rally = Target {
                            pos,
                            unit: Slot::NONE,
                        };
                    }
                }
                _ => {
                    let clicked = Target { pos, unit: target };
                    self.issue_command_order(unit, o, clicked, fow, &group, queued);
                    if let Some((sub, so)) = sub_order {
                        self.issue_command_order_as(sub, unit, so, clicked, fow, &group, queued);
                    }
                }
            }
            self.units[unit].order_flags |= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_refusal_table_covers_gathering_and_building_orders() {
        for o in [0x00, 0x1e, 0x51, 0x55, 0x59] {
            assert!(!targeted_order_allowed(o), "{o:#x}");
        }
        for o in [0x06, 0x08, 0x0e, 0x27, 0x28, 0x54, 0x5a, 0x9c, 0xb1] {
            assert!(targeted_order_allowed(o), "{o:#x}");
        }
    }
}
