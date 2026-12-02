//! Cheat codes (`docs/spec/cheats.md`): the one cheat word `recv_cheat` sets in a game whose
//! template allows cheats, played outside multiplayer (stock playback), and the helpers the
//! simulation's readers of it share. Each reader is at its own site, cited there.

use crate::game::{Game, Inexact};
use crate::setup::player_kind;
use broodling_rules::generated::upgrades;

/// The cheat word's bits the simulation reads.
pub mod bit {
    /// Black Sheep Wall: the map visible and explored, and no re-fogging.
    pub const BLACK_SHEEP_WALL: u32 = 0x1;
    /// Operation CWAL: build times step by 16, build gains 16 times, research and upgrades at
    /// once.
    pub const OPERATION_CWAL: u32 = 0x2;
    /// Power Overwhelming: attacks of a player that is not human do no damage.
    pub const POWER_OVERWHELMING: u32 = 0x4;
    /// Something for Nothing (once): a level of every upgrade.
    pub const SOMETHING_FOR_NOTHING: u32 = 0x8;
    /// Show Me the Money (once): 10000 minerals and gas.
    pub const SHOW_ME_THE_MONEY: u32 = 0x10;
    /// Game Over Man: the local player's defeat at each trigger run.
    pub const GAME_OVER_MAN: u32 = 0x40;
    /// There Is No Cow Level: the local player's victory at each trigger run.
    pub const NO_COW_LEVEL: u32 = 0x80;
    /// Staying Alive: the local player's victory or defeat undone at each trigger run.
    pub const STAYING_ALIVE: u32 = 0x100;
    /// The Gathering: spells cost no energy.
    pub const THE_GATHERING: u32 = 0x800;
    /// Medieval Man: every tech counts as researched.
    pub const MEDIEVAL_MAN: u32 = 0x1000;
    /// Modify the Phase Variance: unit requirements count one more of every type.
    pub const PHASE_VARIANCE: u32 = 0x2000;
    /// War Aint What It Used To Be: no re-fogging.
    pub const WAR_AINT: u32 = 0x4000;
    /// Food for Thought: supply up to the maximum, whatever is provided.
    pub const FOOD_FOR_THOUGHT: u32 = 0x20000;
    /// Whats Mine Is Mine (once): 500 minerals.
    pub const WHATS_MINE_IS_MINE: u32 = 0x40000;
    /// Breathe Deep (once): 500 gas.
    pub const BREATHE_DEEP: u32 = 0x80000;
}

/// The bits `apply_cheat_flags_and_grant_resources` acts on once and clears.
const ONE_SHOT: u32 = bit::SOMETHING_FOR_NOTHING
    | bit::SHOW_ME_THE_MONEY
    | bit::WHATS_MINE_IS_MINE
    | bit::BREATHE_DEEP;
/// The local player of stock playback (`live-vs-replay.md` 2.3), whose result the result cheats
/// write.
pub(crate) const LOCAL_PLAYER: usize = 0;

impl Game {
    /// Whether a bit of the cheat word is set.
    pub(crate) fn cheat(&self, b: u32) -> bool {
        self.players.cheat_flags & b != 0
    }

    /// Cheat (0x12, `recv_cheat` and `apply_cheat_flags_and_grant_resources`):
    ///in a game whose template allows cheats and outside multiplayer, the word
    /// replaces the old one, whoever sent it. A change of Black Sheep Wall clears the tiles'
    /// vision bits; then Show Me the Money, Whats Mine Is Mine, Breathe Deep and Something for
    /// Nothing grant to every human slot, in that order, and are cleared from the word.
    pub(crate) fn command_cheat(&mut self, flags: u32) {
        if !self.play.cheats || self.play.multiplayer {
            return;
        }
        let old = self.players.cheat_flags;
        self.players.cheat_flags = flags;
        if (flags ^ old) & bit::BLACK_SHEEP_WALL != 0 {
            self.clear_tile_vision_for_cheat();
        }
        let slots = self.players.kinds.len();
        let pl = &mut self.players;
        for (b, minerals, gas) in [
            (bit::SHOW_ME_THE_MONEY, 10_000, 10_000),
            (bit::WHATS_MINE_IS_MINE, 500, 0),
            (bit::BREATHE_DEEP, 0, 500),
        ] {
            if flags & b != 0 {
                for p in 0..slots {
                    if pl.kinds[p] == player_kind::HUMAN {
                        pl.minerals[p] = pl.minerals[p].wrapping_add(minerals);
                        pl.gas[p] = pl.gas[p].wrapping_add(gas);
                    }
                }
            }
        }
        if flags & bit::SOMETHING_FOR_NOTHING != 0 {
            for p in 0..slots {
                if self.players.kinds[p] == player_kind::HUMAN {
                    self.give_upgrade_levels(p as u8);
                }
            }
        }
        self.players.cheat_flags &= !ONE_SHOT;
    }

    /// Something for Nothing for one player: each upgrade below its upgrades.dat maximum gains
    /// a level (`player_set_upgrade_level`, so a Brood War upgrade only in a Brood War game),
    /// and its units are told (`player_gained_upgrade`). Upgrades 0 to 0x3B.
    fn give_upgrade_levels(&mut self, player: u8) {
        let p = usize::from(player);
        for j in 0..0x3c_u8 {
            let level = self.players.upgrade_level[p][usize::from(j)];
            if level >= upgrades::MAX_LEVEL[usize::from(j)] {
                continue;
            }
            if j < FIRST_BW_UPGRADE || self.brood_war {
                self.players.upgrade_level[p][usize::from(j)] = level + 1;
            }
            self.player_gained_upgrade(player, j);
        }
    }

    /// `clear_map_tile_flags_for_cheat`: with Black Sheep Wall every tile becomes
    /// visible and explored for every player; without it but with War Aint, visible; else
    /// nothing.
    fn clear_tile_vision_for_cheat(&mut self) {
        let mask = if self.cheat(bit::BLACK_SHEEP_WALL) {
            0xffff_0000
        } else if self.cheat(bit::WAR_AINT) {
            0xffff_ff00
        } else {
            return;
        };
        for f in self.world.flags.iter_mut() {
            *f &= mask;
        }
    }

    /// Power Overwhelming's test in `do_weapon_damage` and `damage_unit`: whether an attack
    /// of `player` does no damage, which is so for a player that is not human (or none, 0xFF).
    pub(crate) fn cheat_cancels_damage(&mut self, player: u8) -> bool {
        if !self.cheat(bit::POWER_OVERWHELMING) {
            return false;
        }
        match self.players.kinds.get(usize::from(player)) {
            Some(&kind) => kind != player_kind::HUMAN,
            None if player == 0xff => true,
            None => {
                // An observer's slot type, which the engine does not keep.
                self.mark_inexact(Inexact::Unsupported(
                    "Power Overwhelming on an observer's attack",
                ));
                false
            }
        }
    }

    /// `unit_spend_energy`: the cost taken from the unit's energy, unless The
    /// Gathering is on.
    pub(crate) fn spend_energy(&mut self, unit: crate::list::Slot, cost: u16) {
        if !self.cheat(bit::THE_GATHERING) {
            let u = &mut self.units[unit];
            u.energy = u.energy.wrapping_sub(cost);
        }
    }

    /// `unit_has_insufficient_energy`, and the inline tests that skip under the
    /// cheat the same way: energy below the cost, never under The Gathering.
    pub(crate) fn lacks_energy(&self, unit: crate::list::Slot, cost: u16) -> bool {
        !self.cheat(bit::THE_GATHERING) && self.units[unit].energy < cost
    }

    /// How much a build time steps down a frame (`step_remaining_build_time` and
    /// `step_train`): 1, or 16 under Operation CWAL (floored at 0 by the callers).
    pub(crate) fn build_time_step(&self) -> u16 {
        if self.cheat(bit::OPERATION_CWAL) {
            16
        } else {
            1
        }
    }

    /// `unit_effective_build_hp_gain` and `_shield_gain`: a stored
    /// gain, shifted left 4 in 16 bits under Operation CWAL.
    pub(crate) fn effective_build_gain(&self, gain: u16) -> u16 {
        if self.cheat(bit::OPERATION_CWAL) {
            gain << 4
        } else {
            gain
        }
    }
}

/// The cheat word as it stands before `frame` of a replay: the last Cheat command run before it,
/// less the bits acted on once, in a game whose template allows cheats outside multiplayer;
/// otherwise 0. For importing a dump, which does not hold the word (it lives outside the game
/// struct). A batch counts at its own frame.
pub fn word_before(
    setup: &crate::setup::GameSetup,
    batches: &[crate::command::FrameCommands],
    frame: u32,
) -> u32 {
    if setup.template.cheats_enabled != 1 || setup.multiplayer {
        return 0;
    }
    let mut word = 0;
    for b in batches.iter().take_while(|b| b.frame < frame) {
        for c in &b.commands {
            if let crate::command::Command::Cheat { flags } = c.command {
                word = flags & !ONE_SHOT;
            }
        }
    }
    word
}

/// The first Brood War upgrade, which `player_set_upgrade_level` writes only in a Brood War game.
const FIRST_BW_UPGRADE: u8 = 0x2e;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit;

    fn game() -> Game {
        let mut g = testkit::game();
        g.play.cheats = true;
        g.players.kinds[0] = player_kind::HUMAN;
        g.players.kinds[1] = player_kind::HUMAN;
        g
    }

    #[test]
    fn the_word_is_replaced_and_the_one_shot_bits_grant_to_every_human() {
        let mut g = game();
        g.players.cheat_flags = bit::THE_GATHERING;
        g.command_cheat(bit::OPERATION_CWAL | bit::SHOW_ME_THE_MONEY | bit::BREATHE_DEEP);
        assert_eq!(g.players.cheat_flags, bit::OPERATION_CWAL);
        assert_eq!((g.players.minerals[0], g.players.gas[0]), (10_000, 10_500));
        assert_eq!((g.players.minerals[1], g.players.gas[1]), (10_000, 10_500));
        assert_eq!((g.players.minerals[2], g.players.gas[2]), (0, 0));
        g.command_cheat(bit::SOMETHING_FOR_NOTHING);
        assert_eq!(g.players.upgrade_level[0][0], 1);
        assert_eq!(g.players.cheat_flags, 0);
    }

    #[test]
    fn a_game_that_does_not_allow_cheats_or_is_multiplayer_ignores_them() {
        let mut g = game();
        g.play.cheats = false;
        g.command_cheat(bit::SHOW_ME_THE_MONEY | bit::OPERATION_CWAL);
        assert_eq!((g.players.cheat_flags, g.players.minerals[0]), (0, 0));
        let mut g = game();
        g.play.multiplayer = true;
        g.command_cheat(bit::OPERATION_CWAL);
        assert_eq!(g.players.cheat_flags, 0);
    }

    #[test]
    fn power_overwhelming_spares_only_from_players_that_are_not_human() {
        let mut g = game();
        assert!(!g.cheat_cancels_damage(2));
        g.command_cheat(bit::POWER_OVERWHELMING);
        assert!(!g.cheat_cancels_damage(0));
        assert!(g.cheat_cancels_damage(2));
        assert!(g.cheat_cancels_damage(0xff));
    }

    #[test]
    fn operation_cwal_steps_build_time_by_16_and_gains_by_16_in_16_bits() {
        let mut g = game();
        assert_eq!(
            (g.build_time_step(), g.effective_build_gain(0x1234)),
            (1, 0x1234)
        );
        g.command_cheat(bit::OPERATION_CWAL);
        assert_eq!(
            (g.build_time_step(), g.effective_build_gain(0x1234)),
            (16, 0x2340)
        );
    }
}
