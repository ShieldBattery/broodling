//! The iscript opcode table: operand layout and control flow of each opcode.
//!
//! Layouts follow neobrood's parser and OpenBW's loader (`ins_data`). Offsets are little-endian
//! `u16` byte offsets into `iscript.bin`.

/// How an operand is stored and emitted.
#[derive(Clone, Copy)]
pub enum Kind {
    I8,
    U8,
    U16,
    /// A `u16` emitted as `ImageId(..)`.
    Image,
    /// A `u16` emitted as `SpriteId(..)`.
    Sprite,
    /// A `u8` emitted as `WeaponId(..)`.
    Weapon,
    /// A `u16` byte offset of another instruction; emitted as its instruction index.
    Target,
    /// A `u16` in the file of which only the low byte is used; stored as `u8`. Decoding fails if
    /// the high byte is ever non-zero.
    LowByte,
    /// A `u8` count followed by that many `u16` sound ids. Only the count is kept.
    Sounds,
}

/// What an instruction does to the instruction pointer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Continues with the next instruction.
    Next,
    /// Never continues (`End`, `Return`).
    Stop,
    /// Always jumps to its target.
    Jump,
}

/// One opcode.
pub struct Op {
    pub code: u8,
    pub name: &'static str,
    pub fields: &'static [(&'static str, Kind)],
    pub flow: Flow,
}

use Flow::{Jump, Next, Stop};
use Kind::{I8, Image, LowByte, Sounds, Sprite, Target, U8, U16, Weapon};

const fn op(
    code: u8,
    name: &'static str,
    fields: &'static [(&'static str, Kind)],
    flow: Flow,
) -> Op {
    Op {
        code,
        name,
        fields,
        flow,
    }
}

const IMAGE_LO: &[(&str, Kind)] = &[("image", Image), ("lo_table", U8), ("index", I8)];
const IMAGE_XY: &[(&str, Kind)] = &[("image", Image), ("x", I8), ("y", I8)];
const SPRITE_XY: &[(&str, Kind)] = &[("sprite", Sprite), ("x", I8), ("y", I8)];

/// Every known opcode. Codes 12 and 62 are unused by the game and absent here.
pub static OPS: [Op; 67] = [
    op(0, "PlayFrame", &[("frame", U16)], Next),
    op(1, "PlayFrameTile", &[("frame", U16)], Next),
    op(2, "SetHorizontalPosition", &[("x", I8)], Next),
    op(3, "SetVerticalPosition", &[("y", I8)], Next),
    op(4, "SetPosition", &[("x", I8), ("y", I8)], Next),
    op(5, "Wait", &[("ticks", U8)], Next),
    op(6, "WaitRandom", &[("min", U8), ("max", U8)], Next),
    op(7, "Goto", &[("target", Target)], Jump),
    op(8, "ImageOverlay", IMAGE_XY, Next),
    op(9, "ImageUnderlay", IMAGE_XY, Next),
    op(10, "ImageOverlayOriginal", &[("image", Image)], Next),
    op(11, "SwitchUnderlay", &[("image", Image)], Next),
    op(13, "ImageOverlayUseLo", IMAGE_LO, Next),
    op(14, "ImageUnderlayUseLo", IMAGE_LO, Next),
    op(15, "SpriteOverlay", SPRITE_XY, Next),
    op(16, "HighSpriteOverlay", SPRITE_XY, Next),
    op(17, "LowSpriteUnderlay", SPRITE_XY, Next),
    op(18, "UnusedFlingyUnstable", &[("value", U16)], Next),
    op(19, "SpriteUnderlayUseLo", SPRITE_XY, Next),
    op(20, "SpriteUnderlay", SPRITE_XY, Next),
    op(
        21,
        "SpriteOverlayUseLo",
        &[("sprite", Sprite), ("lo_table", U8)],
        Next,
    ),
    op(22, "End", &[], Stop),
    op(23, "SetFlipState", &[("state", U8)], Next),
    op(24, "PlaySound", &[("sound", U16)], Next),
    op(25, "PlaySoundRandom", &[("count", Sounds)], Next),
    op(26, "PlaySoundBetween", &[("min", U16), ("max", U16)], Next),
    op(27, "DoMissileDamage", &[], Next),
    op(28, "AttackMelee", &[("count", Sounds)], Next),
    op(29, "FollowMainGraphic", &[], Next),
    op(
        30,
        "RandomConditionalJump",
        &[("chance", U8), ("target", Target)],
        Next,
    ),
    op(31, "TurnCounterClockwise", &[("angle", U8)], Next),
    op(32, "TurnClockwise", &[("angle", U8)], Next),
    op(33, "TurnOnceClockwise", &[], Next),
    op(34, "TurnRandom", &[("angle", U8)], Next),
    op(35, "SetSpawnFrame", &[("frame", U8)], Next),
    op(36, "SignalOrder", &[("signal", U8)], Next),
    op(37, "AttackWith", &[("weapon_slot", U8)], Next),
    op(38, "Attack", &[], Next),
    op(39, "CastSpell", &[], Next),
    op(40, "UseWeapon", &[("weapon", Weapon)], Next),
    op(41, "Move", &[("distance", U8)], Next),
    op(42, "GotoRepeatAttack", &[], Next),
    op(43, "EngineFrame", &[("frame", U8)], Next),
    op(44, "EngineSet", &[("frame_set", U8)], Next),
    op(45, "ClearCursorMarker", &[], Next),
    op(46, "NoBreakCodeStart", &[], Next),
    op(47, "NoBreakCodeEnd", &[], Next),
    op(48, "IgnoreRest", &[], Next),
    op(49, "AttackShiftProjectiles", &[("offset", U8)], Next),
    op(50, "TempRemoveGraphicStart", &[], Next),
    op(51, "TempRemoveGraphicEnd", &[], Next),
    op(52, "SetFlingyDirection", &[("direction", U8)], Next),
    op(53, "Call", &[("target", Target)], Next),
    op(54, "Return", &[], Stop),
    op(55, "SetFlingySpeed", &[("speed", U16)], Next),
    op(56, "CreateGasOverlays", &[("overlay", U8)], Next),
    op(57, "PowerupConditionalJump", &[("target", Target)], Next),
    op(
        58,
        "TriggerTargetRangeConditionalJump",
        &[("distance", U16), ("target", Target)],
        Next,
    ),
    op(
        59,
        "TriggerTargetArcConditionalJump",
        &[("angle", LowByte), ("tolerance", U16), ("target", Target)],
        Next,
    ),
    op(
        60,
        "CurrentDirectionConditionalJump",
        &[("angle", LowByte), ("tolerance", U16), ("target", Target)],
        Next,
    ),
    op(61, "ImageUnderlayNextId", &[("x", I8), ("y", I8)], Next),
    op(63, "LiftOffConditionalJump", &[("target", Target)], Next),
    op(64, "WarpOverlay", &[("frame", U16)], Next),
    op(65, "OrderDone", &[("signal", U8)], Next),
    op(66, "GroundSpriteOverlay", SPRITE_XY, Next),
    op(67, "Nop", &[], Next),
    op(68, "DoGroundDamage", &[], Next),
];

/// A decoded operand value.
#[derive(Clone)]
pub enum Val {
    Num(String),
    /// A byte offset to be resolved to an instruction index.
    Target(u16),
}

/// One decoded instruction.
#[derive(Clone)]
pub struct Decoded {
    pub op: &'static Op,
    /// Encoded length in bytes, opcode included.
    pub len: usize,
    pub vals: Vec<Val>,
}

/// Decodes the instruction at byte offset `at`, taking an opcode the game does not know as a
/// one-byte no-op (the game's `Nop`), as `step_iscript` does.
pub fn decode_lenient(bytes: &[u8], at: usize) -> Result<Decoded, String> {
    let code = *bytes
        .get(at)
        .ok_or_else(|| format!("iscript.bin: read past the end at offset {at}"))?;
    if OPS.iter().any(|o| o.code == code) {
        return decode(bytes, at);
    }
    let nop = OPS
        .iter()
        .find(|o| o.name == "Nop")
        .expect("the Nop opcode");
    Ok(Decoded {
        op: nop,
        len: 1,
        vals: Vec::new(),
    })
}

/// Decodes the instruction at byte offset `at`.
pub fn decode(bytes: &[u8], at: usize) -> Result<Decoded, String> {
    let fail = |what: &str| format!("iscript.bin: {what} at offset {at}");
    let code = *bytes.get(at).ok_or_else(|| fail("read past the end"))?;
    let op = OPS
        .iter()
        .find(|o| o.code == code)
        .ok_or_else(|| fail(&format!("unknown opcode {code}")))?;
    let mut pos = at + 1;
    let mut take = |n: usize| -> Result<&[u8], String> {
        let slice = bytes
            .get(pos..pos + n)
            .ok_or_else(|| fail("operand runs past the end"))?;
        pos += n;
        Ok(slice)
    };
    let mut vals = Vec::new();
    for &(_, kind) in op.fields {
        let val = match kind {
            Kind::I8 => Val::Num((take(1)?[0] as i8).to_string()),
            Kind::U8 => Val::Num(take(1)?[0].to_string()),
            Kind::Weapon => Val::Num(format!("WeaponId({})", take(1)?[0])),
            Kind::LowByte => {
                let b = take(2)?;
                if b[1] != 0 {
                    return Err(fail("a low-byte-only operand has a non-zero high byte"));
                }
                Val::Num(b[0].to_string())
            }
            Kind::U16 | Kind::Image | Kind::Sprite | Kind::Target => {
                let b = take(2)?;
                let v = u16::from_le_bytes([b[0], b[1]]);
                match kind {
                    Kind::Image => Val::Num(format!("ImageId({v})")),
                    Kind::Sprite => Val::Num(format!("SpriteId({v})")),
                    Kind::Target => Val::Target(v),
                    _ => Val::Num(v.to_string()),
                }
            }
            Kind::Sounds => {
                let count = take(1)?[0];
                take(usize::from(count) * 2)?;
                Val::Num(count.to_string())
            }
        };
        vals.push(val);
    }
    Ok(Decoded {
        op,
        len: pos - at,
        vals,
    })
}
