//! Speed and cooldown upgrades (`unit-timers.md` 3.7): the per-unit flags, the buffed flingy
//! speeds, and an upgrade reaching the units that already exist (`production.md` 1.5).

use super::status;
use crate::game::Game;
use crate::list::Slot;
use broodling_rules::generated::{flingy, units};

/// The shared modifier: stim and the speed flag add one each, ensnare takes one away.
fn modifier(u: &super::Unit) -> i32 {
    i32::from(u.stim_timer != 0) + i32::from(u.status_flags & status::SPEED_UPGRADE != 0)
        - i32::from(u.ensnare_timer != 0)
}

/// `unit_buffed_flingy_speed`.
pub(crate) fn buffed_top_speed(id: u16, base: u32, m: i32) -> u32 {
    if m > 0 {
        if matches!(id, 0x46 | 0x50 | 0x58) {
            return 0x6ab;
        }
        (base + (base >> 1)).max(0x355)
    } else if m < 0 {
        base >> 1
    } else {
        base
    }
}

/// `unit_buffed_acceleration` and `unit_buffed_turn_speed`: double,
/// or less a quarter, truncated to the field.
fn buffed(base: u32, m: i32) -> u32 {
    if m > 0 {
        base * 2
    } else if m < 0 {
        base - (base >> 2)
    } else {
        base
    }
}

/// The upgrades `player_gained_upgrade` applies to existing units: the types it reaches, and
/// whether it sets the cooldown flag (Adrenal Glands) instead of the speed flag.
fn upgrade_targets(upgrade: u8) -> Option<(&'static [u16], bool)> {
    Some(match upgrade {
        0x11 => (&[0x02, 0x13], false),
        0x1a => (&[0x2a], false),
        0x1b => (&[0x25], false),
        0x1c => (&[0x25], true),
        0x1d => (&[0x26], false),
        0x22 => (&[0x41], false),
        0x25 => (&[0x45], false),
        0x27 => (&[0x54], false),
        0x2a => (&[0x46], false),
        0x35 => (&[0x27, 0x30], false),
        _ => return None,
    })
}

impl Game {
    /// `unit_update_speed`: an iscript mover measures its Walking script; any
    /// other unit takes its buffed top speed, acceleration and turn rate.
    pub(crate) fn update_unit_speed(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let fid = usize::from(units::FLINGY[u.unit_id.index()]);
        if flingy::MOVEMENT_CONTROL[fid] >= 2 {
            return self.update_unit_speed_iscript(unit);
        }
        let m = modifier(u);
        let top = buffed_top_speed(u.unit_id.0, flingy::SPEED[fid], m);
        let acceleration = buffed(u32::from(flingy::ACCELERATION[fid]), m) as u16;
        let turn = buffed(u32::from(flingy::TURN_RADIUS[fid]), m) as u8;
        let f = &mut self.units[unit].flingy;
        f.top_speed = top;
        f.acceleration = acceleration;
        f.turn_rate = turn;
    }

    /// Set the speed flag and update, as each upgraded case of `unit_apply_speed_upgrades` does.
    fn speed_flag(&mut self, unit: Slot) {
        self.units[unit].status_flags |= status::SPEED_UPGRADE;
        self.update_unit_speed(unit);
    }

    /// `unit_apply_speed_upgrades`: the types with a speed or cooldown flag set
    /// by an upgrade or always, each followed by a speed update (a set flag updates twice); a
    /// type outside the table is left alone.
    pub(crate) fn apply_speed_upgrades(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let level = |up: u8| self.players.upgrade_level(u.player, up) != 0;
        let upgraded = match u.unit_id.0 {
            0x02 | 0x13 => level(0x11),
            0x26 => level(0x1d),
            0x27 => level(0x35),
            0x2a => level(0x1a),
            0x30 => self.brood_war,
            0x41 => level(0x22),
            0x45 => level(0x25),
            0x46 => level(0x2a),
            0x54 => level(0x27),
            0x35 | 0x39 | 0x4d | 0x50 | 0x58 | 0x67 => true,
            0x25 => {
                let cooldown = level(0x1c);
                if level(0x1b) {
                    self.speed_flag(unit);
                }
                if cooldown {
                    self.units[unit].status_flags |= status::COOLDOWN_UPGRADE;
                }
                return self.update_unit_speed(unit);
            }
            0x36 => {
                self.speed_flag(unit);
                self.units[unit].status_flags |= status::COOLDOWN_UPGRADE;
                return self.update_unit_speed(unit);
            }
            _ => return,
        };
        if upgraded {
            self.speed_flag(unit);
        }
        self.update_unit_speed(unit);
    }

    /// `player_gained_upgrade`: each unit of the owner's list, in list order, of a
    /// type the upgrade reaches gets the cooldown flag (Adrenal Glands) or the speed flag and a
    /// speed update. The 64-bit span hidden by anti-tamper code reads whole in the 32-bit build
    /// and writes nothing else.
    pub(crate) fn player_gained_upgrade(&mut self, player: u8, upgrade: u8) {
        let Some((types, cooldown)) = upgrade_targets(upgrade) else {
            return;
        };
        let mut cur = self.units.players[usize::from(player)].head();
        while let Some(unit) = cur.get() {
            cur = self.units.player_links[unit.index()].next;
            if !types.contains(&self.units[unit].unit_id.0) {
                continue;
            }
            if cooldown {
                self.units[unit].status_flags |= status::COOLDOWN_UPGRADE;
            } else {
                self.speed_flag(unit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffs_follow_the_modifier() {
        assert_eq!(buffed_top_speed(0x25, 0x500, 1), 0x780);
        assert_eq!(buffed_top_speed(0x25, 0x100, 1), 0x355, "at least 0x355");
        assert_eq!(buffed_top_speed(0x46, 0x500, 1), 0x6ab);
        assert_eq!(buffed_top_speed(0x25, 0x500, -1), 0x280);
        assert_eq!(buffed(100, 1), 200);
        assert_eq!(buffed(100, -1), 75);
        assert_eq!(buffed(100, 0), 100);
    }
}
