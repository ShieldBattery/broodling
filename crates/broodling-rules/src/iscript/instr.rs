use crate::ids::{ImageId, SpriteId, WeaponId};

/// One iscript instruction.
///
/// Jump and call targets are indices into `generated::iscript::INSTRS`; sequential execution
/// moves to index + 1. Variants with a single operand are tuple variants, with several they are
/// struct variants. Offsets `x` and `y` are signed pixels.
///
/// `PlaySoundRandom` and `AttackMelee` carry only how many sound ids the game stored. The
/// simulation draws a random index below the count but never uses which sound it picked, so the
/// ids are dropped deliberately.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Instr {
    PlayFrame(u16),
    PlayFrameTile(u16),
    SetHorizontalPosition(i8),
    SetVerticalPosition(i8),
    SetPosition {
        x: i8,
        y: i8,
    },
    Wait(u8),
    WaitRandom {
        min: u8,
        max: u8,
    },
    Goto(u16),
    ImageOverlay {
        image: ImageId,
        x: i8,
        y: i8,
    },
    ImageUnderlay {
        image: ImageId,
        x: i8,
        y: i8,
    },
    ImageOverlayOriginal(ImageId),
    SwitchUnderlay(ImageId),
    ImageOverlayUseLo {
        image: ImageId,
        lo_table: u8,
        index: i8,
    },
    ImageUnderlayUseLo {
        image: ImageId,
        lo_table: u8,
        index: i8,
    },
    SpriteOverlay {
        sprite: SpriteId,
        x: i8,
        y: i8,
    },
    HighSpriteOverlay {
        sprite: SpriteId,
        x: i8,
        y: i8,
    },
    LowSpriteUnderlay {
        sprite: SpriteId,
        x: i8,
        y: i8,
    },
    UnusedFlingyUnstable(u16),
    /// Despite the historical opcode name this uses no overlay-offset table: it is a plain sprite
    /// underlay at the `x`, `y` offsets.
    SpriteUnderlayUseLo {
        sprite: SpriteId,
        x: i8,
        y: i8,
    },
    SpriteUnderlay {
        sprite: SpriteId,
        x: i8,
        y: i8,
    },
    SpriteOverlayUseLo {
        sprite: SpriteId,
        lo_table: u8,
    },
    End,
    SetFlipState(u8),
    PlaySound(u16),
    /// Plays one of `count` sounds, chosen at random.
    PlaySoundRandom(u8),
    PlaySoundBetween {
        min: u16,
        max: u16,
    },
    DoMissileDamage,
    /// Deals melee damage and plays one of `count` sounds, chosen at random.
    AttackMelee(u8),
    FollowMainGraphic,
    RandomConditionalJump {
        chance: u8,
        target: u16,
    },
    TurnCounterClockwise(u8),
    TurnClockwise(u8),
    TurnOnceClockwise,
    TurnRandom(u8),
    SetSpawnFrame(u8),
    SignalOrder(u8),
    /// Fires nothing without a target; 1 fires the ground weapon, anything else the air weapon.
    AttackWith(u8),
    /// `AttackWith` using the air weapon if the target is airborne, else the ground weapon.
    Attack,
    /// Fires the current order's weapon if the spell order is still valid.
    CastSpell,
    /// Creates the weapon's bullet at the order target's position; no target unit needed.
    UseWeapon(WeaponId),
    Move(u8),
    /// Clears the flag that makes the attack code refuse a new attack.
    GotoRepeatAttack,
    EngineFrame(u8),
    EngineSet(u8),
    /// Clears a UI-only flag for the move-order cursor marker. No simulation effect.
    ClearCursorMarker,
    NoBreakCodeStart,
    NoBreakCodeEnd,
    IgnoreRest,
    /// Sets the ground weapon's forward offset for the rest of the game, then `AttackWith(1)`.
    AttackShiftProjectiles(u8),
    TempRemoveGraphicStart,
    TempRemoveGraphicEnd,
    SetFlingyDirection(u8),
    Call(u16),
    Return,
    SetFlingySpeed(u16),
    CreateGasOverlays(u8),
    PowerupConditionalJump(u16),
    TriggerTargetRangeConditionalJump {
        distance: u16,
        target: u16,
    },
    TriggerTargetArcConditionalJump {
        angle: u8,
        tolerance: u16,
        target: u16,
    },
    CurrentDirectionConditionalJump {
        angle: u8,
        tolerance: u16,
        target: u16,
    },
    ImageUnderlayNextId {
        x: i8,
        y: i8,
    },
    LiftOffConditionalJump(u16),
    WarpOverlay(u16),
    OrderDone(u8),
    GroundSpriteOverlay {
        sprite: SpriteId,
        x: i8,
        y: i8,
    },
    /// No operands, no effect.
    Nop,
    DoGroundDamage,
}
