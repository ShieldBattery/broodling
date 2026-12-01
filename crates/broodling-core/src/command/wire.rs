//! Each command's wire id, for reports.

use super::Command;

impl Command {
    /// The legacy wire id of the command (`commands.md` 2); `NoEffect` keeps its own.
    pub fn wire_id(&self) -> u8 {
        match self {
            Self::Select { .. } => 0x09,
            Self::SelectAdd { .. } => 0x0a,
            Self::SelectRemove { .. } => 0x0b,
            Self::Build { .. } => 0x0c,
            Self::SharedVision { .. } => 0x0d,
            Self::Alliance { .. } => 0x0e,
            Self::GameSpeed { .. } => 0x0f,
            Self::Cheat { .. } => 0x12,
            Self::Hotkey { .. } => 0x13,
            Self::RightClick { .. } => 0x14,
            Self::TargetedOrder { .. } => 0x15,
            Self::CancelConstruction => 0x18,
            Self::CancelMorph => 0x19,
            Self::Stop { .. } => 0x1a,
            Self::CarrierStop => 0x1b,
            Self::ReaverStop => 0x1c,
            Self::OrderNothing => 0x1d,
            Self::ReturnCargo { .. } => 0x1e,
            Self::Train { .. } => 0x1f,
            Self::CancelTrain { .. } => 0x20,
            Self::Cloak { .. } => 0x21,
            Self::Decloak { .. } => 0x22,
            Self::UnitMorph { .. } => 0x23,
            Self::Unsiege { .. } => 0x25,
            Self::Siege { .. } => 0x26,
            Self::TrainFighter => 0x27,
            Self::UnloadAll { .. } => 0x28,
            Self::Unload { .. } => 0x29,
            Self::MergeArchon => 0x2a,
            Self::HoldPosition { .. } => 0x2b,
            Self::Burrow { .. } => 0x2c,
            Self::Unburrow { .. } => 0x2d,
            Self::CancelNuke => 0x2e,
            Self::LiftOff { .. } => 0x2f,
            Self::Research { .. } => 0x30,
            Self::CancelResearch => 0x31,
            Self::Upgrade { .. } => 0x32,
            Self::CancelUpgrade => 0x33,
            Self::CancelAddon => 0x34,
            Self::BuildingMorph { .. } => 0x35,
            Self::Stim => 0x36,
            Self::LeaveGame { .. } => 0x57,
            Self::MergeDarkArchon => 0x5a,
            Self::NoEffect { id } => *id,
        }
    }

    /// The order a command carries, if it names one (Build, TargetedOrder).
    pub fn order(&self) -> Option<u8> {
        match self {
            Self::Build { order, .. } | Self::TargetedOrder { order, .. } => Some(order.0),
            _ => None,
        }
    }
}
