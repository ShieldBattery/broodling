//! An Archon or Dark Archon request (`ai_try_start_unit_spending_request` for
//! ids 0x44 and 0x3F; `computer-ai-military.md` 3.3): no producer makes it, two of the player's
//! templar are ordered to merge.

use super::UnitAi;
use crate::game::Game;
use crate::list::Slot;
use crate::unit::status;
use broodling_rules::OrderId;

const HIGH_TEMPLAR: u16 = 0x43;
const DARK_TEMPLAR: u16 = 0x3d;
const ARCHON: u16 = 0x44;
const ARCHON_WARP: OrderId = OrderId(0x69);
const DARK_ARCHON_MELD: OrderId = OrderId(0xb7);
/// The region states a ready templar stands in: 0, 4, 5, 8 and 9.
const READY_STATES: u32 = 0x331;

impl Game {
    /// The meld request at the top of the heap: the pair found merges and the request is
    /// completed, or with no pair it is discarded. Never a start.
    pub(super) fn ai_start_meld(&mut self, p: usize, id: u16) {
        let high = id == ARCHON;
        match self.find_ai_templars_for_meld(p as u8, high) {
            Some((a, b)) => {
                let order = if high { ARCHON_WARP } else { DARK_ARCHON_MELD };
                self.issue_immediate_order_targeting(a, order, b);
                self.issue_immediate_order_targeting(b, order, a);
                self.finish_request(p, true);
            }
            None => self.finish_request(p, false),
        }
    }

    /// `find_ai_high_templars_for_meld` and `find_ai_dark_templars_for_meld`:
    /// over the player's completed templar of the type, not loaded and not
    /// already merging, with AI, the first two "ready" ones in list order: a guard, or (a High
    /// Templar with 75 energy or more) a military unit whose region is in state 0, 4, 5, 8 or
    /// 9. Without two, a fallback pair from the military ones: the two of least energy for
    /// High Templar (each new least taking the first place and dropping the old), the first
    /// and the last for Dark Templar.
    fn find_ai_templars_for_meld(&self, p: u8, high: bool) -> Option<(Slot, Slot)> {
        let (ty, merging) = if high {
            (HIGH_TEMPLAR, ARCHON_WARP)
        } else {
            (DARK_TEMPLAR, DARK_ARCHON_MELD)
        };
        let mut ready = None;
        let (mut first, mut second) = ((Slot::NONE, 9999u32), (Slot::NONE, 9999u32));
        for u in self.units.player_units(p) {
            let r = &self.units[u];
            if self.removed_or_dying(u)
                || r.unit_id.0 != ty
                || r.status_flags & status::COMPLETED == 0
                || r.status_flags & status::LOADED != 0
                || r.order == merging
            {
                continue;
            }
            let found = match self.unit_ai(u) {
                UnitAi::Guard(_) => true,
                UnitAi::Military(m) => {
                    let energy = u32::from(r.energy >> 8);
                    if high {
                        if first.0.is_none() || energy < first.1 {
                            first = (u, energy);
                        } else if second.0.is_none() || energy < second.1 {
                            second = (u, energy);
                        }
                    } else if first.0.is_none() {
                        first.0 = u;
                    } else {
                        second.0 = u;
                    }
                    let (rp, rr) = self.ai().military.rec[usize::from(m)].region;
                    let state = u32::from(self.ai().region(rp, rr).state);
                    (!high || energy >= 75) && state <= 9 && READY_STATES >> state & 1 != 0
                }
                _ => false,
            };
            if found {
                match ready {
                    None => ready = Some(u),
                    Some(a) => return Some((a, u)),
                }
            }
        }
        (first.0.is_some() && second.0.is_some()).then_some((first.0, second.0))
    }
}
