//! A shared control game's start (`live-vs-replay.md` 2.2 B4, B5): one base per team at its
//! main player's start location, and supply maxima for the main players only.

use crate::game::{Game, Inexact};
use crate::placement::overlord_position;
use crate::players::PLAYERS;
use crate::setup::{player_kind, race, starting_units};
use broodling_rules::UnitId;

/// `get_team_game_players_per_team`: the lobby slots of each team, by the
/// template's team count. Any other count is illegal, 0.
pub(crate) const fn players_per_team(teams: u8) -> usize {
    match teams {
        2 => 4,
        3 => 3,
        4 => 2,
        _ => 0,
    }
}

/// ShieldBattery's `team_game_max_supplies` (`game_thread.rs`), which overwrites what
/// `count_team_race_slots` computed before the team table was restored: each main player gets
/// 400 per lobby slot of its team holding the race, at least 400; everyone else 0. The third
/// team of a three-team game has two slots, and its first counts again for the missing one.
pub(crate) fn supply_max(
    teams: u8,
    main_players: [u8; 4],
    starting_races: [u8; PLAYERS],
) -> [[i32; PLAYERS]; 3] {
    let per_team = players_per_team(teams);
    let mut max = [[0; PLAYERS]; 3];
    for (team, &main) in main_players.iter().enumerate() {
        if main == 0xff || per_team == 0 {
            continue;
        }
        let first = team * per_team;
        let races =
            (first..first + per_team).map(|i| starting_races[if i < 8 { i } else { first }]);
        for (r, row) in max.iter_mut().enumerate() {
            let count = races.clone().filter(|&x| usize::from(x) == r).count() as i32;
            if let Some(m) = row.get_mut(usize::from(main)) {
                *m = count.max(1) * 400;
            }
        }
    }
    max
}

impl Game {
    /// `create_team_game_starting_units`: teams ascending, each with a human
    /// (or a computer) gets, at its main player's start location, the main building of its
    /// first lobby slot's race (with an Overlord for Zerg) and four workers whose races cycle
    /// over the team's lobby slots. The template's starting units decide as in a melee start:
    /// workers only leave out the building and the Overlord, map default leaves out everything.
    pub(super) fn create_shared_control_starting_units(&mut self, teams: u8, mode: u8) {
        let per_team = players_per_team(teams);
        if per_team == 0 {
            self.mark_inexact(Inexact::Unsupported("an illegal team count"));
            return;
        }
        let races = self.shared_control.starting_races;
        for team in 1..=teams {
            if !self.force_has(team, player_kind::HUMAN)
                && !self.force_has(team, player_kind::COMPUTER)
            {
                continue;
            }
            let player = self.shared_control.main_players[usize::from(team - 1)];
            if player >= 8 {
                self.mark_inexact(Inexact::Unsupported(
                    "a shared control team with no main player",
                ));
                continue;
            }
            let first = per_team * usize::from(team - 1);
            let main_race = races[first];
            if mode == starting_units::WORKERS_AND_CENTER {
                self.create_starting_main_building(player, main_race);
                if main_race == race::ZERG {
                    self.create_starting_overlord(player);
                }
            }
            if !matches!(
                mode,
                starting_units::WORKERS | starting_units::WORKERS_AND_CENTER
            ) {
                continue;
            }
            let start = self.start_location(player);
            for i in 0..4 {
                let slot = i % per_team + first;
                // Past index 8 (the third team of three) the team's second slot is read.
                let r = if slot < 8 {
                    races[slot]
                } else {
                    races[first + 1]
                };
                let worker = match r {
                    race::ZERG => UnitId(0x29),
                    race::TERRAN => UnitId(0x07),
                    race::PROTOSS => UnitId(0x40),
                    _ => {
                        // The game creates unit 0xE4, which has no row in units.dat.
                        self.mark_inexact(Inexact::Unsupported(
                            "a shared control start worker of no race",
                        ));
                        continue;
                    }
                };
                if let Some(u) = self.create_unit(worker, start.x, start.y, player) {
                    self.finish_unit(u);
                }
            }
        }
    }

    /// `team_has_human_player` and `lobby_force_has_computer_slot`: a slot of
    /// force `force` has the slot type `kind`.
    fn force_has(&self, force: u8, kind: u8) -> bool {
        (0..8).any(|p| self.players.forces[p] == force && self.players.kinds[p] == kind)
    }

    /// `create_starting_overlord`.
    pub(super) fn create_starting_overlord(&mut self, player: u8) {
        let start = self.start_location(player);
        let (mw, mh) = self.map_size_i32();
        let pos = overlord_position(start, mw, mh);
        if let Some(u) = self.create_unit(UnitId(0x2a), pos.x, pos.y, player) {
            self.finish_unit(u);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::supply_max;

    const Z: u8 = 0;
    const T: u8 = 1;
    const P: u8 = 2;

    #[test]
    fn supply_goes_to_main_players_by_their_team_races() {
        // sbteam-zero's init: lobby races T P P T | Z T P Z, main players 0 and 3.
        let races = [T, P, P, T, Z, T, P, Z, 0, 0, 0, 0];
        let max = supply_max(2, [0, 3, 0xff, 0xff], races);
        assert_eq!(max[0][..4], [400, 0, 0, 800]);
        assert_eq!(max[1][..4], [800, 0, 0, 400]);
        assert_eq!(max[2][..4], [800, 0, 0, 400]);
        assert!(max.iter().all(|row| row[4..].iter().all(|&m| m == 0)));
    }

    #[test]
    fn the_third_of_three_teams_counts_its_first_slot_twice() {
        let mut races = [7; 12];
        races[6..8].copy_from_slice(&[P, Z]);
        let max = supply_max(3, [0, 3, 6, 0xff], races);
        assert_eq!(max[usize::from(P)][6], 800);
        assert_eq!(max[usize::from(Z)][6], 400);
    }
}
