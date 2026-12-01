//! The score table (game +0x2CF4, 18 rows of 12 players) and the per-type kill and death counts
//! (+0x87B4, +0xB274), written when a unit completes, changes type or dies
//! (`unit-timers.md` 3.10). The triggers read them (Kill, Deaths, Score); nothing else in the
//! simulation does.
//!
//! Rows 0/1, 7/8 and 14/15 are the men, building and factory counters `Players` keeps as
//! [`crate::players::Counters`]; the other twelve live here.

use crate::players::{PLAYERS, group};
use broodling_rules::UnitId;
use broodling_rules::generated::units;

/// The score rows this module keeps, by their row in the game's table.
pub mod row {
    pub const MEN_PRODUCED: usize = 2;
    pub const MEN_LOST: usize = 3;
    pub const MEN_KILLED: usize = 4;
    pub const UNIT_SCORE: usize = 5;
    pub const KILL_SCORE: usize = 6;
    pub const BUILDINGS_CONSTRUCTED: usize = 9;
    pub const BUILDINGS_LOST: usize = 10;
    pub const BUILDINGS_RAZED: usize = 11;
    pub const BUILDING_SCORE: usize = 12;
    pub const RAZING_SCORE: usize = 13;
    pub const FACTORIES_LOST: usize = 16;
    pub const FACTORIES_RAZED: usize = 17;
}

/// Rows of the game's table.
pub const ROWS: usize = 18;
const TYPES: usize = units::COUNT;
const DRONE: usize = 0x29;

/// Score rows by game row; the counter rows stay 0 here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scores {
    pub rows: [[u32; PLAYERS]; ROWS],
    /// `[type][player]`: units of each type the player killed.
    pub kills: Box<[[u32; PLAYERS]]>,
    /// `[type][player]`: units of each type the player lost.
    pub deaths: Box<[[u32; PLAYERS]]>,
}

impl Default for Scores {
    fn default() -> Self {
        Self {
            rows: [[0; PLAYERS]; ROWS],
            kills: vec![[0; PLAYERS]; TYPES].into_boxed_slice(),
            deaths: vec![[0; PLAYERS]; TYPES].into_boxed_slice(),
        }
    }
}

/// Morphed men that are not counted as produced: Guardian, Devourer, Dark Archon, Archon,
/// Lurker.
const fn morphed_man(id: u16) -> bool {
    matches!(id, 0x2c | 0x3e | 0x3f | 0x44 | 0x67)
}

/// Morphed buildings that are not counted as constructed: Lair, Hive, Greater Spire, Spore and
/// Sunken Colony.
const fn morphed_building(id: u16) -> bool {
    matches!(id, 0x84 | 0x85 | 0x89 | 0x90 | 0x92)
}

impl Scores {
    fn add(&mut self, r: usize, p: usize, n: u32) {
        self.rows[r][p] = self.rows[r][p].wrapping_add(n);
    }

    /// The score half of `player_unit_counters_apply_a`, when its score argument
    /// is set and the player is not 11. The action-rate record it also makes is UI only.
    pub(crate) fn completed(&mut self, player: u8, unit: UnitId, count: i32) {
        if player == 11 {
            return;
        }
        let p = usize::from(player);
        let g = units::STAR_EDIT_GROUP_FLAGS[unit.index()];
        let n = count as u32;
        let worth = u32::from(units::BUILD_SCORE[unit.index()]).wrapping_mul(n);
        if g & group::MEN != 0 {
            if !morphed_man(unit.0) {
                self.add(row::MEN_PRODUCED, p, n);
            }
            self.add(row::UNIT_SCORE, p, worth);
        } else if g & group::BUILDING != 0 {
            if !morphed_building(unit.0) {
                self.add(row::BUILDINGS_CONSTRUCTED, p, n);
            }
            self.add(row::BUILDING_SCORE, p, worth);
        }
    }

    /// A Zerg building cancelled back to its Drone (`cancel_unit_construction`):
    /// one man produced and the Drone's build score come off, for any player, before the Drone
    /// that comes back is scored again as it completes.
    pub(crate) fn drone_returned(&mut self, player: u8) {
        let p = usize::from(player);
        let worth = u32::from(units::BUILD_SCORE[DRONE]);
        self.rows[row::UNIT_SCORE][p] = self.rows[row::UNIT_SCORE][p].wrapping_sub(worth);
        self.rows[row::MEN_PRODUCED][p] = self.rows[row::MEN_PRODUCED][p].wrapping_sub(1);
    }

    /// `record_unit_death_statistics(victim, credited)`, after the caller's
    /// hallucination and subunit checks: the victim's losses and deaths, then, if `credited` is
    /// another player below 8 still in the game, its kills.
    pub(crate) fn death(&mut self, owner: u8, unit: UnitId, credited: u8, credit: bool) {
        let o = usize::from(owner);
        let g = units::STAR_EDIT_GROUP_FLAGS[unit.index()];
        if g & group::MEN != 0 {
            self.add(row::MEN_LOST, o, 1);
        } else if g & group::BUILDING != 0 {
            self.add(row::BUILDINGS_LOST, o, 1);
        }
        if g & group::FACTORY != 0 {
            self.add(row::FACTORIES_LOST, o, 1);
        }
        let d = &mut self.deaths[unit.index()][o];
        *d = d.wrapping_add(1);
        if !credit {
            return;
        }
        let c = usize::from(credited);
        let worth = u32::from(units::DESTROY_SCORE[unit.index()]);
        // Larva and Zerg Egg count as men here, though they have no group flag.
        if g & group::MEN != 0 || matches!(unit.0, 0x23 | 0x24) {
            self.add(row::MEN_KILLED, c, 1);
            self.add(row::KILL_SCORE, c, worth);
        } else if g & group::BUILDING != 0 {
            self.add(row::BUILDINGS_RAZED, c, 1);
            self.add(row::RAZING_SCORE, c, worth);
        }
        if g & group::FACTORY != 0 {
            self.add(row::FACTORIES_RAZED, c, 1);
        }
        let k = &mut self.kills[unit.index()][c];
        *k = k.wrapping_add(1);
    }
}

impl crate::game::Game {
    /// `record_unit_death_statistics(victim, credited)`: nothing for a
    /// hallucination or a subunit type.
    pub(crate) fn record_unit_death(&mut self, victim: crate::list::Slot, credited: u8) {
        let u = &self.units[victim];
        if u.status_flags & crate::unit::status::HALLUCINATION != 0
            || crate::collision::is_subunit_type(u.unit_id)
        {
            return;
        }
        let (owner, id) = (u.player, u.unit_id);
        let credit = credited != owner && credited < 8 && !self.player_gone(credited.into());
        self.players.scores.death(owner, id, credited, credit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_completed_scv_scores_as_produced() {
        let mut s = Scores::default();
        s.completed(0, UnitId(7), 1);
        assert_eq!(s.rows[row::MEN_PRODUCED][0], 1);
        assert_eq!(s.rows[row::UNIT_SCORE][0], 50);
        s.completed(11, UnitId(7), 1);
        assert_eq!(s.rows[row::MEN_PRODUCED][11], 0, "player 11 keeps no score");
        // A Lair is a building, but not a constructed one.
        s.completed(1, UnitId(0x84), 1);
        assert_eq!(s.rows[row::BUILDINGS_CONSTRUCTED][1], 0);
        assert_eq!(
            s.rows[row::BUILDING_SCORE][1],
            u32::from(units::BUILD_SCORE[0x84])
        );
        s.completed(0, UnitId(7), -1);
        assert_eq!(s.rows[row::MEN_PRODUCED][0], 0);
    }

    #[test]
    fn a_cancelled_zerg_building_nets_out_its_returned_drone() {
        let mut s = Scores::default();
        s.completed(2, UnitId(0x29), 1);
        s.drone_returned(2);
        s.completed(2, UnitId(0x29), 1);
        assert_eq!(s.rows[row::MEN_PRODUCED][2], 1);
        assert_eq!(s.rows[row::UNIT_SCORE][2], 50);
    }

    #[test]
    fn a_kill_credits_the_killer() {
        let mut s = Scores::default();
        // A Marine of player 1 killed by player 0.
        s.death(1, UnitId(0), 0, true);
        assert_eq!(s.rows[row::MEN_LOST][1], 1);
        assert_eq!(s.deaths[0][1], 1);
        assert_eq!(s.rows[row::MEN_KILLED][0], 1);
        assert_eq!(
            s.rows[row::KILL_SCORE][0],
            u32::from(units::DESTROY_SCORE[0])
        );
        assert_eq!(s.kills[0][0], 1);
        // A Barracks (building and factory) lost with no credit.
        s.death(1, UnitId(0x6f), 1, false);
        assert_eq!(s.rows[row::BUILDINGS_LOST][1], 1);
        assert_eq!(s.rows[row::FACTORIES_LOST][1], 1);
        assert_eq!(s.kills[0x6f][1], 0);
    }
}
