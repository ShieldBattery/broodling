//! AI scripts (`computer-ai-scripts.md` 5): the pool of 100, how a script starts, and
//! `step_ai_scripts`, which runs each one whose wait has run out through
//! `step_ai_script` until an opcode stops it.
//!
//! A script's position is a byte offset into its file, kept as the game keeps it. The
//! interpreter runs the file's decoded instructions ([`broodling_rules::aiscript`]): the
//! position names an instruction by its offset when a step starts or a `return` lands, and
//! each instruction names its position back. An opcode the interpreter has no body for marks
//! the run inexact by name and does nothing else.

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
    /// `remove_ai_scripts_for_town`); on a well-formed list that is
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

/// How an instruction leaves the step.
pub(super) enum Flow {
    /// Run the next instruction.
    Next,
    /// Run the instruction at this index of the same file.
    Jump(u16),
    /// Run the instruction at this byte offset of the same file: `return`'s, from the
    /// call/return slot.
    Return(u32),
    /// Wait this many frames and return.
    Wait(u32),
    /// Rewind onto the instruction, wait 30 and return: it runs again 31 frames later.
    Block,
    /// Free the script and return.
    Stop,
}

/// The interpreter's error path, taken by an instruction.
pub(super) struct ScriptError;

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

    /// `step_ai_script`: instructions run one after another, with no budget,
    /// until one waits, blocks or stops.
    ///
    /// The position is kept as the game keeps it: past the opcode byte while the instruction
    /// runs, then the next instruction's offset (on a wait too), a jump's target, or the
    /// instruction's own offset when it blocks. A position that starts no decoded instruction
    /// (only a foreign state's) is `NonStock` and leaves the script.
    fn step_ai_script(&mut self, s: u16) {
        let rec = self.scripts.pool.rec[usize::from(s)];
        if rec.player >= 8 {
            self.mark_inexact(Inexact::NonStock("an AI script of a player past 7"));
            return;
        }
        let prog = aiscript::program(rec.flags & flag::BWSCRIPT != 0);
        let Some(mut i) = prog.index_at(rec.pos) else {
            return self.ai_script_lost();
        };
        // The next instruction's index and offset.
        let after = |i: u16| i.checked_add(1).and_then(|n| Some((n, prog.offset(n)?)));
        // No stock script loops without waiting; a bound keeps a broken one from hanging.
        for _ in 0..0x10000 {
            let (Some(ins), Some(at)) = (prog.instr(i), prog.offset(i)) else {
                return self.ai_script_lost();
            };
            let at = u32::from(at);
            self.scripts.pool.rec[usize::from(s)].pos = at + 1;
            let flow = match self.ai_opcode(s, ins, prog, i) {
                Ok(f) => f,
                Err(ScriptError) => return self.ai_script_error(),
            };
            let (next, pos) = match flow {
                Flow::Next => match after(i) {
                    Some(n) => n,
                    None => return self.ai_script_lost(),
                },
                Flow::Jump(t) => match prog.offset(t) {
                    Some(pos) => (t, pos),
                    None => return self.ai_script_lost(),
                },
                Flow::Return(pos) => {
                    self.scripts.pool.rec[usize::from(s)].pos = pos;
                    match prog.index_at(pos) {
                        Some(t) => (t, pos as u16),
                        None => return self.ai_script_lost(),
                    }
                }
                Flow::Wait(n) => {
                    let Some((_, pos)) = after(i) else {
                        return self.ai_script_lost();
                    };
                    let r = &mut self.scripts.pool.rec[usize::from(s)];
                    r.pos = u32::from(pos);
                    r.wait = n;
                    return;
                }
                Flow::Block => {
                    let r = &mut self.scripts.pool.rec[usize::from(s)];
                    r.pos = at;
                    r.wait = 30;
                    return;
                }
                Flow::Stop => {
                    self.scripts.free(s);
                    return;
                }
            };
            self.scripts.pool.rec[usize::from(s)].pos = u32::from(pos);
            i = next;
        }
        self.mark_inexact(Inexact::NonStock("an AI script that never waits"));
    }

    /// The interpreter's error path: a missing town or a `sharedvision` player
    /// of 12 or more. Marked.
    fn ai_script_error(&mut self) {
        self.mark_inexact(Inexact::NonStock("an AI script's error path"));
    }

    /// A script at a position no decoded instruction starts at: in the game, past its file
    /// the error path and inside it bytes no stock script runs. Marked.
    fn ai_script_lost(&mut self) {
        self.mark_inexact(Inexact::NonStock(
            "an AI script at a position that is not an instruction",
        ));
    }

    /// Marks the run inexact for an AI case named by `what`: one the engine does not
    /// implement, one held unreachable, or one built but not confirmed against a dump.
    pub(super) fn ai_unbuilt(&mut self, what: &'static str) {
        self.mark_inexact(Inexact::Unsupported(what));
    }
}
