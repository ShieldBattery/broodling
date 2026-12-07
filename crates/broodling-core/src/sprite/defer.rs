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

use super::{Image, image_flags};
use crate::game::Game;
use crate::list::Slot;
use broodling_rules::iscript::Instr;

/// Coming drawing walks too many to count: a run that loops back to itself only drawing.
pub(crate) const FOREVER: u16 = u16::MAX;

/// Instructions a drawing run may execute before its `Wait`; no stock run comes near it.
const RUN_LIMIT: usize = 64;

/// Per-instruction facts about drawing runs, derived from the program once per game.
#[derive(Clone, Debug)]
pub struct DrawRuns {
    /// One bit per instruction, set where a script stopped with wait 0 re-runs a follow loop:
    /// `Wait 1` before it, `FollowMainGraphic` at it, a `Goto` back to the wait after it.
    follow: Box<[u64]>,
    /// Per instruction: how many consecutive walks are drawing walks, starting with the walk
    /// that runs the script from it ([`FOREVER`] for a cycle of drawing runs, saturating).
    walks: Box<[u16]>,
}

/// The drawing run from `pos`: the walks until the run after it (the `Wait`'s count, 256 for
/// `Wait 0`) and the position that run starts at, or `None` if the run does anything else.
fn drawing_run(instrs: &[Instr], pos: usize) -> Option<(u16, usize)> {
    let mut pc = pos;
    for _ in 0..RUN_LIMIT {
        match *instrs.get(pc)? {
            Instr::PlayFrame(_)
            | Instr::PlayFrameTile(_)
            | Instr::FollowMainGraphic
            | Instr::EngineFrame(_)
            | Instr::EngineSet(_) => pc += 1,
            Instr::Goto(t) => pc = usize::from(t),
            Instr::Wait(n) => return Some((if n == 0 { 256 } else { u16::from(n) }, pc + 1)),
            _ => return None,
        }
    }
    None
}

impl DrawRuns {
    pub(crate) fn build(instrs: &[Instr]) -> Self {
        let mut follow = vec![0u64; instrs.len().div_ceil(64)].into_boxed_slice();
        for pos in 1..instrs.len().saturating_sub(1) {
            if matches!(instrs[pos - 1], Instr::Wait(1))
                && matches!(instrs[pos], Instr::FollowMainGraphic)
                && matches!(instrs[pos + 1], Instr::Goto(t) if usize::from(t) + 1 == pos)
            {
                follow[pos / 64] |= 1 << (pos % 64);
            }
        }
        // Each position's count is its run's walks plus the count where the next run starts,
        // found by following runs until a known count, a run that is not drawing, or a cycle.
        const UNSET: u32 = u32::MAX;
        const ON_CHAIN: u32 = u32::MAX - 1;
        let mut walks = vec![UNSET; instrs.len()];
        let mut chain = Vec::new();
        for start in 0..instrs.len() {
            let mut pos = start;
            let tail = loop {
                match walks.get(pos) {
                    None => break 0,
                    Some(&ON_CHAIN) => break u32::from(FOREVER),
                    Some(&UNSET) => {}
                    Some(&known) => break known,
                }
                match drawing_run(instrs, pos) {
                    None => {
                        walks[pos] = 0;
                        break 0;
                    }
                    Some((n, next)) => {
                        walks[pos] = ON_CHAIN;
                        chain.push((pos, n));
                        pos = next;
                    }
                }
            };
            let mut count = tail;
            for (pos, n) in chain.drain(..).rev() {
                count = (count + u32::from(n)).min(u32::from(FOREVER));
                walks[pos] = count;
            }
        }
        Self {
            follow,
            walks: walks.into_iter().map(|w| w as u16).collect(),
        }
    }

    /// A follow loop re-runs from `pos`.
    pub(crate) fn follow_loop(&self, pos: u16) -> bool {
        let pos = usize::from(pos);
        self.follow
            .get(pos / 64)
            .is_some_and(|bits| bits >> (pos % 64) & 1 != 0)
    }

    /// The consecutive drawing walks starting with the one that runs the script from `pos`.
    pub(crate) fn walks(&self, pos: u16) -> u16 {
        self.walks.get(usize::from(pos)).copied().unwrap_or(0)
    }
}

impl crate::recopy::Recopy for DrawRuns {
    fn recopy(&mut self, src: &Self) {
        let Self { follow, walks } = self;
        follow.recopy(&src.follow);
        walks.recopy(&src.walks);
    }
}

/// What a real drawing run must leave, for the debug check of the replay against it.
#[cfg(debug_assertions)]
pub(crate) struct ExpectedRun {
    image: Image,
    rng: crate::rng::Rng,
    sprite: super::Sprite,
    images_used: u32,
}

/// What a replay reads besides the images: the program and the tileset.
#[derive(Clone, Copy)]
struct Replay<'a> {
    instrs: &'a [Instr],
    tileset: u8,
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

impl<K> Default for Cycles<K> {
    fn default() -> Self {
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
            *self = Self::default();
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
    /// One drawing run of `img` from its position, its wait being 0. `main` is the sprite's
    /// main image as it stands at this step, `None` if `img` is the main image.
    fn run(self, img: &mut Image, main: Option<&Image>) {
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

    /// `img`, stepped alone, after `walks` walks: the main image, whose runs read only itself.
    fn alone(self, img: &mut Image, walks: u32) {
        let (mut done, mut cycles) = (0u32, Cycles::default());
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

    /// `img` after `walks` walks, with the main image `main` as it was before them, stepped
    /// before `img` in each walk if `main_first`.
    fn with_main(self, img: &mut Image, mut main: Image, main_first: bool, walks: u32) {
        let (mut done, mut main_done) = (0u32, 0u32);
        let (mut cycles, mut joint) = (Cycles::default(), Cycles::default());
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

/// Write the fields a drawing run owns from `from` into `to`.
fn write_drawn(to: &mut Image, from: &Image) {
    to.frameset = from.frameset;
    to.frame = from.frame;
    to.direction = from.direction;
    to.flags = (to.flags & !image_flags::FLIPPED) | (from.flags & image_flags::FLIPPED);
    to.iscript.pos = from.iscript.pos;
    to.iscript.wait = from.iscript.wait;
}

impl Game {
    fn replayer(&self) -> Replay<'_> {
        Replay {
            instrs: self.program.instrs,
            tileset: self.tileset,
        }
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
        match main {
            None => out.iscript.wait = out.iscript.wait.saturating_sub(walks as u8),
            Some(m) if m == image => self.replayer().alone(&mut out, walks),
            Some(m) => self
                .replayer()
                .with_main(&mut out, self.images[m], main_first, walks),
        }
        out
    }

    /// Write what the walks leave `image` into its record, as [`Self::replayed`].
    fn replay_image(&mut self, image: Slot, main: Option<Slot>, main_first: bool, walks: u32) {
        let wait = &mut self.images[image].iscript.wait;
        if u32::from(*wait) >= walks {
            *wait -= walks as u8;
        } else {
            let out = self.replayed(image, main, main_first, walks);
            write_drawn(&mut self.images[image], &out);
        }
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
    /// Everything that writes what a drawing run reads or writes, or reads what it writes,
    /// comes after this.
    #[inline]
    pub(crate) fn catch_up(&mut self, sprite: Slot) {
        let slept = self.take_slept(sprite);
        if slept != 0 {
            self.replay_slept(sprite, u32::from(slept));
        }
    }

    #[inline(never)]
    fn replay_slept(&mut self, sprite: Slot, walks: u32) {
        // Most often every image only counted its wait down.
        let only_waits = self
            .sprite_images(sprite)
            .all(|image| u32::from(self.images[image].iscript.wait) >= walks);
        if only_waits {
            let mut cur = self.sprites[sprite].images.head();
            while let Some(image) = cur.get() {
                self.images[image].iscript.wait -= walks as u8;
                cur = self.image_links[image.index()].next;
            }
            return;
        }
        let main = self.drawing_main(sprite);
        // The main image is written last: every other image replays from its record as it was.
        let mut main_first = false;
        let mut cur = self.sprites[sprite].images.head();
        while let Some(image) = cur.get() {
            cur = self.image_links[image.index()].next;
            if Some(image) == main {
                main_first = true;
                continue;
            }
            self.replay_image(image, main, main_first, walks);
        }
        if let Some(m) = main {
            self.replay_image(m, main, false, walks);
        }
    }

    /// Re-facing the sprite to `direction` and `flipped` would change nothing, judged without
    /// catching it up: no image follows the special offset, and every directional image holds
    /// them, and so does the drawing main image. A slept walk's drawing runs copy a direction
    /// and flip only from the main image, which they do not change, so each image holds either
    /// its own or the main image's as it stands.
    pub(crate) fn facing_held(&self, sprite: Slot, direction: u8, flipped: bool) -> bool {
        let holds = |i: &Image| (i.direction, i.flipped()) == (direction, flipped);
        let held = self
            .drawing_main(sprite)
            .is_none_or(|m| holds(&self.images[m]))
            && self.sprite_images(sprite).all(|image| {
                let i = &self.images[image];
                i.flags & image_flags::SPECIAL_OFFSET == 0
                    && (i.flags & image_flags::DIRECTIONAL == 0 || holds(i))
            });
        debug_assert!(
            !held
                || self.sprite_images(sprite).all(|image| {
                    let i = self.materialized(image);
                    i.flags & image_flags::DIRECTIONAL == 0 || holds(&i)
                }),
            "a slept walk changed a direction"
        );
        held
    }

    /// The drawing run the real interpreter is about to make, replayed on a copy, with what the
    /// step must leave alone, for a debug check of the replay against it: `None` if the step is
    /// not a drawing run.
    #[cfg(debug_assertions)]
    pub(crate) fn expected_drawing_run(&self, sprite: Slot, image: Slot) -> Option<ExpectedRun> {
        let i = self.images[image];
        let main = self.drawing_main(sprite)?;
        if i.iscript.wait != 0
            || super::sleep::transitioning(i.draw_function)
            || self.draw_runs.walks(i.iscript.pos) == 0
        {
            return None;
        }
        let mut out = i;
        let m = (main != image).then(|| self.images[main]);
        self.replayer().run(&mut out, m.as_ref());
        Some(ExpectedRun {
            image: out,
            rng: self.rng,
            sprite: self.sprites[sprite],
            images_used: self.images.count().used(),
        })
    }

    /// The debug check: the real step left the image's whole record as the replay said, and
    /// drew no random number, left its sprite's record alone and created or ended no image.
    #[cfg(debug_assertions)]
    pub(crate) fn check_drawing_run(&self, sprite: Slot, image: Slot, expected: &ExpectedRun) {
        debug_assert_eq!(
            self.images[image], expected.image,
            "a drawing run replays differently"
        );
        debug_assert_eq!(self.rng, expected.rng, "a drawing run drew");
        debug_assert_eq!(
            self.sprites[sprite], expected.sprite,
            "a drawing run changed its sprite"
        );
        debug_assert_eq!(
            self.images.count().used(),
            expected.images_used,
            "a drawing run created or ended an image"
        );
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
            Instr::PlayFrame(2),
            Instr::Wait(3),
            Instr::PlaySound(0),
            Instr::Wait(1),
            // A cycle: 6 and 8 loop.
            Instr::EngineSet(0),
            Instr::Wait(1),
            Instr::EngineSet(1),
            Instr::Wait(0),
            Instr::Goto(6),
        ];
        let d = DrawRuns::build(&instrs);
        assert_eq!(d.walks(0), 5);
        assert_eq!(d.walks(2), 3);
        assert_eq!(d.walks(4), 0);
        assert_eq!(d.walks(6), FOREVER);
        assert_eq!(d.walks(8), FOREVER);
        assert_eq!(d.walks(10), FOREVER);
        assert_eq!(d.walks(11), 0);
    }
}
