//! The narrow seams through which iscript reaches subsystems that do not exist yet.
//!
//! Each hook names what the game does at that point, records that the run left the exact
//! contract, and does the most neutral thing. Replacing a hook with the real subsystem is the
//! whole of wiring it in.

use crate::game::{Game, Inexact};
use crate::iscript::WeaponSlot;
use crate::list::Slot;
use broodling_rules::WeaponId;

impl Game {
    /// `AttackWith` / `Attack` / `AttackShiftProjectiles`: fire the unit's weapon in `slot` at
    /// its order target, twice if the weapon's damage factor is 2 (bullets, weapons). Nothing
    /// is fired.
    pub(crate) fn hook_fire_weapon(&mut self, _unit: Slot, _slot: WeaponSlot) {
        self.mark_inexact(Inexact::Unsupported("firing a weapon"));
    }

    /// `CastSpell`: fire the current order's weapon if the spell order is still valid
    /// (orders, bullets). Nothing is fired.
    pub(crate) fn hook_cast_spell(&mut self, _unit: Slot) {
        self.mark_inexact(Inexact::Unsupported("casting a spell"));
    }

    /// `UseWeapon`: create the weapon's bullet at the order target's position (bullets).
    pub(crate) fn hook_use_weapon(&mut self, _unit: Slot, _weapon: WeaponId) {
        self.mark_inexact(Inexact::Unsupported("UseWeapon"));
    }

    /// `AttackMelee`: apply the ground weapon's damage to the order target (damage). The RNG
    /// draw that follows is made by the caller.
    pub(crate) fn hook_melee_damage(&mut self, _unit: Slot) {
        self.mark_inexact(Inexact::Unsupported("melee damage"));
    }

    /// `DoMissileDamage` / `DoGroundDamage`: the bullet hits (damage).
    pub(crate) fn hook_bullet_damage(&mut self, _bullet: Slot) {
        self.mark_inexact(Inexact::Unsupported("bullet damage"));
    }
}
