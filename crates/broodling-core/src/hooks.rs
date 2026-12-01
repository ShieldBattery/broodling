//! The narrow seams through which iscript reaches subsystems that do not exist yet.
//!
//! Each hook names what the game does at that point, records that the run left the exact
//! contract, and does the most neutral thing. Replacing a hook with the real subsystem is the
//! whole of wiring it in.

use crate::game::{Game, Inexact};
use crate::iscript::WeaponSlot;
use crate::list::Slot;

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

    /// `AttackMelee`: apply the ground weapon's damage to the order target (damage). The RNG
    /// draw that follows is made by the caller.
    pub(crate) fn hook_melee_damage(&mut self, _unit: Slot) {
        self.mark_inexact(Inexact::Unsupported("melee damage"));
    }

    /// `DoMissileDamage` / `DoGroundDamage` (`do_missile_damage`, `weapons.md` 5.2): the
    /// bullet's explosion by its weapon's effect. Effect 0 (the harvest weapons) does nothing;
    /// the others need damage, splash and the spells.
    pub(crate) fn hook_bullet_damage(&mut self, bullet: Slot) {
        let w = self.bullets[bullet].weapon;
        if broodling_rules::generated::weapons::HIT_TYPE[w.index()] != 0 {
            self.mark_inexact(Inexact::Unsupported("bullet damage"));
        }
    }
}
