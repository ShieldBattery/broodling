//! Deferred drawing (sprites spec 11): the walks a sleeping sprite skips may play frames, and
//! those frames are computed when something reads them, not when the walks come.
//!
//! A drawing run is a script run that executes only `PlayFrame`, `PlayFrameTile`,
//! `FollowMainGraphic`, `EngineFrame`, `EngineSet` and `Goto` before it stops at a `Wait`. Such a
//! run writes only its own image's frameset, frame, direction, flip, script position and wait
//! (the draw function it re-applies acts only for the warp flash, which never sleeps), and reads
//! only those, the sprite's main image's and constant data: the GRP frame counts and the tileset.
//! It draws no random number and touches no unit, list or pool. So a walk in which every image
//! only counts its wait down or makes a drawing run can be taken later, by replaying it, with the
//! same result, as long as nothing those runs read or write is touched in between.
//!
//! Which walks are drawing walks is static: from a script position, the run is a drawing run or
//! not whatever the image's frames, and it stops at a fixed `Wait`. [`DrawRuns`] holds, per
//! instruction, how many consecutive walks are drawing walks starting with the one that runs the
//! script from it. An image's coming drawing walks are then its wait plus that count, and they
//! depend on nothing but its script position and wait.
//!
//! Replaying needs each image's own record and the main image's at each walk. The main image's
//! runs read only itself, so it replays alone; any other image replays with a copy of the main
//! image advanced to the walk it steps in, before or after the main image's own step there by
//! the list order. Both go round in cycles, alone or together, and a replay skips whole cycles,
//! so what it costs follows the cycle's length and not how long the sprite slept.

use super::draw_runs::{
    DrawRuns, FOREVER, KIND_ENGINE_FRAME, KIND_ENGINE_SET, KIND_FOLLOW_MAIN, KIND_MULTI, KIND_NOP,
    KIND_PLAY_FRAME, KIND_PLAY_FRAME_TILE, RUN_LIMIT,
};
use super::{Image, image_flags};
use crate::game::Game;
use crate::list::Slot;
use broodling_rules::iscript::Instr;

/// What a replay reads besides the images: compiled runs, the program and the tileset.
#[derive(Clone, Copy)]
struct Replay<'a> {
    runs: &'a DrawRuns,
    instrs: &'a [Instr],
    tileset: u8,
}

impl<'a> Replay<'a> {
    #[inline(always)]
    const fn new(runs: &'a DrawRuns, instrs: &'a [Instr], tileset: u8) -> Self {
        Self {
            runs,
            instrs,
            tileset,
        }
    }
}

/// `frame = frameset + direction`, as every writer below leaves it.
fn refresh(img: &mut Image) {
    img.frame = img.frameset.wrapping_add(u16::from(img.direction));
}

/// `PlayFrame(f)`.
fn play(img: &mut Image, frameset: u16) {
    if img.frameset != frameset {
        img.frameset = frameset;
        refresh(img);
    }
}

/// Copy direction and flip from `main` with the given frameset (`FollowMainGraphic`,
/// `EngineFrame`, `EngineSet`).
fn copy_from(img: &mut Image, main: &Image, frameset: u16) {
    img.frameset = frameset;
    img.direction = main.direction;
    img.flags = (img.flags & !image_flags::FLIPPED) | (main.flags & image_flags::FLIPPED);
    refresh(img);
}

/// The fields a drawing run reads of its own image and writes, at a run's start.
type RunState = (u16, u16, u16, u8, u16);

fn run_state(img: &Image) -> RunState {
    (
        img.iscript.pos,
        img.frameset,
        img.frame,
        img.direction,
        img.flags & image_flags::FLIPPED,
    )
}

/// Cycle finding over a replay's run starts (Brent's). The key at a run start is everything
/// the walks after it depend on, so a run start whose key equals an earlier one's goes on the
/// same way from there, and whole cycles of walks can be skipped.
struct Cycles<K> {
    /// The marked run start: its walk and its key.
    mark: Option<(u32, K)>,
    /// Run starts since the mark, and how many before it moves.
    since: u32,
    power: u32,
}

impl<K> Cycles<K> {
    const fn new() -> Self {
        Self {
            mark: None,
            since: 0,
            power: 0,
        }
    }
}

impl<K: Copy + PartialEq> Cycles<K> {
    /// At a run start in walk `done` with `key`, skip as many whole cycles as keep the run start
    /// no later than walk `limit`, the last the key speaks for.
    fn skip(&mut self, key: K, done: &mut u32, limit: u32) {
        if let Some((then, was)) = self.mark
            && was == key
        {
            let period = *done - then;
            *done += (limit - *done) / period * period;
            *self = Self::new();
            return;
        }
        self.since += 1;
        if self.mark.is_none() || self.since >= self.power {
            self.mark = Some((*done, key));
            self.since = 0;
            self.power = self.power.max(1) * 2;
        }
    }
}

impl Replay<'_> {
    /// One drawing run of `img` from its position, its wait being 0, using the compiled run table.
    /// `main` is the sprite's main image as it stands at this step, `None` if `img` is the main
    /// image.
    #[inline(always)]
    fn run(self, img: &mut Image, main: Option<&Image>) {
        let entry = self.runs.entry(img.iscript.pos);
        self.run_entry(img, main, entry);
    }

    /// Execute an already-fetched compiled drawing run `entry` on `img`.
    #[inline(always)]
    fn run_entry(self, img: &mut Image, main: Option<&Image>, entry: super::draw_runs::RunEntry) {
        debug_assert!(entry.walks != 0, "a drawing run taken at {:?}", img.iscript);
        debug_assert!(!super::sleep::transitioning(img.draw_function));
        #[cfg(debug_assertions)]
        let before = *img;
        match entry.kind() {
            KIND_NOP => {}
            KIND_PLAY_FRAME => play(img, entry.arg),
            KIND_PLAY_FRAME_TILE => {
                let f = u16::from(self.tileset).wrapping_add(entry.arg);
                if f < Game::grp_frames(img.id) {
                    play(img, f);
                }
            }
            KIND_FOLLOW_MAIN => {
                let m = *main.unwrap_or(img);
                if img.frame != m.frame || img.flipped() != m.flipped() {
                    copy_from(img, &m, m.frameset);
                }
            }
            KIND_ENGINE_FRAME => {
                let m = *main.unwrap_or(img);
                copy_from(img, &m, entry.arg);
            }
            KIND_ENGINE_SET => {
                let m = *main.unwrap_or(img);
                let frameset = Game::grp_frames(m.id)
                    .wrapping_mul(entry.arg)
                    .wrapping_add(m.frameset);
                copy_from(img, &m, frameset);
            }
            KIND_MULTI => {
                self.run_slow(img, main);
                return;
            }
            _ => {
                debug_assert!(false, "a slept walk ran {:?}", img.iscript);
                return;
            }
        }
        img.iscript.pos = entry.next_pc;
        img.iscript.wait = entry.wait_byte;
        #[cfg(debug_assertions)]
        {
            let mut check = before;
            self.run_slow(&mut check, main);
            debug_assert_eq!(*img, check, "compiled drawing run differs from interpreter");
        }
    }

    /// Reference interpreter for a drawing run (used for `KIND_MULTI` and debug verification).
    #[inline(never)]
    fn run_slow(self, img: &mut Image, main: Option<&Image>) {
        debug_assert!(!super::sleep::transitioning(img.draw_function));
        let mut pc = img.iscript.pos;
        for _ in 0..RUN_LIMIT {
            let Some(&instr) = self.instrs.get(usize::from(pc)) else {
                break;
            };
            pc += 1;
            match instr {
                Instr::PlayFrame(f) => play(img, f),
                Instr::PlayFrameTile(f) => {
                    let f = u16::from(self.tileset).wrapping_add(f);
                    if f < Game::grp_frames(img.id) {
                        play(img, f);
                    }
                }
                Instr::PlaySound(_) | Instr::ClearCursorMarker | Instr::Nop => {}
                Instr::Goto(t) => pc = t,
                Instr::Wait(n) => {
                    img.iscript.pos = pc;
                    img.iscript.wait = n.wrapping_sub(1);
                    return;
                }
                Instr::FollowMainGraphic => {
                    let m = *main.unwrap_or(img);
                    if img.frame != m.frame || img.flipped() != m.flipped() {
                        copy_from(img, &m, m.frameset);
                    }
                }
                Instr::EngineFrame(f) => {
                    let m = *main.unwrap_or(img);
                    copy_from(img, &m, u16::from(f));
                }
                Instr::EngineSet(n) => {
                    let m = *main.unwrap_or(img);
                    let frameset = Game::grp_frames(m.id)
                        .wrapping_mul(u16::from(n))
                        .wrapping_add(m.frameset);
                    copy_from(img, &m, frameset);
                }
                _ => break,
            }
        }
        debug_assert!(false, "a slept walk ran {:?}", img.iscript);
    }

    /// `img`, stepped alone, after `walks` walks: the main image, or any image whose drawing runs
    /// do not read `main`. Uses precomputed cycle periods for pure-nop and idempotent cycles,
    /// falling back to Brent's cycle finder otherwise.
    fn alone(self, img: &mut Image, walks: u32) {
        #[cfg(debug_assertions)]
        let before = *img;
        if img.frame == img.frameset.wrapping_add(u16::from(img.direction)) {
            self.alone_periods(img, walks);
        } else {
            self.alone_brent(img, walks);
        }
        #[cfg(debug_assertions)]
        {
            let mut check = before;
            self.alone_naive(&mut check, walks);
            debug_assert_eq!(*img, check, "fast alone replay differs from naive stepping");
        }
    }

    /// [`Self::alone`] for an image whose frame is `frameset + direction`.
    fn alone_periods(self, img: &mut Image, walks: u32) {
        let mut done = 0u32;
        loop {
            let wait = u32::from(img.iscript.wait);
            if done + wait >= walks {
                img.iscript.wait -= (walks - done) as u8;
                return;
            }
            done += wait + 1;
            img.iscript.wait = 0;
            let pos = img.iscript.pos;
            let cyc = u32::from(self.runs.cycle_walks(pos));
            if cyc != 0 {
                let entry = self.runs.entry(pos);
                let rem = walks - done;
                if entry.is_pure_nop() {
                    if rem >= cyc {
                        done += (rem / cyc) * cyc;
                    }
                } else if entry.is_idempotent() {
                    let full = rem / cyc;
                    if full >= 2 {
                        done += (full - 1) * cyc;
                    }
                } else {
                    self.alone_brent(img, walks - (done - 1));
                    return;
                }
            }
            self.run(img, None);
        }
    }

    /// Naive per-walk stepping without cycle skipping, for debug verification of [`Self::alone`].
    #[cfg(debug_assertions)]
    fn alone_naive(self, img: &mut Image, walks: u32) {
        let mut done = 0u32;
        loop {
            let wait = u32::from(img.iscript.wait);
            if done + wait >= walks {
                img.iscript.wait -= (walks - done) as u8;
                return;
            }
            done += wait + 1;
            img.iscript.wait = 0;
            self.run_slow(img, None);
        }
    }

    /// Brent's cycle-finding fallback for `alone` (non-idempotent cycles or non-standard `frame`).
    fn alone_brent(self, img: &mut Image, walks: u32) {
        let (mut done, mut cycles) = (0u32, Cycles::new());
        loop {
            let wait = u32::from(img.iscript.wait);
            if done + wait >= walks {
                img.iscript.wait -= (walks - done) as u8;
                return;
            }
            done += wait + 1;
            img.iscript.wait = 0;
            cycles.skip(run_state(img), &mut done, walks);
            self.run(img, None);
        }
    }

    /// Replay an image whose drawing runs all unconditionally overwrite `(frameset, frame,
    /// direction, flipped)` from `main` (`FLAG_OVERWRITES`), with `img.iscript.wait < walks`.
    /// Advances `(pos, wait)` directly using precomputed cycle periods, then runs only the final
    /// drawing run against `main` as seen on that walk.
    fn replay_overwrites(
        self,
        img: &mut Image,
        main_before: &Image,
        main_after: Option<&Image>,
        main_first: bool,
        walks: u32,
    ) {
        #[cfg(debug_assertions)]
        let before = *img;
        let mut done = 0u32;
        let mut pos = img.iscript.pos;
        let mut wait = u32::from(img.iscript.wait);
        let mut last_pos;
        let mut last_run;
        loop {
            done += wait + 1;
            let cyc = u32::from(self.runs.cycle_walks(pos));
            if cyc != 0 {
                let rem = walks - done;
                if rem >= cyc {
                    done += (rem / cyc) * cyc;
                }
            }
            let entry = self.runs.entry(pos);
            last_pos = pos;
            last_run = done;
            pos = entry.next_pc;
            wait = u32::from(entry.wait_byte);
            if done + wait >= walks {
                break;
            }
        }
        let final_wait = (wait - (walks - done)) as u8;
        let seen_walks = if main_first { last_run } else { last_run - 1 };
        let mut main_buf;
        let main_ref = if seen_walks == 0 {
            main_before
        } else if seen_walks == walks
            && let Some(ma) = main_after
        {
            ma
        } else if u32::from(main_before.iscript.wait) >= seen_walks {
            main_before
        } else {
            main_buf = *main_before;
            self.alone(&mut main_buf, seen_walks);
            &main_buf
        };
        img.iscript.pos = last_pos;
        self.run(img, Some(main_ref));
        img.iscript.pos = pos;
        img.iscript.wait = final_wait;
        #[cfg(debug_assertions)]
        {
            let mut check = before;
            self.with_main(&mut check, *main_before, main_first, walks);
            debug_assert_eq!(*img, check, "fast overwrites replay differs from with_main");
        }
    }

    /// `img` after `walks` walks, with the main image `main` as it was before them, stepped
    /// before `img` in each walk if `main_first`.
    fn with_main(self, img: &mut Image, mut main: Image, main_first: bool, walks: u32) {
        let (mut done, mut main_done) = (0u32, 0u32);
        let (mut cycles, mut joint) = (Cycles::new(), Cycles::new());
        let mut sampled_runs = u32::MAX;
        // The main image as the image's run in walk `done` reads it: after that walk's own
        // step of the main image if it comes first, else after the walk before.
        let seen = |done: u32| if main_first { done } else { done - 1 };
        loop {
            let wait = u32::from(img.iscript.wait);
            if done + wait >= walks {
                img.iscript.wait -= (walks - done) as u8;
                return;
            }
            done += wait + 1;
            img.iscript.wait = 0;
            self.alone(&mut main, seen(done) - main_done);
            main_done = seen(done);
            let mut main_runs = main_done + u32::from(main.iscript.wait) + 1;
            if main_runs != sampled_runs {
                // The main image ran since the last run start looked at here. It steps by
                // itself, so the two images' states at a run start decide every later walk.
                let before = done;
                let key = (run_state(img), run_state(&main), main.iscript.wait);
                joint.skip(key, &mut done, walks);
                main_done += done - before;
                main_runs += done - before;
                sampled_runs = main_runs;
            }
            // The main image reads the same until its next run, so the image's runs up to then
            // cycle with its own state.
            let limit = walks.min(if main_first { main_runs - 1 } else { main_runs });
            cycles.skip((run_state(img), main_runs), &mut done, limit);
            self.alone(&mut main, seen(done) - main_done);
            main_done = seen(done);
            self.run(img, Some(&main));
        }
    }
}

/// Replay an image stopped in a `follow_loop` (`Wait 1; FollowMainGraphic; Goto`) whose wait
/// expired during the slept walks (`img.iscript.wait < walks`), given the main image before the
/// walks and as seen on the final walk (`walks` if `main_first`, else `walks - 1`).
///
/// Returns `false` if `main_before` does not satisfy `frame == frameset + direction`, or if `img`
/// already matches `main_seen`'s `(frame, flipped)` with a different `(direction, frameset)` (where
/// an intermediate frame change of `main` could have triggered `FollowMainGraphic`).
#[inline]
fn try_replay_follow_loop(img: &mut Image, main_before: &Image, main_seen: &Image) -> bool {
    if main_before.frame
        != main_before
            .frameset
            .wrapping_add(u16::from(main_before.direction))
    {
        return false;
    }
    let differs = img.frame != main_seen.frame || img.flipped() != main_seen.flipped();
    if !differs && (img.direction != main_seen.direction || img.frameset != main_seen.frameset) {
        return false;
    }
    if differs {
        copy_from(img, main_seen, main_seen.frameset);
    }
    img.iscript.wait = 0;
    true
}

impl Game {
    fn replayer(&self) -> Replay<'_> {
        Replay::new(&self.draw_runs, self.program.instrs, self.tileset)
    }

    /// The sprite's main image if its walks may make drawing runs: the live main image. With
    /// it ended, a sleeping sprite's walks only count waits down.
    pub(crate) fn drawing_main(&self, sprite: Slot) -> Option<Slot> {
        let s = &self.sprites[sprite];
        s.main_image.get().filter(|_| !s.main_image_ended)
    }

    /// `image` as the `walks` walks its sprite skipped leave it, `main` (the drawing main image)
    /// stepping before it if `main_first`.
    fn replayed(&self, image: Slot, main: Option<Slot>, main_first: bool, walks: u32) -> Image {
        let mut out = self.images[image];
        if u32::from(out.iscript.wait) >= walks {
            out.iscript.wait -= walks as u8;
            return out;
        }
        match main {
            None => out.iscript.wait = out.iscript.wait.saturating_sub(walks as u8),
            Some(m) if m == image => self.replayer().alone(&mut out, walks),
            Some(m) => {
                let entry = self.draw_runs.entry(out.iscript.pos);
                if !entry.reads_main() {
                    self.replayer().alone(&mut out, walks);
                    return out;
                }
                let main_before = self.images[m];
                if entry.follow_loop() {
                    let seen_walks = if main_first { walks } else { walks - 1 };
                    let mut main_seen = main_before;
                    if seen_walks != 0 && u32::from(main_seen.iscript.wait) < seen_walks {
                        self.replayer().alone(&mut main_seen, seen_walks);
                    }
                    #[cfg(debug_assertions)]
                    let before_out = out;
                    if try_replay_follow_loop(&mut out, &main_before, &main_seen) {
                        #[cfg(debug_assertions)]
                        {
                            let mut check = before_out;
                            self.replayer()
                                .with_main(&mut check, main_before, main_first, walks);
                            debug_assert_eq!(
                                out, check,
                                "fast follow_loop replay differs from with_main"
                            );
                        }
                        return out;
                    }
                } else if entry.overwrites() {
                    self.replayer().replay_overwrites(
                        &mut out,
                        &main_before,
                        None,
                        main_first,
                        walks,
                    );
                    return out;
                }
                self.replayer()
                    .with_main(&mut out, main_before, main_first, walks);
            }
        }
        out
    }

    /// An image's record as the game holds it: what its sprite's skipped walks leave it.
    pub(crate) fn materialized(&self, image: Slot) -> Image {
        let sprite = self.images[image].parent;
        let slept = self.sleep_slept(sprite);
        if slept == 0 {
            return self.images[image];
        }
        let main = self.drawing_main(sprite);
        let main_first = main.is_some_and(|m| {
            self.sprite_images(sprite)
                .find(|&i| i == m || i == image)
                .is_some_and(|i| i == m && m != image)
        });
        self.replayed(image, main, main_first, u32::from(slept))
    }

    /// Take the walks the sprite skipped: every image's record becomes what they leave it.
    /// Everything that writes what a drawing run reads or writes, or reads what it writes, comes
    /// after this.
    #[inline]
    pub(crate) fn catch_up(&mut self, sprite: Slot) {
        let slept = self.take_slept(sprite);
        if slept != 0 {
            self.replay_slept(sprite, u32::from(slept));
        }
    }

    #[inline(never)]
    fn replay_slept(&mut self, sprite: Slot, walks: u32) {
        let head = self.sprites[sprite].images.head();
        let Some(first) = head.get() else {
            return;
        };
        // Fast path for single-image sprites (no list loop or main_before/main_after copies).
        let second = self.image_links[first.index()].next;
        if second.is_none() {
            if u32::from(self.images[first].iscript.wait) >= walks {
                self.images[first].iscript.wait -= walks as u8;
            } else if self.drawing_main(sprite) == Some(first) {
                let r = Replay::new(&self.draw_runs, self.program.instrs, self.tileset);
                r.alone(&mut self.images[first], walks);
            } else {
                let i = &mut self.images[first];
                i.iscript.wait = i.iscript.wait.saturating_sub(walks as u8);
            }
            return;
        }
        let Some(m) = self.drawing_main(sprite) else {
            let mut cur = head;
            while let Some(image) = cur.get() {
                let i = &mut self.images[image];
                i.iscript.wait = i.iscript.wait.saturating_sub(walks as u8);
                cur = self.image_links[image.index()].next;
            }
            return;
        };
        // Replay the main image first, keeping its pre-sleep copy on the stack for other images.
        let main_before = self.images[m];
        let main_steady = u32::from(main_before.iscript.wait) >= walks;
        let main_after_buf;
        let main_after = if main_steady {
            self.images[m].iscript.wait -= walks as u8;
            &main_before
        } else {
            let r = Replay::new(&self.draw_runs, self.program.instrs, self.tileset);
            r.alone(&mut self.images[m], walks);
            main_after_buf = self.images[m];
            &main_after_buf
        };

        let (mut cur, mut main_first) = if m == first {
            (second, true)
        } else {
            (head, false)
        };
        while let Some(image) = cur.get() {
            cur = self.image_links[image.index()].next;
            if image == m {
                main_first = true;
                continue;
            }
            self.replay_other_image(
                image,
                &main_before,
                main_after,
                main_first,
                main_steady,
                walks,
            );
        }
    }

    /// Replay one non-main image of a sleeping sprite during [`Self::replay_slept`].
    fn replay_other_image(
        &mut self,
        image: Slot,
        main_before: &Image,
        main_after: &Image,
        main_first: bool,
        main_steady: bool,
        walks: u32,
    ) {
        let img = &mut self.images[image];
        if u32::from(img.iscript.wait) >= walks {
            img.iscript.wait -= walks as u8;
        } else {
            let entry = self.draw_runs.entry(img.iscript.pos);
            let mut fast_done = false;
            if main_first && entry.follow_loop() {
                #[cfg(debug_assertions)]
                let before_img = *img;
                if main_steady {
                    if img.frame != main_before.frame || img.flipped() != main_before.flipped() {
                        copy_from(img, main_before, main_before.frameset);
                    }
                    img.iscript.wait = 0;
                    fast_done = true;
                } else if try_replay_follow_loop(img, main_before, main_after) {
                    fast_done = true;
                }
                #[cfg(debug_assertions)]
                if fast_done {
                    let mut check = before_img;
                    self.replayer()
                        .with_main(&mut check, *main_before, true, walks);
                    debug_assert_eq!(
                        self.images[image], check,
                        "fast follow_loop replay differs from with_main"
                    );
                }
            }
            if !fast_done {
                let r = Replay::new(&self.draw_runs, self.program.instrs, self.tileset);
                let img = &mut self.images[image];
                if !entry.reads_main() {
                    r.alone(img, walks);
                } else if entry.overwrites() {
                    r.replay_overwrites(img, main_before, Some(main_after), main_first, walks);
                } else {
                    r.with_main(img, *main_before, main_first, walks);
                }
            }
        }
    }

    /// Execute a compiled drawing run (`entry.walks != 0`) for `image` whose wait is 0 and whose
    /// draw function is not transitioning, given its sprite's live main image `main` and the
    /// already-fetched `entry`. Returns the image's coming drawing walks after the step.
    #[inline]
    pub(crate) fn step_drawing_run_entry(
        &mut self,
        image: Slot,
        main: Slot,
        entry: super::draw_runs::RunEntry,
    ) -> u16 {
        self.assert_caught_up(image);
        debug_assert!(entry.walks != 0);
        debug_assert!(!super::sleep::transitioning(
            self.images[image].draw_function
        ));
        #[cfg(debug_assertions)]
        let (before_img, before_rng, before_imgs, before_inexact, before_sleep) = (
            self.images[image],
            self.rng,
            self.images.count(),
            self.inexact_count(),
            self.sleep[self.images[image].parent.index()],
        );
        let after = if entry.follow_loop() {
            if main != image {
                let m = &self.images[main];
                let (mf, mfl, mfs, md) = (m.frame, m.flags, m.frameset, m.direction);
                let i = &mut self.images[image];
                if i.frame != mf || ((i.flags ^ mfl) & image_flags::FLIPPED != 0) {
                    (i.frameset, i.direction) = (mfs, md);
                    i.flags = (i.flags & !image_flags::FLIPPED) | (mfl & image_flags::FLIPPED);
                    i.frame = mfs.wrapping_add(u16::from(md));
                }
            }
            FOREVER
        } else {
            let m = (main != image && entry.reads_main()).then(|| self.images[main]);
            let r = Replay::new(&self.draw_runs, self.program.instrs, self.tileset);
            r.run_entry(&mut self.images[image], m.as_ref(), entry);
            if entry.walks == FOREVER {
                FOREVER
            } else {
                entry.walks - 1
            }
        };
        #[cfg(debug_assertions)]
        {
            let fast_img = self.images[image];
            let sprite = fast_img.parent;
            self.images[image] = before_img;
            self.run_script(image);
            debug_assert_eq!(
                self.images[image], fast_img,
                "compiled drawing run differs from interpreter"
            );
            debug_assert_eq!(self.rng, before_rng, "compiled drawing run drew from RNG");
            debug_assert_eq!(
                self.images.count(),
                before_imgs,
                "compiled drawing run changed image count"
            );
            debug_assert_eq!(
                self.inexact_count(),
                before_inexact,
                "compiled drawing run marked inexact"
            );
            self.sleep[sprite.index()] = before_sleep;
            let exp_walks = u16::from(self.images[image].iscript.wait)
                .saturating_add(self.draw_runs.walks(self.images[image].iscript.pos));
            debug_assert_eq!(after, exp_walks);
        }
        after
    }
}

#[cfg(test)]
mod tests;
