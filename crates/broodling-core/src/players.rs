//! Per-player state set around map initialization (`map-init.md` 2.8) and the unit counters
//! (`unit-timers.md` 3.10).
//!
//! Only the tables something in the simulation reads are kept: resources, alliances, shared
//! vision, the availability, tech and upgrade tables, and the counters. The game stores the
//! original and Brood War halves of the tech and upgrade tables apart; here each is one table
//! indexed by the rules id.

use crate::scores::Scores;
use crate::setup::{PLAYER_SLOTS, PlayerSetup};
use broodling_rules::UnitId;
use broodling_rules::generated::{techdata, units, upgrades};

/// Players are indexed 0 to 11.
pub const PLAYERS: usize = PLAYER_SLOTS;
/// Unit types.
const TYPES: usize = units::COUNT;
/// Every player's supply maximum per race in melee, in half supply *(inferred: no writer
/// found)*.
pub const MELEE_SUPPLY_MAX: i32 = 400;

/// units.dat group flag bits (`star_edit_group_flags`).
pub mod group {
    pub const ZERG: u8 = 0x01;
    pub const TERRAN: u8 = 0x02;
    pub const PROTOSS: u8 = 0x04;
    pub const MEN: u8 = 0x08;
    pub const BUILDING: u8 = 0x10;
    pub const FACTORY: u8 = 0x20;
}

/// Per-player counters of units, by type and in total.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counters {
    /// Units of each type, `[type][player]`.
    pub by_type: Box<[[i32; PLAYERS]]>,
    /// Supply used by race (Zerg, Terran, Protoss), `[race][player]`, in half supply.
    pub supply: [[i32; PLAYERS]; 3],
    pub men: [i32; PLAYERS],
    pub buildings: [i32; PLAYERS],
    pub factories: [i32; PLAYERS],
}

impl Counters {
    fn new() -> Self {
        Self {
            by_type: vec![[0; PLAYERS]; TYPES].into_boxed_slice(),
            supply: [[0; PLAYERS]; 3],
            men: [0; PLAYERS],
            buildings: [0; PLAYERS],
            factories: [0; PLAYERS],
        }
    }
}

/// Everything per player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Players {
    /// Each slot's player type id (`setup::player_kind`).
    pub kinds: [u8; PLAYERS],
    pub races: [u8; PLAYERS],
    /// Each slot's force (player info +0x0A): its team, which in a shared control game shares
    /// one set of units.
    pub forces: [u8; PLAYERS],
    /// Each slot's Storm id (player info +4), 0xFF for none.
    pub storm_ids: [u8; PLAYERS],
    pub minerals: [u32; PLAYERS],
    pub gas: [u32; PLAYERS],
    pub cumulative_minerals: [u32; PLAYERS],
    pub cumulative_gas: [u32; PLAYERS],
    /// `alliances[a][b]`: 0 enemy, 1 allied, 2 allied for victory.
    pub alliances: [[u8; PLAYERS]; PLAYERS],
    /// Word p is the set of players that receive p's vision (vision.md 1.5).
    pub shared_vision: [u32; PLAYERS],
    /// `[player][type]`: 1 if the type may be built.
    pub unit_available: Box<[[u8; TYPES]; PLAYERS]>,
    pub tech_available: [[u8; techdata::COUNT]; PLAYERS],
    pub tech_researched: [[u8; techdata::COUNT]; PLAYERS],
    pub upgrade_max: [[u8; upgrades::COUNT]; PLAYERS],
    pub upgrade_level: [[u8; upgrades::COUNT]; PLAYERS],
    /// Bit t: tech t is being researched (game +0x10140, six bytes per player).
    pub researching: [u64; PLAYERS],
    /// Bit u: upgrade u is in progress (game +0x102F0, eight bytes per player).
    pub upgrading: [u64; PLAYERS],
    /// All units, incomplete included (`player_unit_counters_apply_b`).
    pub all: Counters,
    /// Completed units (`player_unit_counters_apply_a`); `supply` is supply provided.
    pub completed: Counters,
    /// The supply maximum by race, `[race][player]`, in half supply: 400 in melee, a shared
    /// control game's per main player (`live-vs-replay.md` B5).
    pub supply_max: [[i32; PLAYERS]; 3],
    /// The score rows and the per-type kills and deaths.
    pub scores: Scores,
    /// The cheat word (`cheat_flags`, `cheats.md`): one for the whole game, not per
    /// player, kept with the players' tables. Outside the game struct, so no dump holds it.
    pub cheat_flags: u32,
}

impl Players {
    /// Empty tables, every player inactive.
    pub fn new() -> Self {
        Self::from_setup(&[PlayerSetup::default(); PLAYERS], 0)
    }

    /// The state `init_game` leaves before the map (`map-init.md` 2.8) for these players, with
    /// `starting_minerals` from the game template (`GameTemplate::starting_minerals`).
    pub fn from_setup(players: &[PlayerSetup; PLAYERS], starting_minerals: u32) -> Self {
        let mut alliances = [[0; PLAYERS]; PLAYERS];
        for (i, row) in alliances.iter_mut().enumerate() {
            if i < 8 {
                row[i] = 1;
            }
            row[PLAYERS - 1] = 1;
        }
        alliances[PLAYERS - 1] = [1; PLAYERS];
        // The computers' alliance (`ally_computers`) and the rescuable/neutral rows (`start/ums`)
        // are written by the start, which knows the template.
        Self {
            kinds: players.map(|p| p.kind),
            races: players.map(|p| p.race),
            forces: players.map(|p| p.force),
            storm_ids: players.map(|p| p.storm_id),
            minerals: [starting_minerals; PLAYERS],
            gas: [0; PLAYERS],
            cumulative_minerals: [starting_minerals; PLAYERS],
            cumulative_gas: [0; PLAYERS],
            alliances,
            shared_vision: core::array::from_fn(|p| 1 << p),
            unit_available: Box::new([[1; TYPES]; PLAYERS]),
            tech_available: [[1; techdata::COUNT]; PLAYERS],
            tech_researched: [[0; techdata::COUNT]; PLAYERS],
            upgrade_max: [upgrades::MAX_LEVEL; PLAYERS],
            upgrade_level: [[0; upgrades::COUNT]; PLAYERS],
            researching: [0; PLAYERS],
            upgrading: [0; PLAYERS],
            all: Counters::new(),
            completed: Counters::new(),
            supply_max: [[MELEE_SUPPLY_MAX; PLAYERS]; 3],
            scores: Scores::default(),
            cheat_flags: 0,
        }
    }

    /// The first pass of `reset_trigger_alliance_matrix`, run only when
    /// `alliances_allowed`: every pair of distinct computers (type 1), players 0 to 11 against
    /// players 0 to 7, is allied for victory (2) both ways.
    pub fn ally_computers(&mut self) {
        let computer = |p: usize| self.kinds[p] == crate::setup::player_kind::COMPUTER;
        let pairs: [[bool; 8]; PLAYERS] = core::array::from_fn(|a| {
            core::array::from_fn(|b| a != b && computer(a) && computer(b))
        });
        for (a, row) in pairs.iter().enumerate() {
            for (b, &both) in row.iter().enumerate() {
                if both {
                    self.alliances[a][b] = 2;
                    self.alliances[b][a] = 2;
                }
            }
        }
    }

    /// The Top vs Bottom pass of `reset_trigger_alliance_matrix` (from (unnamed)):
    /// for every pair of players 0 to 10 whose types are both non-zero, the alliance is 2 if
    /// their forces are equal and 0 otherwise, and equal forces share vision. The diagonal of an
    /// active player becomes 2; row and column 11 keep 1. No draws.
    pub fn ally_forces(&mut self, players: &[PlayerSetup; PLAYERS]) {
        for i in 0..PLAYERS - 1 {
            for j in 0..PLAYERS - 1 {
                if players[i].kind == 0 || players[j].kind == 0 {
                    continue;
                }
                let same = players[i].force == players[j].force;
                self.alliances[i][j] = if same { 2 } else { 0 };
                if same {
                    self.shared_vision[i] |= 1 << j;
                }
            }
        }
    }

    /// The player's level of an upgrade; 0 for a player or upgrade out of range.
    pub fn upgrade_level(&self, player: u8, upgrade: u8) -> u8 {
        self.upgrade_level
            .get(usize::from(player))
            .and_then(|row| row.get(usize::from(upgrade)))
            .copied()
            .unwrap_or(0)
    }

    /// `player_unit_counters_apply_b` (`unit-timers.md` 3.10): the all-units counters of one
    /// unit, `count` being +1 or -1. The caller skips hallucinations and subunit types.
    /// `supply_required` is the type's, already adjusted for eggs and two-per-egg types.
    pub(crate) fn apply_all(&mut self, player: u8, unit: UnitId, supply_required: i32, count: i32) {
        let p = usize::from(player);
        let c = &mut self.all;
        let n = &mut c.by_type[unit.index()][p];
        *n = (*n + count).max(0);
        let g = units::STAR_EDIT_GROUP_FLAGS[unit.index()];
        if let Some(race) = race_of(g) {
            c.supply[race][p] += supply_required * count;
        }
        tally_groups(c, g, is_egg(unit), p, count);
    }

    /// `player_unit_counters_apply_a`: the completed counters and supply provided, and with
    /// `score` the score rows.
    pub(crate) fn apply_completed(&mut self, player: u8, unit: UnitId, count: i32, score: bool) {
        let p = usize::from(player);
        let c = &mut self.completed;
        let n = &mut c.by_type[unit.index()][p];
        *n = (*n + count).max(0);
        let g = units::STAR_EDIT_GROUP_FLAGS[unit.index()];
        if let Some(race) = race_of(g) {
            c.supply[race][p] += i32::from(units::SUPPLY_PROVIDED[unit.index()]) * count;
        }
        // No egg rule here (binary (unnamed); witnessed: player 11's eight egg doodads on Pole
        // Star leave its completed men at 0).
        tally_groups(c, g, false, p, count);
        if score {
            self.scores.completed(player, unit, count);
        }
    }
}

impl Default for Players {
    fn default() -> Self {
        Self::new()
    }
}

/// The race index (0 Zerg, 1 Terran, 2 Protoss) of a group flag byte.
const fn race_of(group_flags: u8) -> Option<usize> {
    if group_flags & group::ZERG != 0 {
        Some(0)
    } else if group_flags & group::TERRAN != 0 {
        Some(1)
    } else if group_flags & group::PROTOSS != 0 {
        Some(2)
    } else {
        None
    }
}

/// The men, building and factory totals by group flags; `egg` counts as men when it has neither
/// flag (the all-units counters only).
fn tally_groups(c: &mut Counters, g: u8, egg: bool, p: usize, count: i32) {
    if g & group::FACTORY != 0 {
        c.factories[p] += count;
    }
    if g & group::MEN != 0 {
        c.men[p] += count;
    } else if g & group::BUILDING != 0 {
        c.buildings[p] += count;
    } else if egg {
        c.men[p] += count;
    }
}

/// Zerg Egg, Cocoon, Lurker Egg.
pub(crate) const fn is_egg(unit: UnitId) -> bool {
    matches!(unit.0, 0x24 | 0x3b | 0x61)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::player_kind;

    #[test]
    fn melee_tables_start_as_the_spec_says() {
        let mut setup = [PlayerSetup::default(); PLAYERS];
        setup[0].kind = player_kind::HUMAN;
        let p = Players::from_setup(&setup, 50);
        assert_eq!(p.alliances[0][0], 1);
        assert_eq!(p.alliances[0][1], 0);
        assert_eq!(p.alliances[3][11], 1);
        assert_eq!(p.alliances[11][3], 1);
        assert_eq!(p.alliances[9][9], 0);
        assert_eq!(p.shared_vision[5], 1 << 5);
        assert_eq!(p.minerals[4], 50);
        assert_eq!(p.upgrade_max[2], upgrades::MAX_LEVEL);
    }

    #[test]
    fn top_vs_bottom_allies_and_shares_vision_by_force() {
        let mut setup = [PlayerSetup::default(); PLAYERS];
        for (i, force) in [(0, 1), (1, 0), (2, 0), (3, 1)] {
            setup[i] = PlayerSetup {
                kind: player_kind::HUMAN,
                race: 0,
                force,
                storm_id: 0,
            };
        }
        let mut p = Players::from_setup(&setup, 50);
        p.ally_forces(&setup);
        assert_eq!(p.alliances[0][3], 2);
        assert_eq!(p.alliances[3][0], 2);
        assert_eq!(
            p.alliances[0][0], 2,
            "an active player's diagonal becomes 2"
        );
        assert_eq!(p.alliances[0][1], 0);
        assert_eq!(p.alliances[4][4], 1, "inactive slots keep the melee value");
        assert_eq!(p.alliances[0][11], 1);
        assert_eq!(p.shared_vision[1], 0b110);
        assert_eq!(p.shared_vision[3], 0b1001);
        assert_eq!(p.shared_vision[4], 1 << 4);
    }

    #[test]
    fn counters_follow_race_and_group() {
        let mut p = Players::new();
        // SCV: Terran men, 2 half-supply.
        p.apply_all(0, UnitId(7), 2, 1);
        assert_eq!(p.all.supply[1][0], 2);
        assert_eq!(p.all.men[0], 1);
        p.apply_completed(0, UnitId(0x6a), 1, false);
        assert_eq!(p.completed.supply[1][0], 20);
        assert_eq!(p.completed.buildings[0], 1);
        p.apply_all(0, UnitId(7), 2, -1);
        p.apply_all(0, UnitId(7), 2, -1);
        assert_eq!(p.all.by_type[7][0], 0, "clamped at 0");
    }
}
