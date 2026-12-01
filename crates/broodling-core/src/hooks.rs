//! The narrow seams through which iscript reaches subsystems that do not exist yet.
//!
//! Each hook names what the game does at that point, records that the run left the exact
//! contract, and does the most neutral thing. Replacing a hook with the real subsystem is the
//! whole of wiring it in.

use crate::game::{Game, Inexact};
use crate::list::Slot;

impl Game {
    /// `CastSpell`: fire the current order's weapon if the spell order is still valid
    /// (orders, bullets). Nothing is fired.
    pub(crate) fn hook_cast_spell(&mut self, _unit: Slot) {
        self.mark_inexact(Inexact::Unsupported("casting a spell"));
    }

    /// `AttackMelee`: apply the ground weapon's damage to the order target (damage). The RNG
    /// draw that follows is made by the caller.
    pub(crate) fn hook_melee_damage(&mut self, _unit: Slot) {
        self.mark_inexact(Inexact::Unsupported("melee damage"));
    }
}
