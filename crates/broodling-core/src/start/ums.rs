//! A Use Map Settings game's start (`map-settings.md`): what it refuses, the per-player tables,
//! the force alliances, the fog mask and the map's triggers.

use super::StartError;
use crate::game::Game;
use crate::setup::player_kind;
use crate::setup::ums::UmsSetup;

/// The action ids whose waits only the viewer's own interface ends in stock playback.
const TRANSMISSION: u8 = 7;
const CENTER_VIEW: u8 = 10;
/// An action's "disabled" flag.
const DISABLED: u8 = 0x2;
/// Upgrades and techs of the original game: past them a starting level or research is written
/// only in a Brood War game.
const ORIGINAL_UPGRADES: usize = 46;
const ORIGINAL_TECHS: usize = 24;

/// Why a Use Map Settings game is refused at start, if it is (`map-settings.md` 5).
pub(super) fn refusal(ums: &UmsSetup) -> Option<StartError> {
    if ums.eud {
        return Some(StartError::Refused("an EUD map"));
    }
    None
}

impl Game {
    /// Outside multiplayer, a human's Transmission or Center View waits with no end, and only
    /// the local player's is ended, by the viewer's portrait timer or screen scroll
    /// (`live-vs-replay.md` 2.3); in stock playback the local player is slot 0. So a game is
    /// refused when player 0's distributed triggers hold an enabled one with a location.
    pub(crate) fn viewer_wait_refusal(&self, multiplayer: bool) -> Option<StartError> {
        if multiplayer {
            return None;
        }
        let waits = self.triggers.lists[0].iter().any(|c| {
            self.triggers.program[usize::from(c.body)]
                .actions
                .iter()
                .any(|a| {
                    matches!(a.action, TRANSMISSION | CENTER_VIEW)
                        && a.flags & DISABLED == 0
                        && a.location as u8 != 0
                })
        });
        waits.then_some(StartError::Refused(
            "Transmission or Center View of player 0 under stock playback",
        ))
    }

    /// `PUNI`, then the upgrade and tech sections in table order, written through
    /// `player_set_upgrade_max_level` and the like: a starting level past the original game's
    /// upgrades, and research past its techs, only in a Brood War game.
    pub(super) fn apply_ums_player_tables(&mut self, ums: &UmsSetup) {
        let bw = self.brood_war;
        let p = &mut self.players;
        for (dst, src) in p.unit_available.iter_mut().zip(ums.unit_available.iter()) {
            dst.copy_from_slice(src);
        }
        for s in &ums.upgrades {
            for player in 0..12 {
                for i in 0..s.count {
                    p.upgrade_max[player][i] = s.max_level[player][i];
                    if i < ORIGINAL_UPGRADES || bw {
                        p.upgrade_level[player][i] = s.start_level[player][i];
                    }
                }
            }
        }
        for s in &ums.techs {
            for player in 0..12 {
                for i in 0..s.count {
                    p.tech_available[player][i] = s.available[player][i];
                    if i < ORIGINAL_TECHS || bw {
                        p.tech_researched[player][i] = s.researched[player][i];
                    }
                }
            }
        }
    }

    /// The parts of `reset_trigger_alliance_matrix` past melee's: rescuable and
    /// neutral players' rows and columns are 1, then in a Use Map Settings game each force's
    /// flags ally and share vision among its human players: allied (2) gives
    /// alliance 1, or 2 with allied victory (4); shared vision (8) sets each human's vision bit
    /// for the others, clear clears it.
    pub(super) fn apply_ums_alliances(&mut self, ums: &UmsSetup) {
        let p = &mut self.players;
        for i in 0..8 {
            if matches!(
                p.kinds[i],
                player_kind::RESCUE_PASSIVE | player_kind::NEUTRAL
            ) {
                for j in 0..12 {
                    p.alliances[i][j] = 1;
                    p.alliances[j][i] = 1;
                }
            }
        }
        // Every computer is allied for victory with every other, whatever their forces
        // (`ai-5105`; the writer is not read).
        for a in 0..8 {
            for b in 0..8 {
                if a != b
                    && p.kinds[a] == player_kind::COMPUTER
                    && p.kinds[b] == player_kind::COMPUTER
                {
                    p.alliances[a][b] = 2;
                }
            }
        }
        for force in 1..=4u8 {
            let flags = ums.force_flags[usize::from(force - 1)];
            let alliance = if flags & 2 == 0 {
                0
            } else {
                1 + u8::from(flags & 4 != 0)
            };
            let members = |q: usize| p.forces[q] == force && p.kinds[q] == player_kind::HUMAN;
            let humans: [bool; 8] = core::array::from_fn(members);
            for a in (0..8).filter(|&a| humans[a]) {
                for b in (0..8).filter(|&b| humans[b]) {
                    if a == b && alliance == 0 {
                        continue;
                    }
                    p.alliances[a][b] = alliance;
                }
            }
            for a in (0..8).filter(|&a| humans[a]) {
                for b in (0..8).filter(|&b| humans[b] && b != a) {
                    if flags & 8 != 0 {
                        p.shared_vision[a] |= 1 << b;
                    } else {
                        p.shared_vision[a] &= !(1 << b);
                    }
                }
            }
        }
    }

    /// `MASK`: each tile's explored and visible bytes become the map's mask byte,
    /// in tile order; it runs after `THG2` and before `UNIT`, whose visibility pass reads it.
    pub(super) fn apply_fog_mask(&mut self, mask: &[u8]) {
        for (flags, &m) in self.world.flags.iter_mut().zip(mask) {
            let m = u32::from(m);
            *flags = (*flags & 0xffff_0000) | m | (m << 8);
        }
    }
}
