//! Simple orders (`commands.md` 4.6): one order for every selected unit, in slot order, that
//! passes `check_order_requirements` for it, queued or issued at once by the common queue rule.

use crate::events::{Action, Phase, Refusal};
use crate::flingy::Target;
use crate::game::Game;
use crate::list::Slot;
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

/// The Nuclear Missile unit type.
const NUCLEAR_MISSILE: u16 = 0x0e;

impl Game {
    /// The queue rule of `unit_issue_or_queue_order_by_target_kind`: a queued command queues
    /// `order` when the order is queueable and the unit's current order can be queued behind.
    pub(super) fn queues(&self, unit: crate::list::Slot, order: OrderId, queued: bool) -> bool {
        queued
            && orders::QUEUEABLE[order.index()] == 1
            && !UNQUEUEABLE_CURRENT.contains(&self.units[unit].order.0)
    }

    /// Issue `order` with no target, queued when `queued` and the queue rule allows it.
    pub(crate) fn issue_or_queue_without_target(
        &mut self,
        unit: crate::list::Slot,
        order: OrderId,
        queued: bool,
    ) {
        if !self.queues(unit, order, queued) {
            self.issue_immediate_order_without_target(unit, order);
        } else if !self.orders.is_low() && self.units[unit].order_queue_count < 8 {
            self.append_queued_order(unit, order, Target::default(), NO_FOW);
        } else {
            let full = Refusal::QueueFull;
            self.event_refused(unit, Action::Order(order.0), None, Phase::Command, full);
        }
    }

    /// Return cargo (0x1e): 0x5a for a worker carrying minerals, 0x54 for gas;
    /// other units are skipped.
    pub(crate) fn command_return_cargo(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            let c = self.units[unit].worker.cargo_flags;
            let order = if c & 0x2 != 0 {
                RETURN_MINERALS
            } else if c & 0x1 != 0 {
                RETURN_GAS
            } else {
                continue;
            };
            if self.command_may_order(order, player, unit, None) {
                self.issue_or_queue_without_target(unit, order, queued);
            }
        }
    }

    /// Carrier Stop (0x1b), Reaver Stop (0x1c) and Order Nothing
    /// (0x1d, `recv_order_nothing`): 0x34, 0x07 or 0x17, at once, for every selected
    /// unit passing its order requirements.
    pub(crate) fn command_hangar_stop(&mut self, player: u8, order: OrderId) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            if self.command_may_order(order, player, unit, None) {
                self.issue_immediate_order_without_target(unit, order);
            }
        }
    }

    /// Hold Position (0x2b): the hold order of the type's family.
    pub(crate) fn command_hold_position(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            let order = OrderId(match self.units[unit].unit_id.0 {
                0x48 | 0x52 => 0x39,
                0x53 | 0x51 => 0x3e,
                0x2d | 0x31 => 0x6c,
                0x2f | 0x32 => 0x88,
                0x22 => 0xb2,
                _ => 0x6b,
            });
            if self.command_may_order(order, player, unit, None) {
                self.issue_or_queue_without_target(unit, order, queued);
            }
        }
    }

    /// Siege (0x26) and Unsiege (0x25): every tank (0x05, 0x17) not
    /// already in Siege Mode, or every sieged tank (0x1E, 0x19) not already in Tank Mode, that
    /// may use tech 5 gets 0x62 or 0x63. No order requirement check.
    pub(crate) fn command_siege(&mut self, player: u8, siege: bool, queued: bool) {
        let (sel, n) = self.command_selection();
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
            if self.command_may_use(5, player, unit, None) {
                self.issue_or_queue_without_target(unit, order, queued);
            }
        }
    }

    /// Unload all (0x28): 0x6F for every unit passing its order requirements
    /// (can transport) with a passenger that resolves.
    pub(crate) fn command_unload_all(&mut self, player: u8, queued: bool) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            if self.command_may_order(UNLOAD, player, unit, None) && self.has_passengers(unit) {
                self.issue_or_queue_without_target(unit, UNLOAD, queued);
            }
        }
    }

    /// Stim (0x36; `spells.md` 2.2): `try_activate_stim` on every selected unit
    /// passing Stim Packs' use requirement.
    pub(crate) fn command_stim(&mut self, player: u8) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            if self.command_may_use(0, player, unit, None) && !self.try_activate_stim(unit) {
                let (stim, reason) = (Action::Use(0), Refusal::HitPoints);
                self.event_refused(unit, stim, None, Phase::Command, reason);
            }
        }
    }

    /// `try_activate_stim`: above 10 hit points, the sound's draw, 10 damage and
    /// at least 37 frames of stim. Whether it did.
    pub(crate) fn try_activate_stim(&mut self, unit: crate::list::Slot) -> bool {
        if self.units[unit].flingy.hp <= 0xa00 {
            return false;
        }
        // The sound: `rand_between_synced`, a single draw (source 0x1F).
        self.rng.draw();
        self.damage_unit(
            unit,
            0xa00,
            crate::list::Slot::NONE,
            0xff,
            true,
            crate::events::DamageCause::StimPacks,
        );
        if self.units[unit].stim_timer < 37 {
            self.units[unit].stim_timer = 37;
            self.update_unit_speed(unit);
        }
        true
    }

    /// Cancel Nuke (0x2E, `recv_cancel_nuke`; `commands.md` 4.9): every selected
    /// unit of the Ghost family, whoever owns it, whose connected unit is a Nuclear Missile has
    /// both links cleared (`cancel_unit_nuclear_strike`). Nothing is refunded.
    pub(crate) fn command_cancel_nuke(&mut self) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            // `unit_is_ghost_family`: Ghost, Sarah Kerrigan, Samir Duran,
            // Infested Kerrigan, Alexei Stukov.
            if !matches!(self.units[unit].unit_id.0, 0x01 | 0x10 | 0x63 | 0x64 | 0x68) {
                continue;
            }
            let m = self.units[unit].connected;
            if m.is_none() || self.units[m].unit_id.0 != NUCLEAR_MISSILE {
                continue;
            }
            self.units[unit].connected = crate::list::Slot::NONE;
            self.units[m].connected = crate::list::Slot::NONE;
        }
    }

    /// Unload (0x29 and 0x62, `recv_unload`; `commands.md` 4.10): the tag names the
    /// passenger, which must be live, have a related transport, be in it, and belong to the
    /// commanding player; then `try_unload_unit`. The transport's owner is not checked.
    pub(crate) fn command_unload(&mut self, player: u8, passenger: u32) {
        let Some(p) = self.unit_from_command_tag(passenger) else {
            return;
        };
        let u = &self.units[p];
        if u.connected.is_some()
            && u.status_flags & crate::unit::status::LOADED != 0
            && u.player == player
            && !self.try_unload_unit(p)
        {
            self.event_unload_refused(p);
        }
    }

    /// Cloak (0x21, `recv_cloak`; `vision.md` 1.9): each selected unit allowed its
    /// cloaking tech runs `start_cloaking`: unless already needing detection, it
    /// pays the tech's energy now and takes the Cloak secondary order.
    pub(crate) fn command_cloak(&mut self, player: u8) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            let tech = cloaking_tech(self.units[unit].unit_id.0);
            if self.command_may_use(tech, player, unit, None) && !self.start_cloaking(unit) {
                let (cloak, reason) = (Action::Use(tech), Refusal::Energy);
                self.event_refused(unit, cloak, None, Phase::Command, reason);
            }
        }
    }

    /// `start_cloaking`: a unit not already needing detection pays its cloaking
    /// tech's energy and takes the Cloak secondary order. False if it lacks the energy.
    pub(crate) fn start_cloaking(&mut self, unit: crate::list::Slot) -> bool {
        let u = &self.units[unit];
        if u.status_flags & status::REQUIRES_DETECTOR != 0 {
            return true;
        }
        let tech = usize::from(cloaking_tech(u.unit_id.0));
        if tech >= techdata::COUNT {
            return true;
        }
        let cost = self.tech_energy(tech) << 8;
        if self.lacks_energy(unit, cost) {
            return false;
        }
        self.spend_energy(unit, cost);
        self.set_secondary_order(unit, crate::orders::id::CLOAK);
        true
    }

    /// `unit_cloaking_tech_id`.
    pub(crate) fn cloaking_tech_of(&self, unit: crate::list::Slot) -> u8 {
        cloaking_tech(self.units[unit].unit_id.0)
    }

    /// Decloak (0x22, `recv_decloak`): the same requirement, then the Decloak
    /// secondary order, whose body drops the Cloak.
    pub(crate) fn command_decloak(&mut self, player: u8) {
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            let tech = cloaking_tech(self.units[unit].unit_id.0);
            if self.command_may_use(tech, player, unit, None) {
                self.set_secondary_order(unit, DECLOAK);
            }
        }
    }

    /// Alliance (0x0e, `recv_alliance`; `commands.md` 4.12): where the game allows
    /// alliances, the player's row becomes the twelve 2-bit values; then each of the player's
    /// units whose order uses weapon targeting drops a target now allied that is no longer an
    /// enemy (`unit_clear_order_target_if_not_enemy`). The relation cache rebuilt in
    /// between is the local view's.
    pub(crate) fn command_alliance(&mut self, player: u8, values: u32) {
        if !self.alliances_allowed {
            return;
        }
        let p = usize::from(player);
        let Some(row) = self.players.alliances.get_mut(p) else {
            return;
        };
        *row = core::array::from_fn(|j| ((values >> (2 * j)) & 3) as u8);
        self.fix_weapon_orders_for_related_targets(player);
    }

    /// `fix_weapon_orders_for_related_targets`: each of the player's units whose
    /// order uses weapon targeting drops a target the player is now allied with that is no
    /// longer an enemy.
    pub(crate) fn fix_weapon_orders_for_related_targets(&mut self, player: u8) {
        let p = usize::from(player);
        let mut units = self.query.take();
        units.extend(self.units.player_units(player));
        for &u in &units {
            let t = self.units[u].order_target.unit;
            if t.is_none() || orders::USE_WEAPON_TARGETING[self.units[u].order.index()] == 0 {
                continue;
            }
            let allied = self.players.alliances[p][usize::from(self.units[t].player)] != 0;
            if allied && !self.units_are_enemies(u, t) {
                self.units[u].order_target.unit = Slot::NONE;
            }
        }
        units.clear();
        self.query.give(units);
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
        let (sel, n) = self.command_selection();
        for &unit in &sel[..n] {
            if self.command_may_order(STOP, player, unit, None) {
                self.issue_or_queue_without_target(unit, STOP, queued);
            }
        }
    }
}
