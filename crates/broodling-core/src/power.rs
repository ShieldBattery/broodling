//! Pylon power (`construction.md` 1.1.4, 1.4.3; `orders.md` 0xA4): the pylon list, the psi field
//! mask, the power test and the power refresh of kernel pass 12.

use crate::game::Game;
use crate::list::{ChooseAfter, Link, List, Slot};
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::{OrderId, SpriteId, UnitId};

/// units.dat special ability flag: the building needs psi.
const REQUIRES_PSI: u32 = 0x8_0000;
/// units.dat group flags.
const ZERG: u8 = 0x1;
const PROTOSS: u8 = 0x4;
/// The pylon's aura sprite.
const AURA: SpriteId = SpriteId(0x141);

/// Half the field in pixels: 8 by 5 cells of 32.
const HW: i32 = 256;
const HH: i32 = 160;
/// The psi field, 16 columns by 10 rows, one bit per 32-pixel cell, bit `c` of row `r` for
/// column `c` (left to right). Built by the game at start from frame 0 of `thingy\Juice01.grp`
/// (252 by 154): the frame is the top-right quadrant, mirrored both ways. Computed from the
/// extracted GRP with the binary's sampling (pixel `(15 + 32 i, 16 + 32 j)`); its bottom-right
/// quadrant equals OpenBW's `psi_field_mask`.
const PSI_FIELD: [u16; 10] = [
    0b0000_0111_1110_0000,
    0b0011_1111_1111_1100,
    0b0111_1111_1111_1110,
    0b1111_1111_1111_1111,
    0b1111_1111_1111_1111,
    0b1111_1111_1111_1111,
    0b1111_1111_1111_1111,
    0b0111_1111_1111_1110,
    0b0011_1111_1111_1100,
    0b0000_0111_1110_0000,
];

/// Whether `(x, y)` is inside the field of a pylon at `(px, py)`.
pub(crate) fn in_psi_field(px: i32, py: i32, x: i32, y: i32) -> bool {
    if (px - x).abs() >= HW || (py - y).abs() >= HH {
        return false;
    }
    let col = (HW + x - px) / 32;
    let row = (HH + y - py) / 32;
    PSI_FIELD[row as usize] & (1 << (15 - col)) != 0
}

/// The pylon list: linked at the head when a pylon's power starts.
#[derive(Clone, Debug)]
pub struct Pylons {
    pub list: List,
    pub links: Box<[Link]>,
    /// Each pylon's aura sprite (unit +0x128), or [`Slot::NONE`].
    pub auras: Box<[Slot]>,
}

impl Pylons {
    pub fn new(unit_capacity: usize) -> Self {
        Self {
            list: List::EMPTY,
            links: vec![Link::UNLINKED; unit_capacity].into_boxed_slice(),
            auras: vec![Slot::NONE; unit_capacity].into_boxed_slice(),
        }
    }

    /// Whether the unit is on the list (the head, or with a link).
    fn contains(&self, unit: Slot) -> bool {
        let l = self.links[unit.index()];
        self.list.head() == unit || l.next.is_some() || l.prev.is_some()
    }
}

impl Game {
    /// `unit_type_has_pylon_power_at(type, x, y, player)`.
    pub(crate) fn has_pylon_power_at(&self, ty: UnitId, x: i32, y: i32, player: u8) -> bool {
        if units::SPECIAL_ABILITY_FLAGS[ty.index()] & REQUIRES_PSI == 0 {
            return true;
        }
        self.pylons.list.iter(&self.pylons.links).any(|p| {
            let pos = self.unit_pos(p);
            self.units[p].player == player && in_psi_field(i32::from(pos.x), i32::from(pos.y), x, y)
        })
    }

    /// 0xA4 Initing Psi Provider (`order_init_pylon_power`), gated: link the pylon at
    /// the head, add its aura sprite and flag the refresh, unless it is linked already; then the
    /// return-to-idle order twice over.
    pub(crate) fn order_init_pylon_power(&mut self, unit: Slot) {
        if !self.pylons.contains(unit) {
            self.pylons.list.push_head(&mut self.pylons.links, unit);
            // `add_pylon_aura`: a plain sprite at the pylon, player 0, elevation 1.
            // In a replay (and in a live game for another player's pylon) it is hidden with an
            // empty visibility mask; only the local player's pylons show it, by the UI's choice.
            // Witnessed: every aura in polestar-f3800 onwards reads flags 0x20, mask 0.
            let pos = self.unit_pos(unit);
            let aura = self.create_sprite(AURA, pos.x.into(), pos.y.into(), 0);
            if let Some(s) = aura {
                self.set_sprite_elevation(s, 1);
                self.sprites[s].flags |= crate::sprite::sprite_flags::HIDDEN;
                self.set_sprite_visibility(s, 0);
            }
            self.pylons.auras[unit.index()] = aura.unwrap_or(Slot::NONE);
            self.pylon_refresh = true;
        }
        let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
        self.issue_immediate_order_without_target(unit, idle);
        self.begin_next_clearing(unit);
    }

    /// A pylon's part of `unit_death_cleanup` (`death.md` 1.5 step 2): its aura destroyed,
    /// unlinked from the pylon list (`unlink_pylon_from_power_list`), and the power
    /// refresh flagged, even for a pylon that never powered up.
    pub(crate) fn pylon_death(&mut self, unit: Slot) {
        let aura = core::mem::replace(&mut self.pylons.auras[unit.index()], Slot::NONE);
        if aura.is_some() {
            self.destroy_sprite(aura);
        }
        if self.pylons.contains(unit) {
            self.pylons.list.unlink(&mut self.pylons.links, unit);
            self.pylons.links[unit.index()] = Link::UNLINKED;
        }
        self.pylon_refresh = true;
    }

    /// Pass 12, `update_protoss_building_power`, when flagged.
    pub(crate) fn update_protoss_building_power(&mut self) {
        if !self.pylon_refresh {
            return;
        }
        let mut walk = ChooseAfter::new(&self.units.active);
        while let Some(u) = walk.advance(&self.units.links) {
            let r = &self.units[u];
            let g = units::STAR_EDIT_GROUP_FLAGS[r.unit_id.index()];
            let kind = self.players.kinds[usize::from(r.player)];
            if r.status_flags & status::GROUNDED_BUILDING == 0
                || g & PROTOSS == 0
                || g & ZERG != 0
                || kind == 3
            {
                continue;
            }
            let was_disabled = r.status_flags & status::DISABLED != 0;
            let completed = r.status_flags & status::COMPLETED != 0;
            let pos = self.unit_pos(u);
            let powered = self.has_pylon_power_at(r.unit_id, pos.x.into(), pos.y.into(), r.player);
            if powered {
                self.units[u].status_flags &= !status::DISABLED;
                if completed && was_disabled {
                    self.unit_set_animation(u, Animation::Enable, true);
                    // `unit_is_constructing_order_target` (order 0x1F on an
                    // incomplete target) or `unit_is_upgrading`; research is not
                    // tested.
                    let r = &self.units[u];
                    let t = r.order_target.unit;
                    let constructing = r.order.0 == 0x1f
                        && t.is_some()
                        && self.units[t].status_flags & status::COMPLETED == 0;
                    if constructing || r.building.upgrade != 0x3d {
                        self.unit_set_animation(u, Animation::IsWorking, true);
                    }
                }
            } else {
                self.units[u].status_flags |= status::DISABLED;
                self.reset_unbreakable_iscript(u);
                if completed && !was_disabled {
                    self.unit_set_animation(u, Animation::Disable, true);
                }
            }
        }
        self.pylon_refresh = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_is_256_by_160_with_cut_corners() {
        assert!(in_psi_field(1000, 1000, 1000, 1000));
        assert!(in_psi_field(1000, 1000, 1000 - 255, 1000));
        assert!(!in_psi_field(1000, 1000, 1000 - 256, 1000));
        assert!(!in_psi_field(1000, 1000, 1000, 1000 + 160));
        // The top-left cell row 0 column 0 is empty; column 5 of row 0 is set.
        assert!(!in_psi_field(1000, 1000, 1000 - 250, 1000 - 150));
        assert!(in_psi_field(1000, 1000, 1000 - 90, 1000 - 150));
    }

    #[test]
    fn the_mask_is_symmetric() {
        for (r, row) in PSI_FIELD.iter().enumerate() {
            assert_eq!(*row, PSI_FIELD[9 - r]);
            assert_eq!(row.reverse_bits(), *row);
        }
    }
}
