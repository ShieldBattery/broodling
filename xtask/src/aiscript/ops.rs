//! The AI script opcode table: each opcode's name, operands and control flow as `step_ai_script`
//! reads them, and the decoder and re-encoder built on it. The names are the
//! community's; each becomes the hand-written `Instr` variant of the same name in CamelCase, its
//! operand names that variant's fields.

/// How an operand is stored and emitted.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    U8,
    U16,
    U32,
    /// A `u16` unit id; the game's error path takes one of 228 or more.
    Unit,
    /// A `u16` byte offset of an instruction in the same file; emitted as its index.
    Target,
    /// A `u16` byte offset in `aiscript.bin`, whichever file holds the opcode; kept as the offset.
    AiPos,
    /// A NUL-ended string. Nothing reads it, so it is not emitted.
    Str,
}

/// What an opcode does to the position.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// May continue with the next instruction.
    Next,
    /// Never continues with the next instruction.
    Never,
}

/// One opcode.
pub struct Op {
    pub name: &'static str,
    pub fields: &'static [(&'static str, Kind)],
    pub flow: Flow,
}

use Flow::{Never, Next};
use Kind::{AiPos, Str, Target, U8, U16, U32, Unit};

const fn op(name: &'static str, fields: &'static [(&'static str, Kind)]) -> Op {
    Op {
        name,
        fields,
        flow: Next,
    }
}

const fn end(name: &'static str, fields: &'static [(&'static str, Kind)]) -> Op {
    Op {
        name,
        fields,
        flow: Never,
    }
}

const COUNT_UNIT: &[(&str, Kind)] = &[("count", U8), ("unit", Unit)];
const UNIT_TARGET: &[(&str, Kind)] = &[("unit", Unit), ("target", Target)];
const RESOURCES_TARGET: &[(&str, Kind)] = &[("ore", U16), ("gas", U16), ("target", Target)];

/// Every opcode, indexed by its byte: 0x00 to 0x70. A byte above 0x70 frees the script.
pub static OPS: [Op; 113] = [
    end("goto", &[("target", Target)]),
    op("notowns_jump", UNIT_TARGET),
    op("wait", &[("frames", U16)]),
    op("start_town", &[]),
    op("start_areatown", &[]),
    op("expand", &[("towns", U8), ("target", Target)]),
    op("build", &[("count", U8), ("unit", Unit), ("priority", U8)]),
    op(
        "upgrade",
        &[("level", U8), ("upgrade", U16), ("priority", U8)],
    ),
    op("tech", &[("tech", U16), ("priority", U8)]),
    op("wait_build", COUNT_UNIT),
    op("wait_buildstart", COUNT_UNIT),
    op("attack_clear", &[]),
    op("attack_add", COUNT_UNIT),
    op("attack_prepare", &[]),
    op("attack_do", &[]),
    op("wait_secure", &[]),
    op("capt_expand", &[]),
    op("build_bunkers", &[]),
    op("wait_bunkers", &[]),
    op("defensebuild_gg", COUNT_UNIT),
    op("defensebuild_ag", COUNT_UNIT),
    op("defensebuild_ga", COUNT_UNIT),
    op("defensebuild_aa", COUNT_UNIT),
    op("defenseuse_gg", COUNT_UNIT),
    op("defenseuse_ag", COUNT_UNIT),
    op("defenseuse_ga", COUNT_UNIT),
    op("defenseuse_aa", COUNT_UNIT),
    op("defenseclear_gg", &[]),
    op("defenseclear_ag", &[]),
    op("defenseclear_ga", &[]),
    op("defenseclear_aa", &[]),
    op("send_suicide", &[("mode", U8)]),
    op("player_enemy", &[]),
    op("player_ally", &[]),
    op("default_min", &[("strength", U8)]),
    op("defaultbuild_off", &[]),
    end("stop", &[]),
    op("switch_rescue", &[]),
    op("move_dt", &[]),
    end("debug", &[("target", Target), ("text", Str)]),
    op("fatal_error", &[]),
    op("enter_bunker", &[]),
    op("value_area", &[]),
    op("transports_off", &[]),
    op("check_transports", &[]),
    op("nuke_rate", &[("minutes", U8)]),
    op("max_force", &[("strength", U16)]),
    op("clear_combatdata", &[]),
    op("random_jump", &[("chance", U8), ("target", Target)]),
    op("time_jump", &[("minutes", U8), ("target", Target)]),
    op("farms_notiming", &[]),
    op("farms_timing", &[]),
    op("build_turrets", &[]),
    op("wait_turrets", &[]),
    op("default_build", &[]),
    op("harass_factor", &[("factor", U16)]),
    op("start_campaign", &[]),
    op(
        "race_jump",
        &[("terran", Target), ("zerg", Target), ("protoss", Target)],
    ),
    op("region_size", &[("size", U8), ("target", Target)]),
    op("get_oldpeons", &[("count", U8)]),
    op("groundmap_jump", &[("target", Target)]),
    op("place_guard", &[("unit", Unit), ("kind", U8)]),
    op("wait_force", COUNT_UNIT),
    op("guard_resources", &[("unit", Unit)]),
    op("call", &[("target", Target)]),
    end("return", &[]),
    op("eval_harass", &[("target", Target)]),
    op("creep", &[("mode", U8)]),
    op("panic", &[("pos", AiPos)]),
    op("player_need", COUNT_UNIT),
    op("do_morph", COUNT_UNIT),
    op("wait_upgrades", &[]),
    op("multirun", &[("target", Target)]),
    op("rush", &[("mode", U8), ("target", Target)]),
    op("scout_with", &[("unit", Unit)]),
    op("define_max", COUNT_UNIT),
    op("train", COUNT_UNIT),
    op("target_expansion", &[]),
    op("wait_train", COUNT_UNIT),
    op("set_attacks", &[("count", U8)]),
    op("set_gencmd", &[]),
    op("make_patrol", &[]),
    op("give_money", &[]),
    op("prep_down", &[("keep", U8), ("min", U8), ("unit", Unit)]),
    op("resources_jump", RESOURCES_TARGET),
    op("enter_transport", &[]),
    op("exit_transport", &[]),
    op("sharedvision_on", &[("player", U8)]),
    op("sharedvision_off", &[("player", U8)]),
    op("nuke_location", &[]),
    op("harass_location", &[]),
    op("implode", &[]),
    op("guard_all", &[]),
    op("enemyowns_jump", UNIT_TARGET),
    op("enemyresources_jump", RESOURCES_TARGET),
    op(
        "if_dif",
        &[("mode", U8), ("difficulty", U8), ("target", Target)],
    ),
    op("easy_attack", COUNT_UNIT),
    op("kill_thread", &[]),
    op("killable", &[]),
    op("wait_finishattack", &[]),
    op("quick_attack", &[]),
    op("junkyard_dog", &[]),
    op("fake_nuke", &[]),
    op("disruption_web", &[]),
    op("recall_location", &[]),
    op("set_randomseed", &[("seed", U32)]),
    op("if_owned", UNIT_TARGET),
    op("create_nuke", &[]),
    op("create_unit", &[("unit", Unit), ("x", U16), ("y", U16)]),
    op("nuke_pos", &[("x", U16), ("y", U16)]),
    op("help_iftrouble", &[]),
    op("allies_watch", &[("area", U8), ("target", Target)]),
    op("try_townpoint", &[("towns", U8), ("target", Target)]),
];

/// `call` and `return`.
pub const CALL: u8 = 0x40;
pub const RETURN: u8 = 0x41;

/// The opcodes that may end a step other than by the error path: `wait`, the blocking waits,
/// `stop`, and `start_town` and `start_areatown`, which stop when they fail. `wait_upgrades`
/// blocks in the game though the engine does not build it.
pub const YIELDS: [u8; 15] = [
    0x02, 0x03, 0x04, 0x09, 0x0a, 0x0e, 0x0f, 0x12, 0x24, 0x35, 0x3e, 0x47, 0x4c, 0x4e, 0x63,
];

/// One decoded operand.
#[derive(Clone)]
pub enum Val {
    Num(u32, Kind),
    /// A byte offset in the same file, to be resolved to an instruction index.
    Target(u16),
    /// A byte offset in `aiscript.bin`.
    AiPos(u16),
    /// The string's bytes, without its NUL.
    Str(Vec<u8>),
}

/// One decoded instruction.
#[derive(Clone)]
pub struct Decoded {
    pub code: u8,
    /// Encoded length in bytes, opcode included.
    pub len: usize,
    pub vals: Vec<Val>,
}

impl Decoded {
    pub fn op(&self) -> &'static Op {
        &OPS[usize::from(self.code)]
    }
}

/// Decodes the instruction at byte offset `at` of `file`.
pub fn decode(bytes: &[u8], at: usize, file: &str) -> Result<Decoded, String> {
    let fail = |what: &str| format!("{file}: {what} at offset {at}");
    let code = *bytes
        .get(at)
        .ok_or_else(|| fail("code runs past the end"))?;
    let op = OPS.get(usize::from(code)).ok_or_else(|| {
        fail(&format!(
            "opcode {code:#04x} is above 0x70 (the game frees the script there)"
        ))
    })?;
    let mut pos = at + 1;
    let mut take = |n: usize| -> Result<u32, String> {
        let slice = bytes
            .get(pos..pos + n)
            .ok_or_else(|| fail(&format!("{} operand runs past the end", op.name)))?;
        pos += n;
        Ok(slice.iter().rev().fold(0, |v, &b| (v << 8) | u32::from(b)))
    };
    let mut vals = Vec::new();
    for &(_, kind) in op.fields {
        vals.push(match kind {
            U8 => Val::Num(take(1)?, kind),
            U16 => Val::Num(take(2)?, kind),
            U32 => Val::Num(take(4)?, kind),
            Unit => {
                let u = take(2)?;
                if u >= 228 {
                    return Err(fail(&format!(
                        "{} has unit operand {u} (the game's error path)",
                        op.name
                    )));
                }
                Val::Num(u, kind)
            }
            Target => Val::Target(take(2)? as u16),
            AiPos => Val::AiPos(take(2)? as u16),
            Str => {
                let mut s = Vec::new();
                loop {
                    match take(1)? as u8 {
                        0 => break,
                        c => s.push(c),
                    }
                }
                Val::Str(s)
            }
        });
    }
    Ok(Decoded {
        code,
        len: pos - at,
        vals,
    })
}

/// The bytes of an instruction, with each jump target first passed through `target` (byte
/// offset to the offset the emitted instruction index names).
pub fn encode(d: &Decoded, target: impl Fn(u16) -> Option<u16>) -> Option<Vec<u8>> {
    let mut out = vec![d.code];
    for v in &d.vals {
        match v {
            Val::Num(n, kind) => {
                let width = match kind {
                    U8 => 1,
                    U32 => 4,
                    _ => 2,
                };
                out.extend_from_slice(&n.to_le_bytes()[..width]);
            }
            Val::Target(t) => out.extend_from_slice(&target(*t)?.to_le_bytes()),
            Val::AiPos(p) => out.extend_from_slice(&p.to_le_bytes()),
            Val::Str(s) => {
                out.extend_from_slice(s);
                out.push(0);
            }
        }
    }
    Some(out)
}

/// `snake_case` to `CamelCase`: the variant name of an opcode.
pub fn variant(name: &str) -> String {
    name.split('_')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                .unwrap_or_default()
        })
        .collect()
}
