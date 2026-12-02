//! One network step's work (`step_network`): the departures, each slot's turn
//! through ShieldBattery's filter and the game's own command walk, the turn counter and the
//! sync record.

use super::{Leave, LiveGame, Turn, net_index};
use crate::command::{command_length, decode_command, select_tags};
use crate::game::Inexact;
use crate::setup::player_kind;

/// ShieldBattery's command length (`bw/commands.rs` `command_length`): the game's table, except
/// that save and load end at the first zero byte from offset 5. `None` stops the walk.
fn sb_length(b: &[u8]) -> Option<usize> {
    match *b.first()? {
        0x06 | 0x07 => b.iter().skip(5).position(|&x| x == 0).map(|i| i + 6),
        id => command_length(id, b.get(1).copied()),
    }
}

/// ShieldBattery's walk: each whole command, stopping at the first that is unknown or overruns.
fn sb_commands(mut b: &[u8]) -> impl Iterator<Item = &[u8]> {
    core::iter::from_fn(move || {
        let len = sb_length(b).filter(|&l| l != 0)?;
        let (cmd, rest) = (b.get(..len)?, b.get(len..)?);
        b = rest;
        Some(cmd)
    })
}

/// Whether a tag names no slot of a unit pool of `units` slots (`unit_tag_out_of_pool`).
fn tag_out_of_pool(tag: u32, units: usize) -> bool {
    let mask = if units > 1700 { 0x1fff } else { 0x7ff };
    let index = (tag & mask) as usize;
    tag != 0 && (index == 0 || index > units)
}

/// `filter_invalid_commands` for a live player's turn: whether ShieldBattery keeps `cmd`.
fn sb_keeps(cmd: &[u8], units: usize) -> bool {
    use crate::command::decode::{u16_at, u32_at};
    let out = |tag: u32| tag_out_of_pool(tag, units);
    let tags = |width: usize| {
        cmd.get(2..).unwrap_or(&[]).chunks_exact(width).any(|t| {
            out(if width == 2 {
                u32::from(u16_at(t, 0))
            } else {
                u32_at(t, 0)
            })
        })
    };
    let bad_tag = match cmd[0] {
        0x09..=0x0b => tags(2),
        0x63..=0x65 => tags(4),
        0x14 | 0x15 => cmd.len() >= 7 && out(u32::from(u16_at(cmd, 5))),
        0x60 | 0x61 => cmd.len() >= 9 && out(u32_at(cmd, 5)),
        0x29 => cmd.len() >= 3 && out(u32::from(u16_at(cmd, 1))),
        0x62 => cmd.len() >= 5 && out(u32_at(cmd, 1)),
        _ => false,
    };
    if bad_tag {
        return false;
    }
    match cmd {
        [0x06 | 0x07, ..] => false,
        [0x13, _, group, ..] => *group < 18,
        [0x56, rest @ ..] => {
            rest.len() == 9
                && rest[0] < 2
                && u32_at(rest, 1) < 7
                && matches!(u32_at(rest, 5), 1 | 2 | 4 | 8 | 16)
        }
        _ => true,
    }
}

/// Whether `process_commands` has a handler for `id` (its lookup); a turn
/// stops at an id without one.
fn has_handler(id: u8) -> bool {
    matches!(id, 0x05..=0x69)
        && !matches!(id, 0x16 | 0x17 | 0x24 | 0x38..=0x54 | 0x59 | 0x5b | 0x5e | 0x67..=0x69)
}

impl LiveGame {
    /// `step_network`'s work: the leaves (`apply_pending_player_leaves`, storm ids ascending),
    /// the turns (storm ids 7 down to 0), `game_frame_count += 1`, the sync record.
    pub(super) fn network_step(&mut self, leaves: &[Leave], turns: &[Turn<'_>]) {
        for i in 0..12 {
            // A later leave of one slot overwrites an earlier one, as the pending reason does.
            let Some(leave) = leaves
                .iter()
                .rev()
                .find(|l| net_index(l.slot) == Some(i) && l.reason != 0)
            else {
                continue;
            };
            let d = self
                .game
                .live_departure(&mut self.driver.net, leave.slot, leave.reason);
            if let Some(cmd) = d.record {
                self.recorder.add(self.game.frame, leave.slot, &cmd);
            }
        }
        let stamp = self.driver.turn_count as u16;
        self.game.processing_commands = true;
        for storm in (0..8u8).rev() {
            let Some(turn) = turns.iter().find(|t| t.slot == storm) else {
                continue;
            };
            let (Some(unique), Some(user)) = (
                self.game.net_unique_player(storm),
                self.game.net_game_player(storm),
            ) else {
                self.game
                    .mark_inexact(Inexact::Unsupported("a turn from a storm id no slot has"));
                continue;
            };
            self.run_turn(storm, unique, user, turn.commands, stamp);
        }
        self.game.processing_commands = false;
        self.driver.turn_count = self.driver.turn_count.wrapping_add(1);
        self.driver.sync.record(&self.game);
    }

    /// One slot's turn: ShieldBattery's filter, then `process_commands`.
    pub(super) fn run_turn(&mut self, storm: u8, unique: u8, user: u8, turn: &[u8], stamp: u16) {
        let units = self.game.limits().units as usize;
        if sb_commands(turn).all(|c| sb_keeps(c, units)) {
            // Nothing dropped: the game walks the turn as sent, unparsed tail and all.
            let mut b = turn;
            while let Some(&id) = b.first() {
                let len = has_handler(id)
                    .then(|| command_length(id, b.get(1).copied()))
                    .flatten();
                let Some(cmd) = len.and_then(|l| b.get(..l)) else {
                    break;
                };
                self.run_command(storm, unique, user, cmd, stamp);
                b = &b[cmd.len()..];
            }
        } else {
            // Something dropped: the commands kept, up to the last ShieldBattery parsed.
            for cmd in sb_commands(turn).filter(|c| sb_keeps(c, units)) {
                if !has_handler(cmd[0]) {
                    break;
                }
                self.run_command(storm, unique, user, cmd, stamp);
            }
        }
    }

    /// One command's handler (`process_commands`, live side), then its replay record.
    fn run_command(&mut self, storm: u8, unique: u8, user: u8, cmd: &[u8], stamp: u16) {
        self.game.command_user = user;
        self.game.unique_command_user = unique;
        match cmd[0] {
            // Keep-alive, sync (checked between clients), restart and game speed (ignored in
            // multiplayer), latency, replay speed and seek (replay only), chat, minimap ping,
            // save and load, and Leave Game, which a live game ignores (a departure comes from
            // Storm) though it is recorded. Cheats need a template with cheats on, which a
            // melee game does not have.
            0x05 | 0x06 | 0x07 | 0x08 | 0x0f | 0x12 | 0x37 | 0x55 | 0x56 | 0x57 | 0x58 | 0x5c
            | 0x5d => {}
            // Turn rate and dynamic turn rate change the turn timer (`recompute_turn_durations`),
            // which is not built; ShieldBattery strips both.
            0x5f | 0x66 => self
                .game
                .mark_inexact(Inexact::Unsupported("a turn rate change")),
            0x10 => self.pause(unique),
            0x11 => {
                // `recv_resume_game`: anyone may resume.
                if self.paused() {
                    self.game.held.is_paused = 0;
                }
            }
            0x09..=0x0b | 0x63..=0x65 => {
                let g = &mut self.game;
                let mut tags = [0u32; 13];
                let n = select_tags(cmd, &mut tags).min(13);
                match cmd[0] {
                    0x09 | 0x63 => g.command_select(unique, &tags[..n], stamp),
                    0x0a | 0x64 => g.command_select_add(unique, &tags[..n], stamp),
                    _ => g.command_select_remove(unique, &tags[..n], stamp),
                }
            }
            0x0d => {
                let g = &mut self.game;
                let mask = crate::command::decode::u16_at(cmd, 1);
                if (0..8u8)
                    .rev()
                    .filter(|t| mask & (1 << t) != 0)
                    .all(|t| g.can_change_shared_vision(user, t))
                {
                    g.command_shared_vision(user, mask);
                }
            }
            _ => {
                let command = decode_command(cmd);
                self.game.execute_command_as(unique, user, &command, stamp);
            }
        }
        self.recorder.add(self.game.frame, storm, cmd);
    }

    /// `recv_pause_game`: refused while paused or when the player may not pause
    /// (`player_can_pause_game`: a human with a pause left); else the game pauses
    /// and the player's pauses left drop by one.
    fn pause(&mut self, unique: u8) {
        let u = usize::from(unique);
        let h = &mut self.game.held;
        let may =
            u < 8 && self.game.players.kinds[u] == player_kind::HUMAN && h.pauses_remaining[u] > 0;
        if h.is_paused & 0xff != 0 || !may {
            return;
        }
        h.is_paused = 1;
        h.pauses_remaining[u] -= 1;
    }
}

impl crate::game::Game {
    /// `can_change_shared_vision_between_players` in a live game: never from a
    /// slot of type 9, always to one, otherwise only where the template allows alliances (and,
    /// for Battle.net's matchmaker, never in a matchmade game; ShieldBattery has none).
    pub(crate) fn can_change_shared_vision(&self, from: u8, to: u8) -> bool {
        let kind = |p: u8| self.players.kinds.get(usize::from(p)).copied().unwrap_or(0);
        if kind(from) == 9 {
            return false;
        }
        kind(to) == 9 || self.alliances_allowed
    }
}
