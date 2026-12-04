//! AI scripts (`computer-ai-scripts.md` 5): the pool of 100, how a script starts, and
//! `step_ai_scripts`, which runs each one whose wait has run out through
//! `step_ai_script` until an opcode stops it.
//!
//! A script's position is a byte offset into its file, kept as the game keeps it, and the
//! interpreter reads the file's bytes ([`broodling_rules::aiscript`]). An opcode the
//! interpreter has no body for skips its operands, marks the run inexact by name and does
//! nothing else.

use super::pool::{NONE, Pool};
use crate::game::{Game, Inexact};
use crate::recopy::Recopy;
use crate::setup::player_kind;
use broodling_rules::aiscript;

/// The pool's size: past it a new script is dropped.
pub const POOL: usize = 100;

/// `Script::flags` bits; bits 3 and up hold a resource area.
pub mod flag {
    /// The script's file is `bwscript.bin`.
    pub const BWSCRIPT: u32 = 0x1;
    /// `killable`: `kill_thread` reaches it.
    pub const KILLABLE: u32 = 0x2;
    /// Killed: freed, without running, when its wait next reads 0.
    pub const DEAD: u32 = 0x4;
}

/// One script (`AiScript`, 0x34 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Script {
    /// The next opcode's byte offset in its file.
    pub pos: u32,
    pub wait: u32,
    pub player: u32,
    /// Left, top, right, bottom.
    pub area: [i32; 4],
    pub center: (i32, i32),
    /// Its town's slot, or [`NONE`].
    pub town: u16,
    pub flags: u32,
}

/// The script pool, its active list and the one call/return slot all scripts share.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Scripts {
    pub pool: Pool<Script>,
    /// The active list's head: the newest script.
    pub head: u16,
    /// The position `call` saved and `return` jumps to: one for every script.
    pub ret: u32,
}

impl Default for Scripts {
    fn default() -> Self {
        let mut pool = Pool::<Script>::new(POOL);
        for s in pool.rec.iter_mut() {
            s.town = NONE;
        }
        Self {
            pool,
            head: NONE,
            ret: 0,
        }
    }
}

impl Recopy for Scripts {
    fn recopy(&mut self, src: &Self) {
        let Self { pool, head, ret } = self;
        pool.recopy(&src.pool);
        *head = src.head;
        *ret = src.ret;
    }
}

impl Scripts {
    /// The active scripts, newest first.
    pub fn active(&self) -> impl Iterator<Item = u16> + '_ {
        self.pool.iter(self.head)
    }

    /// `create_ai_script`: the free head, prepended to the active list, at `pos`
    /// with wait 0, the area's center at its midpoints (signed, truncating), no town, and the
    /// flags bits 1 and 2 its slot's last script left. `None` when the pool is full.
    pub fn create(
        &mut self,
        player: u32,
        pos: u32,
        area: Option<[i32; 4]>,
        bw: bool,
    ) -> Option<u16> {
        let i = self.pool.alloc_front(&mut self.head)?;
        let s = &mut self.pool.rec[usize::from(i)];
        s.flags &= !flag::BWSCRIPT;
        s.pos = pos;
        s.wait = 0;
        s.player = player;
        s.flags |= u32::from(bw);
        let a = area.unwrap_or([0; 4]);
        s.area = a;
        s.center = if area.is_some() {
            (
                a[0].wrapping_add(a[2].wrapping_sub(a[0]) / 2),
                a[1].wrapping_add(a[3].wrapping_sub(a[1]) / 2),
            )
        } else {
            (0, 0)
        };
        s.flags &= 7;
        s.town = NONE;
        Some(i)
    }

    /// Frees a script: off the active list, onto the free head, its fields as they are. The
    /// head moves when it is the script, whatever the script's `prev` (`step_ai_scripts`,
    ///`remove_ai_scripts_for_town`); on a well-formed list that is
    /// the same as a `prev` of none.
    pub fn free(&mut self, i: u16) {
        let p = &mut self.pool;
        let (n, before) = (p.next[usize::from(i)], p.prev[usize::from(i)]);
        if self.head == i {
            self.head = n;
        }
        if before != NONE {
            p.next[usize::from(before)] = n;
        }
        if n != NONE {
            p.prev[usize::from(n)] = before;
        }
        let mut free = p.free;
        p.push_front(&mut free, i);
        p.free = free;
    }

    /// Whether `i` is on the active list: its `prev` links lead back to the head.
    fn is_active(&self, i: u16) -> bool {
        let mut at = i;
        for _ in 0..=POOL {
            let p = self.pool.prev[usize::from(at)];
            if p == NONE {
                return at == self.head;
            }
            at = p;
        }
        false
    }
}

/// How an opcode leaves the step.
pub(super) enum Flow {
    /// Run the next opcode.
    Next,
    /// Wait this many frames and return.
    Wait(u32),
    /// Rewind `n` bytes onto the opcode, wait 30 and return: it runs again 31 frames later.
    Block(u32),
    /// Free the script and return.
    Stop,
}

/// A read past the script file's end.
pub(super) struct PastEnd;

/// The operand reader of one step: the file, its checked size and the position.
pub(super) struct Cursor {
    bytes: &'static [u8],
    size: u32,
    pub pos: u32,
}

impl Cursor {
    fn new(bw: bool, pos: u32) -> Self {
        Self {
            bytes: aiscript::bytes(bw),
            size: aiscript::checked_size(bw),
            pos,
        }
    }

    /// `n` bytes at the position, which must satisfy `pos < size` and `pos + n < size`.
    fn take(&mut self, n: u32) -> Result<u32, PastEnd> {
        let p = self.pos;
        if p >= self.size || p.wrapping_add(n) >= self.size {
            return Err(PastEnd);
        }
        let mut v = 0u32;
        for k in 0..n {
            let b = *self.bytes.get((p + k) as usize).ok_or(PastEnd)?;
            v |= u32::from(b) << (8 * k);
        }
        self.pos = p + n;
        Ok(v)
    }

    pub fn u8(&mut self) -> Result<u8, PastEnd> {
        self.take(1).map(|v| v as u8)
    }

    pub fn u16(&mut self) -> Result<u16, PastEnd> {
        self.take(2).map(|v| v as u16)
    }

    pub fn u32(&mut self) -> Result<u32, PastEnd> {
        self.take(4)
    }
}

/// The opcodes' names, for reports.
pub const OPCODE_NAMES: [&str; 113] = [
    "goto",
    "notowns_jump",
    "wait",
    "start_town",
    "start_areatown",
    "expand",
    "build",
    "upgrade",
    "tech",
    "wait_build",
    "wait_buildstart",
    "attack_clear",
    "attack_add",
    "attack_prepare",
    "attack_do",
    "wait_secure",
    "capt_expand",
    "build_bunkers",
    "wait_bunkers",
    "defensebuild_gg",
    "defensebuild_ag",
    "defensebuild_ga",
    "defensebuild_aa",
    "defenseuse_gg",
    "defenseuse_ag",
    "defenseuse_ga",
    "defenseuse_aa",
    "defenseclear_gg",
    "defenseclear_ag",
    "defenseclear_ga",
    "defenseclear_aa",
    "send_suicide",
    "player_enemy",
    "player_ally",
    "default_min",
    "defaultbuild_off",
    "stop",
    "switch_rescue",
    "move_dt",
    "debug",
    "fatal_error",
    "enter_bunker",
    "value_area",
    "transports_off",
    "check_transports",
    "nuke_rate",
    "max_force",
    "clear_combatdata",
    "random_jump",
    "time_jump",
    "farms_notiming",
    "farms_timing",
    "build_turrets",
    "wait_turrets",
    "default_build",
    "harass_factor",
    "start_campaign",
    "race_jump",
    "region_size",
    "get_oldpeons",
    "groundmap_jump",
    "place_guard",
    "wait_force",
    "guard_resources",
    "call",
    "return",
    "eval_harass",
    "creep",
    "panic",
    "player_need",
    "do_morph",
    "wait_upgrades",
    "multirun",
    "rush",
    "scout_with",
    "define_max",
    "train",
    "target_expansion",
    "wait_train",
    "set_attacks",
    "set_gencmd",
    "make_patrol",
    "give_money",
    "prep_down",
    "resources_jump",
    "enter_transport",
    "exit_transport",
    "sharedvision_on",
    "sharedvision_off",
    "nuke_location",
    "harass_location",
    "implode",
    "guard_all",
    "enemyowns_jump",
    "enemyresources_jump",
    "if_dif",
    "easy_attack",
    "kill_thread",
    "killable",
    "wait_finishattack",
    "quick_attack",
    "junkyard_dog",
    "fake_nuke",
    "disruption_web",
    "recall_location",
    "set_randomseed",
    "if_owned",
    "create_nuke",
    "create_unit",
    "nuke_pos",
    "help_iftrouble",
    "allies_watch",
    "try_townpoint",
];

/// The one neutral player's script, "Rscu".
const RESCUE: u32 = aiscript::script_id(*b"Rscu");

impl Game {
    /// `start_ai_script_by_id`: a script any player may run is created for
    /// `player`; any other needs a computer, or a neutral player for "Rscu". `area` is the
    /// script's rectangle, or none.
    pub(crate) fn start_ai_script(&mut self, id: u32, player: usize, area: Option<[i32; 4]>) {
        if !aiscript::UNGATED
            .iter()
            .any(|&n| aiscript::script_id(n) == id)
        {
            let kind = self.players.kinds[player];
            if kind != player_kind::COMPUTER && !(kind == player_kind::NEUTRAL && id == RESCUE) {
                return;
            }
        }
        if let Some((bw, pos)) = aiscript::find(id) {
            self.scripts.create(player as u32, pos, area, bw);
        }
    }

    /// `step_ai_scripts`: from the newest, each script's wait is read and
    /// counted down; one that read 0 runs, or is freed if it was killed. A script created
    /// during the walk is behind it and first runs on the next frame.
    ///
    /// A step can free the script the walk goes to next (a town's scripts go with the town,
    /// `computer-ai-scripts.md` 5.1): a freed script whose wait reads 0 is `NonStock` and ends
    /// the walk, as does a walk longer than the pool. Waits counted down before that are not
    /// read.
    pub(crate) fn step_ai_scripts(&mut self) {
        let mut s = self.scripts.head;
        let mut freed = false;
        for _ in 0..=POOL {
            if s == NONE {
                return;
            }
            let next = self.scripts.pool.next[usize::from(s)];
            let rec = &mut self.scripts.pool.rec[usize::from(s)];
            let w = rec.wait;
            if w == 0 && freed {
                return self
                    .mark_inexact(Inexact::NonStock("an AI script walk onto a freed script"));
            }
            rec.wait = w.wrapping_sub(1);
            if w == 0 {
                if rec.flags & flag::DEAD != 0 {
                    self.scripts.free(s);
                } else {
                    self.step_ai_script(s);
                    freed = next != NONE && !self.scripts.is_active(next);
                }
            }
            s = next;
            if self.scripts.head == NONE {
                return;
            }
        }
        self.mark_inexact(Inexact::NonStock("an AI script walk longer than the pool"));
    }

    /// `step_ai_script`: opcodes run one after another, with no budget, until
    /// one waits, blocks or stops.
    fn step_ai_script(&mut self, s: u16) {
        let rec = self.scripts.pool.rec[usize::from(s)];
        if rec.player >= 8 {
            self.mark_inexact(Inexact::NonStock("an AI script of a player past 7"));
            return;
        }
        let mut cur = Cursor::new(rec.flags & flag::BWSCRIPT != 0, rec.pos);
        // No stock script loops without waiting; a bound keeps a broken one from hanging.
        for _ in 0..0x10000 {
            let at = cur.pos;
            let Ok(op) = cur.u8() else {
                return self.ai_script_error(s, at);
            };
            self.scripts.pool.rec[usize::from(s)].pos = cur.pos;
            if op > 0x70 {
                self.scripts.free(s);
                return;
            }
            let flow = match self.ai_opcode(s, op, &mut cur) {
                Ok(f) => f,
                Err(PastEnd) => return self.ai_script_error(s, at),
            };
            match flow {
                Flow::Next => {
                    self.scripts.pool.rec[usize::from(s)].pos = cur.pos;
                }
                Flow::Wait(n) => {
                    let r = &mut self.scripts.pool.rec[usize::from(s)];
                    r.pos = cur.pos;
                    r.wait = n;
                    return;
                }
                Flow::Block(n) => {
                    let r = &mut self.scripts.pool.rec[usize::from(s)];
                    r.pos = cur.pos.wrapping_sub(n);
                    r.wait = 30;
                    return;
                }
                Flow::Stop => {
                    self.scripts.free(s);
                    return;
                }
            }
        }
        self.mark_inexact(Inexact::NonStock("an AI script that never waits"));
    }

    /// The interpreter's error path: a position past the file, a bad operand or
    /// a missing town. Marked.
    fn ai_script_error(&mut self, s: u16, at: u32) {
        let _ = (s, at);
        self.mark_inexact(Inexact::NonStock("an AI script's error path"));
    }

    /// Marks the run inexact for an AI case named by `what`: one the engine does not
    /// implement, one held unreachable, or one built but never witnessed in the real game.
    pub(super) fn ai_unbuilt(&mut self, what: &'static str) {
        self.mark_inexact(Inexact::Unsupported(what));
    }
}
