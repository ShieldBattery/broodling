//! Precompiled script runs (`DrawRuns`) derived once per game from the iscript program.
//!
//! Each instruction index gets an 8-byte [`RunEntry`]. Where the run from it draws, the entry
//! holds the consecutive drawing walks starting from it, the compiled single-op drawing effect (or
//! a multi-op tag), the next script position after its terminating `Wait`, its wait byte, and
//! chain-wide flags (`follow_loop`, `reads_main`, `overwrites`, `idempotent`, `pure_nop`), plus a
//! cycle period in `cycle_walks`. Where it does not draw, the entry holds no drawing walks and,
//! for a common non-drawing run (a `Move`, a `SetVerticalPosition` or a `WaitRandom`, see
//! [`FastRun`]), that run compiled.

use broodling_rules::ImageId;
use broodling_rules::generated::images;
use broodling_rules::iscript::Instr;
use broodling_rules::lo::{self, LoKind};
use std::sync::{Arc, OnceLock};

static STOCK_DRAW_RUNS: OnceLock<DrawRuns> = OnceLock::new();

/// Per-image-id prefix length `limit` such that for all `0 <= f < limit`,
/// `lo::overlay_offset(id, LoKind::Special, f, 0)` is `Some` and equals the entry at `f % 17`.
/// `0` when the image has no such table or fewer than 17 frames.
static SPECIAL_PERIODIC_LIMITS: OnceLock<[u16; images::COUNT]> = OnceLock::new();

fn special_periodic_limits() -> &'static [u16; images::COUNT] {
    SPECIAL_PERIODIC_LIMITS.get_or_init(|| {
        let mut limits = [0u16; images::COUNT];
        for (idx, slot) in limits.iter_mut().enumerate() {
            let Some(table) = lo::overlay_table(ImageId(idx as u16), LoKind::Special) else {
                continue;
            };
            if table.per_frame == 0 || table.frames < 17 {
                continue;
            }
            let mut limit = 17u32;
            while limit < table.frames && limit < u32::from(u16::MAX) {
                if table.get(limit as u16, 0) != table.get((limit % 17) as u16, 0) {
                    break;
                }
                limit += 1;
            }
            *slot = limit as u16;
        }
        limits
    })
}

/// Prefix length of `id`'s `Special` LO table over which entry 0 depends only on `frame % 17`.
#[inline]
pub(crate) fn special_periodic_limit(id: ImageId) -> u16 {
    special_periodic_limits()
        .get(id.index())
        .copied()
        .unwrap_or(0)
}

/// Coming drawing walks too many to count: a run that loops back to itself only drawing.
pub(crate) const FOREVER: u16 = u16::MAX;

/// Instructions a drawing run may execute before its `Wait`; no stock run comes near it.
pub(crate) const RUN_LIMIT: usize = 64;

pub(crate) const KIND_MASK: u8 = 0x07;
pub(crate) const KIND_NOP: u8 = 1;
pub(crate) const KIND_PLAY_FRAME: u8 = 2;
pub(crate) const KIND_PLAY_FRAME_TILE: u8 = 3;
pub(crate) const KIND_FOLLOW_MAIN: u8 = 4;
pub(crate) const KIND_ENGINE_FRAME: u8 = 5;
pub(crate) const KIND_ENGINE_SET: u8 = 6;
pub(crate) const KIND_MULTI: u8 = 7;

/// Fast non-drawing run kinds stored in `tag & KIND_MASK` when `walks == 0`.
const FAST_MOVE_ONLY: u8 = 1;
const FAST_MOVE_PLAY: u8 = 2;
const FAST_SET_VERT_WAIT: u8 = 3;
const FAST_PLAY_SET_VERT_WAIT: u8 = 4;
const FAST_SET_VERT_WAIT_RAND: u8 = 5;
const FAST_WAIT_RAND: u8 = 6;
const FAST_PLAY_WAIT_RAND: u8 = 7;

/// Decoded form of a compiled non-drawing run (`walks == 0`, `tag & KIND_MASK != 0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FastRun {
    Move { play: Option<u16>, d: u8, wait: u8 },
    SetVertWait { play: Option<u16>, y: i8, wait: u8 },
    SetVertWaitRand { y: i8, min: u8, max: u8 },
    WaitRand { play: Option<u16>, min: u8, max: u8 },
}

const FLAG_PURE_NOP: u8 = 0x08;
const FLAG_IDEMPOTENT: u8 = 0x10;
const FLAG_OVERWRITES: u8 = 0x20;
const FLAG_READS_MAIN: u8 = 0x40;
const FLAG_FOLLOW_LOOP: u8 = 0x80;

/// Compiled form of one drawing run (when `walks != 0`) or one common non-drawing run, a
/// [`FastRun`] (when `walks == 0` and `tag & KIND_MASK != 0`), starting at an instruction index,
/// packed to 8 bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RunEntry {
    /// Consecutive drawing walks starting with the walk that runs from this position
    /// ([`FOREVER`] for a cycle of drawing runs, 0 if not a drawing run).
    pub(crate) walks: u16,
    /// Instruction index immediately after the terminating `Wait`.
    pub(crate) next_pc: u16,
    /// Operand for `PlayFrame`, `PlayFrameTile`, `EngineFrame`, `EngineSet`, or `Move`/`PlayFrame`
    /// in a compiled move run.
    pub(crate) arg: u16,
    /// Value stored in `iscript.wait` (`n.wrapping_sub(1)` for `Wait(n)`).
    pub(crate) wait_byte: u8,
    /// Low 3 bits: `KIND_*` (when `walks != 0`) or `FAST_*` (when `walks == 0`); upper 5 bits:
    /// `FLAG_*` (when `walks != 0`), or the operand a `FAST_*` kind with a `PlayFrame` cannot keep
    /// in `arg`: the `Move` distance `0..=31`, the `SetVerticalPosition` offset `-16..=15` or the
    /// `WaitRandom` span `1..=31`.
    tag: u8,
}

impl RunEntry {
    #[inline]
    pub(crate) const fn kind(self) -> u8 {
        self.tag & KIND_MASK
    }

    #[inline]
    pub(crate) const fn follow_loop(self) -> bool {
        self.walks != 0 && self.tag & FLAG_FOLLOW_LOOP != 0
    }

    #[inline]
    pub(crate) const fn reads_main(self) -> bool {
        self.walks != 0 && self.tag & FLAG_READS_MAIN != 0
    }

    #[inline]
    pub(crate) const fn overwrites(self) -> bool {
        self.walks != 0 && self.tag & FLAG_OVERWRITES != 0
    }

    #[inline]
    pub(crate) const fn is_idempotent(self) -> bool {
        self.walks != 0 && self.tag & FLAG_IDEMPOTENT != 0
    }

    #[inline]
    pub(crate) const fn is_pure_nop(self) -> bool {
        self.walks != 0 && self.tag & FLAG_PURE_NOP != 0
    }

    /// Non-drawing fast-run kind (`0` if uncompiled or a drawing run; `1..=2` for `Move`;
    /// `3..=7` for `SetVerticalPosition` / `WaitRandom`).
    #[inline(always)]
    pub(crate) const fn fast_kind(self) -> u8 {
        if self.walks != 0 {
            0
        } else {
            self.tag & KIND_MASK
        }
    }

    /// Decode a compiled move run (`fast_kind() == 1 || fast_kind() == 2`).
    #[inline(always)]
    pub(crate) const fn move_args(self) -> (Option<u16>, u8) {
        if self.tag & KIND_MASK == FAST_MOVE_ONLY {
            (None, self.arg as u8)
        } else {
            (Some(self.arg), self.tag >> 3)
        }
    }

    /// Decode a compiled non-drawing run (`walks == 0` and `FAST_*`), if any.
    #[inline]
    pub(crate) const fn fast_run(self) -> Option<FastRun> {
        if self.walks != 0 {
            return None;
        }
        match self.tag & KIND_MASK {
            FAST_MOVE_ONLY => Some(FastRun::Move {
                play: None,
                d: self.arg as u8,
                wait: self.wait_byte,
            }),
            FAST_MOVE_PLAY => Some(FastRun::Move {
                play: Some(self.arg),
                d: self.tag >> 3,
                wait: self.wait_byte,
            }),
            FAST_SET_VERT_WAIT => Some(FastRun::SetVertWait {
                play: None,
                y: self.arg as u8 as i8,
                wait: self.wait_byte,
            }),
            FAST_PLAY_SET_VERT_WAIT => Some(FastRun::SetVertWait {
                play: Some(self.arg),
                y: (self.tag as i8) >> 3,
                wait: self.wait_byte,
            }),
            FAST_SET_VERT_WAIT_RAND => Some(FastRun::SetVertWaitRand {
                y: (self.arg >> 8) as u8 as i8,
                min: self.wait_byte,
                max: self.arg as u8,
            }),
            FAST_WAIT_RAND => Some(FastRun::WaitRand {
                play: None,
                min: self.wait_byte,
                max: self.arg as u8,
            }),
            // The span is `1..=31` and `min + span - 1` is the operand `max`: subtracting
            // first keeps the sum within `u8` when `max` is 255.
            FAST_PLAY_WAIT_RAND => Some(FastRun::WaitRand {
                play: Some(self.arg),
                min: self.wait_byte,
                max: self.wait_byte + ((self.tag >> 3) - 1),
            }),
            _ => None,
        }
    }
}

/// Per-instruction compiled drawing runs and cycle periods, shared via `Arc` across games using
/// the stock iscript program.
#[derive(Clone, Debug)]
pub struct DrawRuns {
    /// Compiled drawing run and flags per instruction index.
    entries: Arc<[RunEntry]>,
    /// Total walks around the drawing-run cycle if `pos` lies on one (and its period fits in
    /// `u16`), else 0.
    cycle_walks: Arc<[u16]>,
    /// Maximum frameset played along the drawing-run chain from `pos` if every run in the chain
    /// only plays multiples of 17 via `PlayFrame` (0 for non-drawing or pure-nop positions), or
    /// `u16::MAX` if any run may write a non-multiple-of-17 frameset.
    max_mod17: Arc<[u16]>,
}

/// Facts extracted from compiling a single drawing run starting at `pos`.
#[derive(Clone, Copy)]
struct RawRun {
    entry: RunEntry,
    step_walks: u16,
    max_mod17: u16,
    reads_main: bool,
    overwrites: bool,
    idempotent: bool,
    pure_nop: bool,
}

/// Compile the drawing run from `pos`, or `None` if the run does anything else.
fn compile_run(instrs: &[Instr], pos: usize) -> Option<RawRun> {
    let mut pc = pos;
    let mut kind = KIND_NOP;
    let mut arg = 0u16;
    let mut max_mod17 = 0u16;
    let mut reads_main = false;
    let mut non_idempotent = false;
    for _ in 0..RUN_LIMIT {
        match *instrs.get(pc)? {
            Instr::PlayFrame(f) => {
                if f.is_multiple_of(17) {
                    max_mod17 = max_mod17.max(f);
                } else {
                    max_mod17 = u16::MAX;
                }
                if kind == KIND_NOP {
                    kind = KIND_PLAY_FRAME;
                    arg = f;
                } else {
                    kind = KIND_MULTI;
                }
                pc += 1;
            }
            Instr::PlayFrameTile(f) => {
                max_mod17 = u16::MAX;
                if kind == KIND_NOP {
                    kind = KIND_PLAY_FRAME_TILE;
                    arg = f;
                } else {
                    kind = KIND_MULTI;
                }
                pc += 1;
            }
            Instr::FollowMainGraphic => {
                max_mod17 = u16::MAX;
                reads_main = true;
                if kind == KIND_NOP {
                    kind = KIND_FOLLOW_MAIN;
                } else {
                    kind = KIND_MULTI;
                }
                pc += 1;
            }
            Instr::EngineFrame(f) => {
                max_mod17 = u16::MAX;
                reads_main = true;
                if kind == KIND_NOP {
                    kind = KIND_ENGINE_FRAME;
                    arg = u16::from(f);
                } else {
                    kind = KIND_MULTI;
                }
                pc += 1;
            }
            Instr::EngineSet(n) => {
                max_mod17 = u16::MAX;
                reads_main = true;
                non_idempotent = true;
                if kind == KIND_NOP {
                    kind = KIND_ENGINE_SET;
                    arg = u16::from(n);
                } else {
                    kind = KIND_MULTI;
                }
                pc += 1;
            }
            Instr::PlaySound(_) | Instr::ClearCursorMarker | Instr::Nop => pc += 1,
            Instr::Goto(t) => pc = usize::from(t),
            Instr::Wait(n) => {
                let next_pc = u16::try_from(pc + 1).ok()?;
                let step_walks = if n == 0 { 256 } else { u16::from(n) };
                let overwrites = matches!(kind, KIND_ENGINE_FRAME | KIND_ENGINE_SET);
                let idempotent = !non_idempotent && kind != KIND_MULTI;
                let pure_nop = kind == KIND_NOP;
                return Some(RawRun {
                    entry: RunEntry {
                        walks: 0,
                        next_pc,
                        arg,
                        wait_byte: n.wrapping_sub(1),
                        tag: kind,
                    },
                    step_walks,
                    max_mod17,
                    reads_main,
                    overwrites,
                    idempotent,
                    pure_nop,
                });
            }
            _ => return None,
        }
    }
    None
}

/// Compile a common non-drawing run (`Move`, `SetVerticalPosition`, and/or `WaitRandom`, each
/// optionally combined with a single `PlayFrame` plus no-ops/`Goto`) into a `RunEntry` with
/// `walks == 0`. Returns `None` for any other instruction or operand out of encoding range.
fn compile_fast_run(instrs: &[Instr], pos: usize) -> Option<RunEntry> {
    let mut pc = pos;
    let mut play: Option<u16> = None;
    let mut move_d: Option<u8> = None;
    let mut set_vert: Option<i8> = None;
    for _ in 0..RUN_LIMIT {
        match *instrs.get(pc)? {
            Instr::PlayFrame(f) => {
                if play.is_some() {
                    return None;
                }
                play = Some(f);
                pc += 1;
            }
            Instr::Move(d) => {
                if move_d.is_some() || set_vert.is_some() {
                    return None;
                }
                move_d = Some(d);
                pc += 1;
            }
            Instr::SetVerticalPosition(y) => {
                if move_d.is_some() {
                    return None;
                }
                set_vert = Some(y);
                pc += 1;
            }
            Instr::PlaySound(_) | Instr::ClearCursorMarker | Instr::Nop => pc += 1,
            Instr::Goto(t) => pc = usize::from(t),
            Instr::Wait(n) => {
                let next_pc = u16::try_from(pc + 1).ok()?;
                let wait_byte = n.wrapping_sub(1);
                if let Some(d) = move_d {
                    return match play {
                        None => Some(RunEntry {
                            walks: 0,
                            next_pc,
                            arg: u16::from(d),
                            wait_byte,
                            tag: FAST_MOVE_ONLY,
                        }),
                        Some(f) if d < 32 => Some(RunEntry {
                            walks: 0,
                            next_pc,
                            arg: f,
                            wait_byte,
                            tag: FAST_MOVE_PLAY | (d << 3),
                        }),
                        Some(_) => None,
                    };
                }
                if let Some(y) = set_vert {
                    return match play {
                        None => Some(RunEntry {
                            walks: 0,
                            next_pc,
                            arg: u16::from(y as u8),
                            wait_byte,
                            tag: FAST_SET_VERT_WAIT,
                        }),
                        Some(f) if (-16..=15).contains(&y) => Some(RunEntry {
                            walks: 0,
                            next_pc,
                            arg: f,
                            wait_byte,
                            tag: FAST_PLAY_SET_VERT_WAIT | (((y as u8) & 0x1f) << 3),
                        }),
                        Some(_) => None,
                    };
                }
                return None;
            }
            Instr::WaitRandom { min, max } => {
                if max < min || move_d.is_some() {
                    return None;
                }
                let next_pc = u16::try_from(pc + 1).ok()?;
                if let Some(y) = set_vert {
                    if play.is_some() {
                        return None;
                    }
                    return Some(RunEntry {
                        walks: 0,
                        next_pc,
                        arg: u16::from(max) | (u16::from(y as u8) << 8),
                        wait_byte: min,
                        tag: FAST_SET_VERT_WAIT_RAND,
                    });
                }
                return match play {
                    None => Some(RunEntry {
                        walks: 0,
                        next_pc,
                        arg: u16::from(max),
                        wait_byte: min,
                        tag: FAST_WAIT_RAND,
                    }),
                    Some(f) if max - min < 31 => Some(RunEntry {
                        walks: 0,
                        next_pc,
                        arg: f,
                        wait_byte: min,
                        tag: FAST_PLAY_WAIT_RAND | ((max - min + 1) << 3),
                    }),
                    Some(_) => None,
                };
            }
            _ => return None,
        }
    }
    None
}

impl DrawRuns {
    /// Return the shared compiled runs for the stock iscript program, or compile a fresh copy for
    /// a custom program.
    pub(crate) fn for_program(instrs: &[Instr]) -> Self {
        let stock = crate::game::Program::STOCK.instrs;
        if std::ptr::eq(instrs.as_ptr(), stock.as_ptr()) && instrs.len() == stock.len() {
            STOCK_DRAW_RUNS.get_or_init(|| Self::build(stock)).clone()
        } else {
            Self::build(instrs)
        }
    }

    pub(crate) fn build(instrs: &[Instr]) -> Self {
        // Initialize the static LO periodicity table during setup, never during stepping.
        let _ = special_periodic_limits();
        let len = instrs.len();
        let mut raw: Vec<Option<RawRun>> = (0..len).map(|pos| compile_run(instrs, pos)).collect();
        for pos in 1..len.saturating_sub(1) {
            if matches!(instrs[pos - 1], Instr::Wait(1))
                && matches!(instrs[pos], Instr::FollowMainGraphic)
                && matches!(instrs[pos + 1], Instr::Goto(t) if usize::from(t) + 1 == pos)
                && let Some(r) = &mut raw[pos]
            {
                r.entry.tag |= FLAG_FOLLOW_LOOP;
            }
        }

        // Follow `next_pc` chains to compute consecutive drawing walks, cycle periods, and
        // chain-wide properties (`reads_main`, `overwrites`, `idempotent`, `pure_nop`).
        const UNSET: u32 = u32::MAX;
        const ON_CHAIN: u32 = u32::MAX - 1;
        let mut walks = vec![UNSET; len];
        let mut entries = vec![RunEntry::default(); len];
        let mut cycle_walks = vec![0u16; len];
        let mut max_mod17 = vec![0u16; len];
        let mut chain: Vec<usize> = Vec::new();

        for start in 0..len {
            if walks[start] != UNSET {
                continue;
            }
            let mut pos = start;
            let (mut count, mut tail_reads_main, mut tail_overwrites, mut tail_max_mod17) = loop {
                match walks.get(pos) {
                    None => break (0u32, false, true, 0u16),
                    Some(&ON_CHAIN) => {
                        let cyc_idx = chain.iter().position(|&p| p == pos).unwrap_or(0);
                        let cyc = &chain[cyc_idx..];
                        let mut cyc_sum = 0u32;
                        let mut cyc_reads_main = false;
                        let mut cyc_overwrites = true;
                        let mut cyc_idempotent = true;
                        let mut cyc_pure_nop = true;
                        let mut cyc_max_mod17 = 0u16;
                        for &p in cyc {
                            let r = raw[p].unwrap();
                            cyc_sum = cyc_sum.saturating_add(u32::from(r.step_walks));
                            cyc_reads_main |= r.reads_main;
                            cyc_overwrites &= r.overwrites;
                            cyc_idempotent &= r.idempotent;
                            cyc_pure_nop &= r.pure_nop;
                            cyc_max_mod17 = cyc_max_mod17.max(r.max_mod17);
                        }
                        let period = u16::try_from(cyc_sum).unwrap_or(0);
                        for &p in cyc {
                            let mut entry = raw[p].unwrap().entry;
                            entry.walks = FOREVER;
                            if cyc_reads_main {
                                entry.tag |= FLAG_READS_MAIN;
                            }
                            if cyc_overwrites {
                                entry.tag |= FLAG_OVERWRITES;
                            }
                            if period != 0 {
                                cycle_walks[p] = period;
                                if cyc_idempotent {
                                    entry.tag |= FLAG_IDEMPOTENT;
                                }
                                if cyc_pure_nop {
                                    entry.tag |= FLAG_PURE_NOP;
                                }
                            }
                            entries[p] = entry;
                            max_mod17[p] = cyc_max_mod17;
                            walks[p] = u32::from(FOREVER);
                        }
                        chain.truncate(cyc_idx);
                        break (
                            u32::from(FOREVER),
                            cyc_reads_main,
                            cyc_overwrites,
                            cyc_max_mod17,
                        );
                    }
                    Some(&UNSET) => {}
                    Some(&known) => {
                        let e = entries[pos];
                        let ov = known == 0 || e.overwrites();
                        let mm = if known == 0 { 0 } else { max_mod17[pos] };
                        break (known, e.reads_main(), ov, mm);
                    }
                }
                match raw[pos] {
                    None => {
                        walks[pos] = 0;
                        break (0, false, true, 0);
                    }
                    Some(r) => {
                        walks[pos] = ON_CHAIN;
                        chain.push(pos);
                        pos = usize::from(r.entry.next_pc);
                    }
                }
            };

            for p in chain.drain(..).rev() {
                let r = raw[p].unwrap();
                if count != u32::from(FOREVER) {
                    count = (count + u32::from(r.step_walks)).min(u32::from(FOREVER - 1));
                }
                tail_reads_main |= r.reads_main;
                tail_overwrites &= r.overwrites;
                tail_max_mod17 = tail_max_mod17.max(r.max_mod17);
                let mut entry = r.entry;
                entry.walks = count as u16;
                if tail_reads_main {
                    entry.tag |= FLAG_READS_MAIN;
                }
                if tail_overwrites {
                    entry.tag |= FLAG_OVERWRITES;
                }
                entries[p] = entry;
                max_mod17[p] = tail_max_mod17;
                walks[p] = count;
            }
        }

        // Populate compiled fast non-drawing runs at non-drawing positions (`walks == 0`).
        for (pos, entry) in entries.iter_mut().enumerate() {
            if entry.walks == 0
                && let Some(e) = compile_fast_run(instrs, pos)
            {
                *entry = e;
            }
        }

        Self {
            entries: Arc::from(entries),
            cycle_walks: Arc::from(cycle_walks),
            max_mod17: Arc::from(max_mod17),
        }
    }

    #[inline]
    pub(crate) fn entry(&self, pos: u16) -> RunEntry {
        self.entries
            .get(usize::from(pos))
            .copied()
            .unwrap_or_default()
    }

    #[inline]
    pub(crate) fn cycle_walks(&self, pos: u16) -> u16 {
        self.cycle_walks.get(usize::from(pos)).copied().unwrap_or(0)
    }

    /// Maximum multiple-of-17 frameset played along the drawing-run chain from `pos` (0 when none
    /// or non-drawing), or `u16::MAX` if any run may write a non-multiple-of-17 frameset.
    #[inline]
    pub(crate) fn max_mod17_frameset(&self, pos: u16) -> u16 {
        self.max_mod17.get(usize::from(pos)).copied().unwrap_or(0)
    }

    /// The consecutive drawing walks starting with the one that runs the script from `pos`.
    #[inline]
    pub(crate) fn walks(&self, pos: u16) -> u16 {
        self.entry(pos).walks
    }
}

impl crate::recopy::Recopy for DrawRuns {
    /// The three tables are built together, so sharing `entries` means sharing all of them.
    fn recopy(&mut self, src: &Self) {
        let Self {
            entries,
            cycle_walks,
            max_mod17,
        } = self;
        if !Arc::ptr_eq(entries, &src.entries) {
            entries.clone_from(&src.entries);
            cycle_walks.clone_from(&src.cycle_walks);
            max_mod17.clone_from(&src.max_mod17);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_follow_runs_to_the_first_other_run() {
        let instrs = [
            Instr::PlayFrame(1),
            Instr::Wait(2),
            Instr::PlaySound(0),
            Instr::PlayFrame(2),
            Instr::Wait(3),
            Instr::Move(4),
            Instr::Wait(1),
            // A cycle: 7 and 9 loop.
            Instr::EngineSet(0),
            Instr::Wait(1),
            Instr::EngineSet(1),
            Instr::Wait(0),
            Instr::Goto(7),
        ];
        let d = DrawRuns::build(&instrs);
        assert_eq!(d.walks(0), 5);
        assert_eq!(d.walks(2), 3);
        assert_eq!(d.walks(5), 0);
        assert_eq!(
            d.entry(5).fast_run(),
            Some(FastRun::Move {
                play: None,
                d: 4,
                wait: 0,
            })
        );
        assert_eq!(d.walks(7), FOREVER);
        assert_eq!(d.walks(9), FOREVER);
        assert_eq!(d.walks(11), FOREVER);
        assert_eq!(d.walks(12), 0);
        assert_eq!(d.cycle_walks(9), 257);
        assert_eq!(d.cycle_walks(11), 257);
        assert!(d.entry(7).overwrites());
        assert!(!d.entry(0).reads_main());
    }

    /// Every `WaitRandom` range a compiled run keeps decodes to its own operands, up to a
    /// maximum of 255.
    #[test]
    fn compiled_wait_random_keeps_every_range() {
        for min in 0..=255u8 {
            for max in min..=255u8 {
                for play in [None, Some(34)] {
                    let instrs: Vec<Instr> = play
                        .map(Instr::PlayFrame)
                        .into_iter()
                        .chain([Instr::WaitRandom { min, max }, Instr::Goto(0)])
                        .collect();
                    let Some(run) = compile_fast_run(&instrs, 0) else {
                        assert!(
                            play.is_some() && max - min >= 31,
                            "{min}..={max} not compiled"
                        );
                        continue;
                    };
                    assert_eq!(
                        run.fast_run(),
                        Some(FastRun::WaitRand { play, min, max }),
                        "{min}..={max} with {play:?}"
                    );
                }
            }
        }
    }
}
