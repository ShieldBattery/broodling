//! Executing one command (`process_commands`, `commands.md` 1.1 and 4): the handler by id, with
//! `unique_command_user` the command's slot and `command_user` the game player it acts as (the
//! same slot, but its team's main player under ShieldBattery's dispatch of a shared-control game,
//! `live-vs-replay.md` A9 and B6). The selection and hotkey arrays are indexed by the first;
//! ownership, spending and everything else go by the second.

use super::{Command, HotkeyAction};
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::setup::Dispatch;
use crate::unit_pool::UnitTag;
use broodling_rules::OrderId;

/// A fixed buffer of raw tags: a command holds at most 12 that the game reads.
fn raw_tags(tags: &[UnitTag], out: &mut [u32; 13]) -> usize {
    let n = tags.len().min(out.len());
    for (o, t) in out.iter_mut().zip(tags) {
        *o = t.raw();
    }
    n
}

impl Game {
    /// The game player slot `slot`'s commands act as: the slot itself, or under ShieldBattery's
    /// dispatch of a shared-control game (Team Melee, Team Free For All, Team Capture the Flag)
    /// its force's main player (`process_replay_commands`, `command_game_player`;
    /// `live-vs-replay.md` B6).
    fn command_user_for(&mut self, slot: u8) -> u8 {
        let shared = matches!(self.play.game_type, 0x0b..=0x0d);
        if self.play.dispatch != Dispatch::ShieldBattery || !shared {
            return slot;
        }
        let force = self
            .players
            .forces
            .get(usize::from(slot))
            .copied()
            .unwrap_or(0);
        let main = (force.checked_sub(1))
            .and_then(|t| {
                self.shared_control
                    .main_players
                    .get(usize::from(t))
                    .copied()
            })
            .filter(|&m| m < 8);
        main.unwrap_or_else(|| {
            self.mark_inexact(Inexact::Unsupported(
                "a shared-control command with no main player",
            ));
            slot
        })
    }

    /// Run one command of slot `slot`. `stamp` is the selection history stamp of this frame.
    pub fn execute_command(&mut self, slot: u8, command: &Command, stamp: u16) {
        // ShieldBattery's `process_replay_commands` finds the sender among `players[0..8]` and
        // `players[12..16]` by Storm id (`unique_player_for_storm`); a replay restores its header's
        // twelve records into slots 0 to 11, so a sender whose record is past slot 7 (an observer)
        // matches none and its commands, a Leave Game's trigger timer write included, are dropped
        // (`live-vs-replay.md` 3.2).
        if self.play.dispatch == Dispatch::ShieldBattery && slot >= 8 {
            return;
        }
        if matches!(command, Command::StaleBatch) {
            self.mark_inexact(Inexact::Unsupported(
                "a held command batch past 512 bytes under stock playback",
            ));
            return;
        }
        let player = self.command_user_for(slot);
        self.execute_command_as(slot, player, command, stamp);
    }

    /// Run one command of slot `slot` acting as game player `player`: `unique_command_user` and
    /// `command_user`, which a live game takes from its net player tables.
    pub(crate) fn execute_command_as(
        &mut self,
        slot: u8,
        player: u8,
        command: &Command,
        stamp: u16,
    ) {
        self.event_command(slot, player, command, false);
        self.run_command(slot, player, command, stamp);
        self.event_command(slot, player, command, true);
    }

    fn run_command(&mut self, slot: u8, player: u8, command: &Command, stamp: u16) {
        self.command_user = player;
        self.unique_command_user = slot;
        let mut buf = [0u32; 13];
        match command {
            Command::Select { tags } => {
                // More than 12 tags: the handler refuses the command (the count test).
                let n = raw_tags(tags, &mut buf);
                let tags = if tags.len() > 12 {
                    &buf[..13]
                } else {
                    &buf[..n]
                };
                self.command_select(slot, tags, stamp);
            }
            Command::SelectAdd { tags } => {
                let n = raw_tags(tags, &mut buf);
                let tags = if tags.len() > 12 {
                    &buf[..13]
                } else {
                    &buf[..n]
                };
                self.command_select_add(slot, tags, stamp);
            }
            Command::SelectRemove { tags } => {
                let n = raw_tags(tags, &mut buf);
                let tags = if tags.len() > 12 {
                    &buf[..13]
                } else {
                    &buf[..n]
                };
                self.command_select_remove(slot, tags, stamp);
            }
            Command::Hotkey { action, group } => {
                let op = match *action {
                    HotkeyAction::Assign => 0,
                    HotkeyAction::Recall => 1,
                    HotkeyAction::Add => 2,
                    HotkeyAction::Other(o) => o,
                };
                self.command_hotkey(slot, op, *group, stamp);
            }
            Command::RightClick {
                pos,
                target,
                fow_type,
                queued,
            } => self.command_right_click(
                player,
                Point::new(pos.x, pos.y),
                target.raw(),
                fow_type.0,
                *queued,
            ),
            Command::TargetedOrder {
                pos,
                target,
                fow_type,
                order,
                queued,
            } => self.command_targeted_order(
                player,
                Point::new(pos.x, pos.y),
                target.raw(),
                fow_type.0,
                *order,
                *queued,
            ),
            Command::Train { unit_type } => self.command_train(player, *unit_type),
            Command::UnitMorph { unit_type } => self.command_unit_morph(player, *unit_type),
            Command::BuildingMorph { unit_type } => {
                self.command_building_morph(player, *unit_type);
            }
            Command::Build {
                order,
                tile,
                unit_type,
            } => self.command_build(player, *order, Point::new(tile.x, tile.y), *unit_type),
            Command::ReturnCargo { queued } => self.command_return_cargo(player, *queued),
            Command::Stop { queued } => self.command_stop(player, *queued),
            Command::HoldPosition { queued } => self.command_hold_position(player, *queued),
            Command::Siege { queued } => self.command_siege(player, true, *queued),
            Command::Unsiege { queued } => self.command_siege(player, false, *queued),
            Command::MergeArchon => self.command_merge_archon(player, false),
            Command::MergeDarkArchon => self.command_merge_archon(player, true),
            Command::Unload { passenger } => self.command_unload(player, passenger.raw()),
            Command::CancelMorph => self.command_cancel_morph(player),
            Command::CancelConstruction => self.command_cancel_construction(player),
            Command::CancelAddon => self.command_cancel_addon(player),
            Command::LiftOff { pos } => self.command_lift_off(player, Point::new(pos.x, pos.y)),
            Command::Research { tech } => self.command_research(player, tech.0),
            Command::Upgrade { upgrade } => self.command_upgrade(player, upgrade.0),
            Command::CancelResearch => self.command_cancel_research(player),
            Command::CancelUpgrade => self.command_cancel_upgrade(player),
            // Commands with no effect on a replay's simulation: keep-alives, chat, pings, speed
            // and the other ids the game reads and ignores. A speed reaches only the trigger
            // step's frame delay, which the setup supplies.
            Command::NoEffect { .. } | Command::GameSpeed { .. } | Command::StaleBatch => {}
            Command::Cheat { flags } => self.command_cheat(*flags),
            Command::CancelTrain { slot } => self.command_cancel_train(player, *slot),
            Command::LeaveGame { reason } => self.command_leave_game(player, u32::from(*reason)),
            Command::Burrow { queued } => self.command_burrow(player, *queued),
            Command::Unburrow { .. } => self.command_unburrow(player),
            Command::Stim => self.command_stim(player),
            Command::CancelNuke => self.command_cancel_nuke(),
            Command::Cloak { .. } => self.command_cloak(player),
            Command::Decloak { .. } => self.command_decloak(player),
            Command::UnloadAll { queued } => self.command_unload_all(player, *queued),
            Command::Alliance { values } => self.command_alliance(player, *values),
            Command::SharedVision { mask } => self.command_shared_vision(player, *mask),
            Command::TrainFighter => self.command_train_fighter(player),
            Command::CarrierStop => self.command_hangar_stop(player, OrderId(0x34)),
            Command::ReaverStop => self.command_hangar_stop(player, OrderId(0x07)),
            Command::OrderNothing => self.command_hangar_stop(player, OrderId(0x17)),
        }
    }
}
