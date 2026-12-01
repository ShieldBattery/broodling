//! Simple orders (`commands.md` 4.6): one order for every selected unit, in slot order, that
//! passes `check_order_requirements` for it, queued or issued at once by the common queue rule.

use crate::flingy::Target;
use crate::game::Game;
use crate::orders::NO_FOW;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::{orders, techdata};

/// Orders a queued command cannot be queued behind (`unit_issue_or_queue_order_by_target_kind`).
const UNQUEUEABLE_CURRENT: [u8; 6] = [0x02, 0x03, 0x17, 0x5d, 0x98, 0xaf];
const STOP: OrderId = OrderId(0x01);
const RETURN_GAS: OrderId = OrderId(0x54);
const RETURN_MINERALS: OrderId = OrderId(0x5a);
const UNLOAD: OrderId = OrderId(0x6f);
const DECLOAK: OrderId = OrderId(0x6e);

/// `unit_cloaking_tech_id`: Personnel Cloaking for the Ghost family
/// (`unit_is_ghost_family`) and Infested Kerrigan, Cloaking Field for the Wraith
/// family, else none (0x2C).
const fn cloaking_tech(unit: u16) -> u8 {
    match unit {
        0x01 | 0x10 | 0x33 | 0x63 | 0x64 | 0x68 => 0x0a,
        0x08 | 0x15 => 0x09,
        _ => 0x2c,
    }
}

impl Game {
    /// Issue `order` with no target, queued when `queued` and the queue rule allows it.
    pub(crate) fn issue_or_queue_without_target(
        &mut self,
        unit: crate::list::Slot,
        order: OrderId,
        queued: bool,
    ) {
        let current = self.units[unit].order.0;
        let queue = queued
            && orders::QUEUEABLE[order.index()] == 1
            && !UNQUEUEABLE_CURRENT.contains(&current);
        if !queue {
            self.issue_immediate_order_without_target(unit, order);
        } else if !self.orders.is_low() && self.units[unit].order_queue_count < 8 {
            self.append_queued_order(unit, order, Target::default(), NO_FOW);
        }
    }

    /// Return cargo (0x1e): 0x5a for a worker carrying minerals, 0x54 for gas;
    /// other units are skipped.
    pub(crate) fn command_return_cargo(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection(player);
        for &unit in &sel[..n] {
            let c = self.units[unit].worker.cargo_flags;
            let order = if c & 0x2 != 0 {
                RETURN_MINERALS
            } else if c & 0x1 != 0 {
                RETURN_GAS
            } else {
                continue;
            };
            if self.check_order_requirements(order, player, unit) {
                self.issue_or_queue_without_target(unit, order, queued);
            }
        }
    }

    /// Hold Position (0x2b): the hold order of the type's family.
    pub(crate) fn command_hold_position(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection(player);
        for &unit in &sel[..n] {
            let order = OrderId(match self.units[unit].unit_id.0 {
                0x48 | 0x52 => 0x39,
                0x53 | 0x51 => 0x3e,
                0x2d | 0x31 => 0x6c,
                0x2f | 0x32 => 0x88,
                0x22 => 0xb2,
                _ => 0x6b,
            });
            if self.check_order_requirements(order, player, unit) {
                self.issue_or_queue_without_target(unit, order, queued);
            }
        }
    }

    /// Siege (0x26) and Unsiege (0x25): every tank (0x05, 0x17) not
    /// already in Siege Mode, or every sieged tank (0x1E, 0x19) not already in Tank Mode, that
    /// may use tech 5 gets 0x62 or 0x63. No order requirement check.
    pub(crate) fn command_siege(&mut self, player: u8, siege: bool, queued: bool) {
        let (sel, n) = self.command_selection(player);
        let (family, order): (&[u16], OrderId) = if siege {
            (&[0x05, 0x17], OrderId(0x62))
        } else {
            (&[0x1e, 0x19], OrderId(0x63))
        };
        for &unit in &sel[..n] {
            let u = &self.units[unit];
            if !family.contains(&u.unit_id.0) || u.order == order {
                continue;
            }
            if self.check_tech_use_requirements(5, player, unit) {
                self.issue_or_queue_without_target(unit, order, queued);
            }
        }
    }

    /// Unload all (0x28): 0x6F for every unit passing its order requirements
    /// (can transport) with a passenger that resolves.
    pub(crate) fn command_unload_all(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection(player);
        for &unit in &sel[..n] {
            if self.check_order_requirements(UNLOAD, player, unit) && self.has_passengers(unit) {
                self.issue_or_queue_without_target(unit, UNLOAD, queued);
            }
        }
    }

    /// Stim (0x36; `spells.md` 2.2): `try_activate_stim` on every selected unit
    /// passing Stim Packs' use requirement.
    pub(crate) fn command_stim(&mut self, player: u8) {
        let (sel, n) = self.command_selection(player);
        for &unit in &sel[..n] {
            if !self.check_tech_use_requirements(0, player, unit) {
                continue;
            }
            if self.units[unit].flingy.hp <= 0xa00 {
                continue;
            }
            // The sound: `rand_between_synced`, a single draw (source 0x1F).
            self.rng.draw();
            self.damage_unit(unit, 0xa00, crate::list::Slot::NONE, 0xff, true);
            if self.units[unit].stim_timer < 37 {
                self.units[unit].stim_timer = 37;
                self.update_unit_speed(unit);
            }
        }
    }

    /// Cloak (0x21, `recv_cloak`; `vision.md` 1.9): each selected unit allowed its
    /// cloaking tech runs `start_cloaking`: unless already needing detection, it
    /// pays the tech's energy now and takes the Cloak secondary order.
    pub(crate) fn command_cloak(&mut self, player: u8) {
        let (sel, n) = self.command_selection(player);
        for &unit in &sel[..n] {
            let tech = cloaking_tech(self.units[unit].unit_id.0);
            if !self.check_tech_use_requirements(tech, player, unit) {
                continue;
            }
            let u = &self.units[unit];
            if u.status_flags & status::REQUIRES_DETECTOR != 0 {
                continue;
            }
            let Some(&cost) = techdata::ENERGY_COST.get(usize::from(tech)) else {
                continue;
            };
            let cost = cost << 8;
            if u.energy < cost {
                continue;
            }
            self.units[unit].energy -= cost;
            self.set_secondary_order(unit, crate::orders::id::CLOAK);
        }
    }

    /// Decloak (0x22, `recv_decloak`): the same requirement, then the Decloak
    /// secondary order, whose body drops the Cloak.
    pub(crate) fn command_decloak(&mut self, player: u8) {
        let (sel, n) = self.command_selection(player);
        for &unit in &sel[..n] {
            let tech = cloaking_tech(self.units[unit].unit_id.0);
            if self.check_tech_use_requirements(tech, player, unit) {
                self.set_secondary_order(unit, DECLOAK);
            }
        }
    }

    /// Alliance (0x0e; `commands.md` 4.12): the player's row of twelve 2-bit values. Whether a
    /// game allows the command is not modelled; a command that leaves the row as it is changes
    /// nothing either way, and only a change is reported.
    pub(crate) fn command_alliance(&mut self, player: u8, values: u32) {
        let p = usize::from(player);
        let row: [u8; 12] = core::array::from_fn(|j| ((values >> (2 * j)) & 3) as u8);
        if self.players.alliances.get(p) != Some(&row) {
            // later: the allowed test (template, tournament, matchmaker), the write, and the
            // dropped targets of units newly allied.
            self.mark_inexact(crate::game::Inexact::Unsupported("an alliance change"));
        }
    }

    /// Shared vision (0x0d, `recv_shared_vision_command`; `commands.md` 4.12): the
    /// player's word becomes `mask | 1 << player | (old & 0xff00)`, from the low byte of the wire
    /// value. Each requested bit's `can_change_shared_vision_between_players` always passes in a
    /// replay. Nothing else happens: the new vision applies from the next reveal and detection.
    pub(crate) fn command_shared_vision(&mut self, player: u8, mask: u16) {
        let p = usize::from(player);
        let Some(&old) = self.players.shared_vision.get(p) else {
            return;
        };
        self.players.shared_vision[p] = u32::from(mask & 0xff) | (1 << player) | (old & 0xff00);
    }

    /// Stop (0x1a): order 0x01.
    pub(crate) fn command_stop(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection(player);
        for &unit in &sel[..n] {
            if self.check_order_requirements(STOP, player, unit) {
                self.issue_or_queue_without_target(unit, STOP, queued);
            }
        }
    }
}
