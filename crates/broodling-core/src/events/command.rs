//! Commands in the event stream: each [`Command`] as a kind and the fields it has, with unit
//! tags resolved to log ids.

use super::{Event, EventLog, NO_UNIT};
use crate::command::{Command, HotkeyAction};
use crate::game::Game;
use crate::list::Slot;
use crate::ruleset::LogicFix;
use crate::unit_pool::UnitTag;

/// A command's kind: one per [`Command`] variant, the hotkey actions apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandKind {
    Select,
    SelectAdd,
    SelectRemove,
    Build,
    SharedVision,
    Alliance,
    GameSpeed,
    Cheat,
    HotkeyAssign,
    HotkeyRecall,
    HotkeyAdd,
    HotkeyOther,
    RightClick,
    TargetedOrder,
    CancelConstruction,
    CancelMorph,
    Stop,
    CarrierStop,
    ReaverStop,
    OrderNothing,
    ReturnCargo,
    Train,
    CancelTrain,
    Cloak,
    Decloak,
    UnitMorph,
    Unsiege,
    Siege,
    TrainFighter,
    UnloadAll,
    Unload,
    MergeArchon,
    HoldPosition,
    Burrow,
    Unburrow,
    CancelNuke,
    LiftOff,
    Research,
    CancelResearch,
    Upgrade,
    CancelUpgrade,
    CancelAddon,
    BuildingMorph,
    Stim,
    LeaveGame,
    MergeDarkArchon,
    /// A command with no effect on the game (keep alive, chat, ping, ...): its id is the value.
    NoEffect,
}

impl CommandKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::SelectAdd => "select add",
            Self::SelectRemove => "select remove",
            Self::Build => "build",
            Self::SharedVision => "shared vision",
            Self::Alliance => "alliance",
            Self::GameSpeed => "game speed",
            Self::Cheat => "cheat",
            Self::HotkeyAssign => "hotkey assign",
            Self::HotkeyRecall => "hotkey recall",
            Self::HotkeyAdd => "hotkey add",
            Self::HotkeyOther => "hotkey other",
            Self::RightClick => "right click",
            Self::TargetedOrder => "targeted order",
            Self::CancelConstruction => "cancel construction",
            Self::CancelMorph => "cancel morph",
            Self::Stop => "stop",
            Self::CarrierStop => "carrier stop",
            Self::ReaverStop => "reaver stop",
            Self::OrderNothing => "order nothing",
            Self::ReturnCargo => "return cargo",
            Self::Train => "train",
            Self::CancelTrain => "cancel train",
            Self::Cloak => "cloak",
            Self::Decloak => "decloak",
            Self::UnitMorph => "unit morph",
            Self::Unsiege => "unsiege",
            Self::Siege => "siege",
            Self::TrainFighter => "train fighter",
            Self::UnloadAll => "unload all",
            Self::Unload => "unload",
            Self::MergeArchon => "merge archon",
            Self::HoldPosition => "hold position",
            Self::Burrow => "burrow",
            Self::Unburrow => "unburrow",
            Self::CancelNuke => "cancel nuke",
            Self::LiftOff => "lift off",
            Self::Research => "research",
            Self::CancelResearch => "cancel research",
            Self::Upgrade => "upgrade",
            Self::CancelUpgrade => "cancel upgrade",
            Self::CancelAddon => "cancel addon",
            Self::BuildingMorph => "building morph",
            Self::Stim => "stim",
            Self::LeaveGame => "leave game",
            Self::MergeDarkArchon => "merge dark archon",
            Self::NoEffect => "no effect",
        }
    }

    /// Whether the command's units are the selection it leaves rather than the one it ran with.
    const fn selects(self) -> bool {
        matches!(
            self,
            Self::Select
                | Self::SelectAdd
                | Self::SelectRemove
                | Self::HotkeyAssign
                | Self::HotkeyRecall
                | Self::HotkeyAdd
        )
    }

    /// Whether the command acts on no units.
    const fn unitless(self) -> bool {
        matches!(
            self,
            Self::SharedVision
                | Self::Alliance
                | Self::GameSpeed
                | Self::Cheat
                | Self::HotkeyOther
                | Self::LeaveGame
                | Self::NoEffect
        )
    }
}

/// A command as it ran: the player it ran as, its kind and whichever fields it has. `x` and `y`
/// are a pixel position, or a tile for Build; `target` is a unit (the passenger for Unload).
/// `value` holds a tech, an upgrade, a hotkey group, a queue slot, a mask, a speed, cheat flags or
/// a reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandEvent {
    pub player: u8,
    pub kind: CommandKind,
    pub pos: Option<(i16, i16)>,
    pub target: u32,
    pub unit_type: Option<u16>,
    pub order: Option<u8>,
    pub queued: Option<bool>,
    pub value: Option<u32>,
}

impl CommandEvent {
    const fn of(player: u8, kind: CommandKind) -> Self {
        Self {
            player,
            kind,
            pos: None,
            target: NO_UNIT,
            unit_type: None,
            order: None,
            queued: None,
            value: None,
        }
    }
}

impl Game {
    /// The log id a command's tag names now, if any.
    fn tag_id(&self, log: &EventLog, tag: UnitTag) -> u32 {
        self.units.pool.lookup(tag).map_or(NO_UNIT, |s| log.id(s))
    }

    /// The event for `command` run as `player`.
    fn command_event(&self, log: &EventLog, player: u8, command: &Command) -> CommandEvent {
        use CommandKind as K;
        let at = |p: crate::command::Point| Some((p.x, p.y));
        let of = |kind| CommandEvent::of(player, kind);
        let with_queued = |kind, q: bool| CommandEvent {
            queued: Some(q),
            ..of(kind)
        };
        let with_value = |kind, v: u32| CommandEvent {
            value: Some(v),
            ..of(kind)
        };
        let with_type = |kind, t: u16| CommandEvent {
            unit_type: Some(t),
            ..of(kind)
        };
        match command {
            Command::Select { tags } => with_value(K::Select, tags.len() as u32),
            Command::SelectAdd { tags } => with_value(K::SelectAdd, tags.len() as u32),
            Command::SelectRemove { tags } => with_value(K::SelectRemove, tags.len() as u32),
            Command::Build {
                order,
                tile,
                unit_type,
            } => CommandEvent {
                pos: at(*tile),
                unit_type: Some(unit_type.0),
                order: Some(order.0),
                ..of(K::Build)
            },
            Command::SharedVision { mask } => with_value(K::SharedVision, u32::from(*mask)),
            Command::Alliance { values } => with_value(K::Alliance, *values),
            Command::GameSpeed { speed } => with_value(K::GameSpeed, u32::from(*speed)),
            Command::Cheat { flags } => with_value(K::Cheat, *flags),
            Command::Hotkey { action, group } => {
                let kind = match action {
                    HotkeyAction::Assign => K::HotkeyAssign,
                    HotkeyAction::Recall => K::HotkeyRecall,
                    HotkeyAction::Add => K::HotkeyAdd,
                    HotkeyAction::Other(_) => K::HotkeyOther,
                };
                with_value(kind, u32::from(*group))
            }
            Command::RightClick {
                pos,
                target,
                fow_type,
                queued,
            } => CommandEvent {
                pos: at(*pos),
                target: self.tag_id(log, *target),
                unit_type: (fow_type.0 != 0xe4).then_some(fow_type.0),
                queued: Some(*queued),
                ..of(K::RightClick)
            },
            Command::TargetedOrder {
                pos,
                target,
                fow_type,
                order,
                queued,
            } => CommandEvent {
                pos: at(*pos),
                target: self.tag_id(log, *target),
                unit_type: (fow_type.0 != 0xe4).then_some(fow_type.0),
                order: Some(order.0),
                queued: Some(*queued),
                ..of(K::TargetedOrder)
            },
            Command::CancelConstruction => of(K::CancelConstruction),
            Command::CancelMorph => of(K::CancelMorph),
            Command::Stop { queued } => with_queued(K::Stop, *queued),
            Command::CarrierStop => of(K::CarrierStop),
            Command::ReaverStop => of(K::ReaverStop),
            Command::OrderNothing => of(K::OrderNothing),
            Command::ReturnCargo { queued } => with_queued(K::ReturnCargo, *queued),
            Command::Train { unit_type } => with_type(K::Train, unit_type.0),
            Command::CancelTrain { slot } => with_value(K::CancelTrain, u32::from(*slot)),
            Command::Cloak { queued } => with_queued(K::Cloak, *queued),
            Command::Decloak { queued } => with_queued(K::Decloak, *queued),
            Command::UnitMorph { unit_type } => with_type(K::UnitMorph, unit_type.0),
            Command::Unsiege { queued } => with_queued(K::Unsiege, *queued),
            Command::Siege { queued } => with_queued(K::Siege, *queued),
            Command::TrainFighter => of(K::TrainFighter),
            Command::UnloadAll { queued } => with_queued(K::UnloadAll, *queued),
            Command::Unload { passenger } => CommandEvent {
                target: self.tag_id(log, *passenger),
                ..of(K::Unload)
            },
            Command::MergeArchon => of(K::MergeArchon),
            Command::HoldPosition { queued } => with_queued(K::HoldPosition, *queued),
            Command::Burrow { queued } => with_queued(K::Burrow, *queued),
            Command::Unburrow { queued } => with_queued(K::Unburrow, *queued),
            Command::CancelNuke => of(K::CancelNuke),
            Command::LiftOff { pos } => CommandEvent {
                pos: at(*pos),
                ..of(K::LiftOff)
            },
            Command::Research { tech } => with_value(K::Research, u32::from(tech.0)),
            Command::CancelResearch => of(K::CancelResearch),
            Command::Upgrade { upgrade } => with_value(K::Upgrade, u32::from(upgrade.0)),
            Command::CancelUpgrade => of(K::CancelUpgrade),
            Command::CancelAddon => of(K::CancelAddon),
            Command::BuildingMorph { unit_type } => with_type(K::BuildingMorph, unit_type.0),
            Command::Stim => of(K::Stim),
            Command::LeaveGame { reason } => with_value(K::LeaveGame, u32::from(*reason)),
            Command::MergeDarkArchon => of(K::MergeDarkArchon),
            Command::NoEffect { id } => with_value(K::NoEffect, u32::from(*id)),
            // Not a command of the stream, and not reported as one (`event_command`).
            Command::StaleBatch => of(K::NoEffect),
        }
    }

    /// The command's event, before it runs (`after` false), and its units: the selection it
    /// runs with, or for a selection or hotkey command the one it leaves (`after` true).
    pub(crate) fn event_command(&mut self, slot: u8, player: u8, command: &Command, after: bool) {
        if self.events.is_none() || matches!(command, Command::StaleBatch) {
            return;
        }
        self.log_command(slot, player, command, after);
    }

    #[cold]
    #[inline(never)]
    fn log_command(&mut self, slot: u8, player: u8, command: &Command, after: bool) {
        let Some(log) = self.events.as_deref() else {
            return;
        };
        let event = self.command_event(log, player, command);
        let mut units = [NO_UNIT; crate::select::SELECTION_SIZE];
        let mut n = 0;
        let kind = event.kind;
        if !kind.unitless() && kind.selects() == after {
            let p = usize::from(slot).min(self.selections.units.len() - 1);
            let owned_only = !after && self.logic_fix(LogicFix::CommandsReachOnlyOwnedUnits);
            for &u in &self.selections.units[p] {
                if u.is_none() {
                    break;
                }
                // The units `selection_of` would drop, without dropping them, and those
                // `command_selection` passes over.
                let r = &self.units[u];
                if r.flingy.sprite.is_none() || (r.order.0 == 0 && r.order_state == 1) {
                    continue;
                }
                if owned_only && r.player != player {
                    continue;
                }
                units[n] = log.id(u);
                n += 1;
            }
        }
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        if !after {
            log.push(frame, Event::Command(event));
        }
        for &unit in &units[..n] {
            if unit != NO_UNIT {
                log.push(frame, Event::CommandUnit { unit });
            }
        }
    }

    /// The log id of `slot`'s unit, [`NO_UNIT`] without a log or for a subunit.
    pub(crate) fn event_id(&self, slot: Slot) -> u32 {
        self.events.as_deref().map_or(NO_UNIT, |log| log.id(slot))
    }
}
