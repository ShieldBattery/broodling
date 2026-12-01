//! The narrow seams through which iscript reaches subsystems that do not exist yet.
//!
//! Each hook names what the game does at that point, records that the run left the exact
//! contract, and does the most neutral thing. Replacing a hook with the real subsystem is the
//! whole of wiring it in.

use crate::game::Game;
use crate::list::Slot;

impl Game {
    /// `AttackMelee`: apply the ground weapon's damage to the order target. The RNG draw that
    /// follows is made by the caller.
    pub(crate) fn hook_melee_damage(&mut self, unit: Slot) {
        self.apply_melee_weapon_damage(unit);
    }
}
