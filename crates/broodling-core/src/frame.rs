//! The frame loop (`subsystems.md` "Frame pipeline", `commands.md` 1.1, `kernel.md` 3.1): the
//! frame's commands, the frame counter, the object step and the trigger step.
//!
//! The RNG is enabled for all three phases (`kernel.md` 3.5) and nothing else in a frame draws,
//! so the engine keeps it enabled throughout.

use crate::command::{FrameCommands, PlayerCommand};
use crate::game::Game;

/// Which replay batch runs on which frame (`step_replay_commands`, `commands.md` 1.1): at most
/// one batch per step, a batch tagged `N` runs on the step whose frame counter reads `N`, or at
/// once if its tag already lags the counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplayCursor {
    /// The next unread batch.
    next: usize,
    /// The frame of the last batch read, -1 before the first.
    held_frame: i64,
    /// The batch read but not yet run.
    held: Option<usize>,
}

impl Default for ReplayCursor {
    fn default() -> Self {
        Self {
            next: 0,
            held_frame: -1,
            held: None,
        }
    }
}

impl ReplayCursor {
    /// The batch to run on the step whose frame counter reads `frame`, if any.
    pub fn take<'a>(
        &mut self,
        batches: &'a [FrameCommands],
        frame: u32,
    ) -> Option<&'a [PlayerCommand]> {
        let f = i64::from(frame);
        if f > self.held_frame {
            let i = self.next;
            let batch = batches.get(i)?;
            self.next += 1;
            self.held_frame = i64::from(batch.frame);
            if self.held_frame <= f {
                return Some(&batch.commands);
            }
            self.held = Some(i);
            None
        } else if f == self.held_frame {
            let i = self.held.take()?;
            Some(&batches[i].commands)
        } else {
            None
        }
    }
}

impl Game {
    /// One iteration of the game loop: `commands` (the batch for the current frame counter), the
    /// counter increment, the object step and the trigger step.
    pub fn step_frame(&mut self, commands: &[PlayerCommand]) {
        self.step_frame_observed(commands, |_, _| {});
    }

    /// [`Self::step_frame`], showing the game to `after` once each command has run
    /// ([`Self::step_frame_objects_observed`]).
    pub fn step_frame_observed(
        &mut self,
        commands: &[PlayerCommand],
        after: impl FnMut(&Self, usize),
    ) {
        self.step_frame_objects_observed(commands, after);
        self.step_triggers();
        #[cfg(debug_assertions)]
        self.assert_finder_keys();
    }

    /// The first half of [`Self::step_frame`]: the commands, the counter and the object step.
    pub fn step_frame_objects(&mut self, commands: &[PlayerCommand]) {
        self.step_frame_objects_observed(commands, |_, _| {});
    }

    /// [`Self::step_frame_objects`], calling `after` with the game and the index of each command
    /// in `commands` once that command has run, before the counter moves and the object step
    /// runs. The game it sees is mid-frame: a caller reads what one command did (the selection a
    /// recall made, the order a build gave), and the frame counter still reads the batch's frame.
    pub fn step_frame_objects_observed(
        &mut self,
        commands: &[PlayerCommand],
        mut after: impl FnMut(&Self, usize),
    ) {
        // The border-query generation is followed only until the frame loop starts
        // (`unit-finder.md` 4.6).
        self.finder.close_generation_window();
        // The selection history stamp is the network turn counter, which a replay's playback
        // advances once per iteration after the commands: it reads frame + 1 while they run
        // (commands of frames 15 and 51 are stamped 16 and 52).
        let stamp = self.frame.wrapping_add(1) as u16;
        self.processing_commands = true;
        for (i, c) in commands.iter().enumerate() {
            self.execute_command(c.player, &c.command, stamp);
            after(self, i);
        }
        self.processing_commands = false;
        self.frame = self.frame.wrapping_add(1);
        self.step_objects();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;

    fn batch(frame: u32) -> FrameCommands {
        FrameCommands {
            frame,
            commands: vec![PlayerCommand {
                player: 0,
                command: Command::NoEffect { id: frame as u8 },
            }],
        }
    }

    fn run(batches: &[FrameCommands], frames: u32) -> Vec<(u32, u8)> {
        let mut c = ReplayCursor::default();
        let mut out = Vec::new();
        for f in 0..frames {
            if let Some(cmds) = c.take(batches, f)
                && let Command::NoEffect { id } = cmds[0].command
            {
                out.push((f, id));
            }
        }
        out
    }

    #[test]
    fn a_batch_runs_on_its_tag() {
        let b = [batch(0), batch(3), batch(4)];
        assert_eq!(run(&b, 6), vec![(0, 0), (3, 3), (4, 4)]);
    }

    #[test]
    fn an_observed_step_shows_each_command_s_state_and_ends_as_a_plain_step() {
        use crate::list::Slot;
        use crate::sprite::sprite_flags;
        use crate::testkit;
        use broodling_rules::UnitId;

        let mut g = testkit::game();
        let units: Vec<Slot> = [100, 300]
            .iter()
            .map(|&x| {
                let u = g.create_unit(UnitId(7), x, 500, 0).expect("created");
                let s = g.units[u].flingy.sprite;
                g.sprites[s].flags &= !sprite_flags::HIDDEN;
                u
            })
            .collect();
        let commands: Vec<PlayerCommand> = units
            .iter()
            .map(|&u| PlayerCommand {
                player: 0,
                command: Command::Select {
                    tags: vec![g.units.pool.tag_of(u)],
                },
            })
            .collect();
        let mut plain = g.copy_buffer();
        plain.step_frame_objects(&commands);
        let mut seen = Vec::new();
        g.step_frame_objects_observed(&commands, |g, i| {
            seen.push((i, g.selections.units[0][0], g.frame));
        });
        // Each command's own selection, seen before the counter moves on.
        let frame = plain.frame - 1;
        assert_eq!(seen, vec![(0, units[0], frame), (1, units[1], frame)]);
        assert_eq!(g.digest(), plain.digest());
    }

    #[test]
    fn lagging_tags_run_one_batch_per_step() {
        // Tags that lag the counter run late, one per step.
        let b = [batch(2), batch(1), batch(1), batch(7)];
        assert_eq!(run(&b, 9), vec![(2, 2), (3, 1), (4, 1), (7, 7)]);
    }
}
