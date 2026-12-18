//! Who a unit reveals for and how far (vision.md 1.4, 1.5), as pure functions of rules data and
//! the parts of unit state they read.

use broodling_rules::generated::units::SIGHT_RANGE;
use broodling_rules::{OrderId, UnitId, UpgradeId};

/// The unit state `get_sight_range` reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SightState {
    /// A landed building (unit flag 0x2), not completed, and not a Zerg building morphing.
    pub unfinished_building: bool,
    /// Blinded by Optical Flare. Pass false to ignore blindness; reveals never do.
    pub blind: bool,
    /// The owner has a nonzero level of the type's [`sight_upgrade`].
    pub sight_upgraded: bool,
}

/// The upgrade that raises a type's sight to 11: Ocular Implants, Antennae, Apial Sensors,
/// Sensor Array.
pub const fn sight_upgrade(unit: UnitId) -> Option<UpgradeId> {
    match unit.0 {
        0x01 => Some(UpgradeId(0x14)),
        0x2a => Some(UpgradeId(0x19)),
        0x46 => Some(UpgradeId(0x29)),
        0x54 => Some(UpgradeId(0x26)),
        _ => None,
    }
}

/// `get_sight_range` (1.4), in tiles.
pub fn sight_range(unit: UnitId, state: SightState) -> u8 {
    if state.unfinished_building {
        4
    } else if state.blind {
        2
    } else if state.sight_upgraded && sight_upgrade(unit).is_some() {
        11
    } else {
        SIGHT_RANGE[unit.index()]
    }
}

const NUCLEAR_MISSILE: UnitId = UnitId(0x0e);
const FLAG_REVEALER: (UnitId, OrderId) = (UnitId(0xd7), OrderId(0x11));

/// The player mask `reveal_unit_area` and `show_unit` reveal for (1.5), or `None` for no
/// reveal. `parasites` has bit n set when player n parasited the unit; `carries_flag` is
/// `unit_or_transport_carries_flag`. The mask can exceed 0xff only through shared vision words
/// with high bits, and the reveal then does nothing.
pub fn reveal_mask(
    unit: UnitId,
    order: OrderId,
    owner: u8,
    parasites: u8,
    shared_vision: &[u32; 12],
    carries_flag: bool,
) -> Option<u32> {
    if (owner >= 8 && parasites == 0) || unit == NUCLEAR_MISSILE {
        return None;
    }
    if carries_flag || (unit, order) == FLAG_REVEALER {
        return Some(0xff);
    }
    let mut mask = u32::from(parasites);
    if owner < 8 {
        mask |= shared_vision[usize::from(owner)];
    }
    // The game walks players 0 to 11, but the parasite byte has bits only for 0 to 7.
    if parasites != 0 {
        for (p, &word) in shared_vision.iter().enumerate().take(8) {
            if parasites & (1 << p) != 0 {
                mask |= word;
            }
        }
    }
    Some(mask)
}
