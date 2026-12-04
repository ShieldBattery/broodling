//! `initialize_game_victory_triggers` for a game that does not use the map's
//! settings (`game-start.md` 2.2): the victory file, and a Capture the Flag game's beacons.

use crate::game::{Game, Inexact};
use crate::setup::{GameTemplate, player_kind, victory};
use crate::triggers::program::{self, Program};
use broodling_rules::UnitId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

pub(super) const MELEE_TRG: &str = "melee.trg";
/// The Zerg flag beacon; the Terran and Protoss ones follow it by race.
const FLAG_BEACON: u16 = 0xc5;
/// The beacon's search radius around the start location, in tiles.
const BEACON_RADIUS: u32 = 0x40;

/// The records a game that does not use the map's settings distributes: its victory file's, or
/// Melee.trg's where it loads none (its lists are then empty, so none is referred to).
pub(crate) fn victory_program(t: &GameTemplate) -> Program {
    match victory_file(t.victory_condition, t.sub_type_value) {
        Ok(Some(name)) if name != MELEE_TRG => {
            program::trg_program(broodling_rules::trg::file(name).expect("a baked file"))
        }
        _ => program::melee_program(),
    }
}

/// The victory file the game loads: Melee.trg for Melee and One on One, one of four Greed and
/// four Slaughter files by the template's u32 at +4, Sudden Death's and Capture the Flag's, none
/// for map default, High Score and a value above 7. `Err` for Greed or Slaughter with another
/// value, where the game loads nothing and its caller's use of the failure is unread.
pub(super) fn victory_file(v: u8, value: u32) -> Result<Option<&'static str>, ()> {
    Ok(Some(match (v, value) {
        (victory::MELEE | victory::ONE_ON_ONE, _) => MELEE_TRG,
        (victory::RESOURCES, 2500) => "greed2500.trg",
        (victory::RESOURCES, 5000) => "greed5000.trg",
        (victory::RESOURCES, 7500) => "greed7500.trg",
        (victory::RESOURCES, 10000) => "greed10000.trg",
        (victory::SLAUGHTER, 15) => "slaughter15.trg",
        (victory::SLAUGHTER, 30) => "slaughter30.trg",
        (victory::SLAUGHTER, 45) => "slaughter45.trg",
        (victory::SLAUGHTER, 60) => "slaughter60.trg",
        (victory::SUDDEN_DEATH, _) => "suddendeath.trg",
        (victory::CAPTURE_THE_FLAG, _) => "ctf.trg",
        (victory::RESOURCES | victory::SLAUGHTER, _) => return Err(()),
        _ => return Ok(None),
    }))
}

impl Game {
    /// The victory step of the start: a Capture the Flag game's beacons, then the file.
    pub(super) fn initialize_game_victory_triggers(&mut self, t: &GameTemplate) {
        let Ok(Some(file)) = victory_file(t.victory_condition, t.sub_type_value) else {
            return self.initialize_trigger_runtime();
        };
        if t.victory_condition == victory::CAPTURE_THE_FLAG {
            self.create_capture_the_flag_beacons();
        }
        if file == MELEE_TRG {
            self.initialize_melee_triggers();
        } else {
            self.initialize_victory_triggers(file);
        }
    }

    /// The beacons: players 7 down to 0 whose slot is human or computer, each
    /// beacon made and completed before the next player's search, so an earlier one can block a
    /// later one. A shared control game gives one to each team's representative player; the
    /// engine does not, and marks the run inexact instead.
    fn create_capture_the_flag_beacons(&mut self) {
        if self.play.shared_control() {
            return self.mark_inexact(Inexact::Unsupported(
                "capture the flag beacons in a shared control game",
            ));
        }
        for p in (0..8u8).rev() {
            if matches!(
                self.players.kinds[usize::from(p)],
                player_kind::HUMAN | player_kind::COMPUTER
            ) {
                self.create_capture_the_flag_beacon(p);
            }
        }
    }

    /// `create_capture_the_flag_beacon_for_player`: beacon 0xC5 plus the player's
    /// race, placed by the computer's building search around the player's start location from the
    /// first worker of its unit list, made with `create_unit` and completed where it stands. No
    /// worker or no place: no beacon.
    fn create_capture_the_flag_beacon(&mut self, p: u8) {
        let ty = UnitId(FLAG_BEACON + u16::from(self.players.races[usize::from(p)]));
        let Some(worker) = self.units.player_units(p).find(|&u| {
            units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()] & special_ability::WORKER
                != 0
        }) else {
            return;
        };
        let start = self.start_locations[usize::from(p)];
        let Some(at) = self.ai_place_building_near(worker, ty, start, false, BEACON_RADIUS) else {
            return;
        };
        if let Some(beacon) = self.create_unit(ty, at.x, at.y, p) {
            self.complete_unit_without_placement(beacon);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::victory_file;

    /// Every file `victory_file` names, over every victory condition and the values that
    /// select one, is baked.
    #[test]
    fn every_victory_file_is_baked() {
        let values = [0, 1, 15, 30, 45, 60, 2500, 5000, 7500, 10000, u32::MAX];
        let mut names = std::collections::BTreeSet::new();
        for v in 0..=u8::MAX {
            for value in values {
                if let Ok(Some(name)) = victory_file(v, value) {
                    assert!(broodling_rules::trg::file(name).is_some(), "{name}");
                    names.insert(name);
                }
            }
        }
        assert_eq!(names.len(), 11, "{names:?}");
    }
}
