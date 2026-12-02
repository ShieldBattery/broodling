//! A player leaving a live game: `apply_pending_player_leaves` and the live side of
//! `handle_game_player_departure` (`live-play.md` 4, `death.md` 1.11).

use super::{NET_ACTIVE, NET_LEFT, NetPlayers, net_index};
use crate::game::Game;
use crate::list::Slot;
use crate::setup::player_kind;

/// The departure reason "was dropped": result byte 1, and game +0x2C72 set. Any other reason
/// (3, "left", by default) gives result 2.
pub const DROPPED: u32 = 0x4000_0006;

/// What a departure leaves outside the game state proper.
pub(crate) struct Departure {
    /// The 0x57 the departure records in the replay, under the leaver's storm id, or `None`
    /// for an observer.
    pub(crate) record: Option<[u8; 2]>,
}

impl Game {
    /// The game player a storm id's commands act as (`net_player_to_game`): the slot with that
    /// storm id, and in a shared control game its team's main player. `None` for a storm id no
    /// slot has.
    pub(crate) fn net_game_player(&self, storm: u8) -> Option<u8> {
        let slot = self.net_unique_player(storm)?;
        if !self.play.shared_control() {
            return Some(slot);
        }
        let force = self.players.forces[usize::from(slot)];
        let main = force.checked_sub(1).and_then(|t| {
            self.shared_control
                .main_players
                .get(usize::from(t))
                .copied()
        });
        main.filter(|&m| m < 8)
    }

    /// The slot a storm id plays (`net_player_to_unique`): the first player slot with it.
    pub(crate) fn net_unique_player(&self, storm: u8) -> Option<u8> {
        (0..8u8).find(|&p| self.players.storm_ids[usize::from(p)] == storm)
    }

    /// `handle_game_player_departure(storm, 0, reason, preserve)` on its live side, with
    /// `preserve` true for every player and false for an observer.
    pub(crate) fn live_departure(
        &mut self,
        net: &mut NetPlayers,
        storm: u8,
        reason: u32,
    ) -> Departure {
        let team = self.play.shared_control();
        let observer = (0x80..=0x83).contains(&storm);
        let unique = self.net_unique_player(storm);
        let game_player = self.net_game_player(storm);
        let pu = if team { unique } else { game_player };
        // `mark_net_player_left`.
        if let Some(i) = net_index(storm) {
            net.state[i] = NET_LEFT;
        }
        // `schedule_trigger_execution_immediate`, for an observer too.
        self.triggers.execution_timer = 1;
        if observer {
            return Departure { record: None };
        }
        let record = Some([0x57, reason as u8]);
        let connected = |g: &Game| {
            pu.map_or(0, |p| {
                g.connected_humans_in_team(net, g.players.forces[usize::from(p)])
            })
        };
        let marked = if !team {
            pu
        } else if connected(self) != 0 {
            None
        } else {
            game_player
        };
        if let Some(p) = marked.filter(|&p| p < 8) {
            // `mark_trigger_player_departed` (reason 0x40000006, result 1) or `_dropped`
            // (result 2): the list is freed whatever the result.
            let i = usize::from(p);
            self.triggers.lists[i].clear();
            if self.triggers.results[i] == 0 {
                self.triggers.results[i] = if reason == DROPPED { 1 } else { 2 };
                self.eliminate_defeated_player(p);
            }
        }
        if reason == DROPPED
            && (!team || connected(self) == 0)
            && let Some(i) = net_index(storm).filter(|&i| i < 8)
        {
            net.dropped[i] = 1;
        }
        if let Some(p) = pu.filter(|&p| p < 8) {
            // `clear_player_selection`.
            self.selections.units[usize::from(p)] = [Slot::NONE; crate::select::SELECTION_SIZE];
        }
        // `game +0xF1`: Storm's count of players still in the game.
        self.held.active_net_players = net.active_count();
        Departure { record }
    }

    /// `count_connected_human_players_on_team`: slots 7 down to 0 of `force`
    /// that are human and whose storm id is an active net player (`is_active_game_net_player`:
    ///below 8 and still in the game).
    fn connected_humans_in_team(&self, net: &NetPlayers, force: u8) -> usize {
        (0..8)
            .rev()
            .filter(|&p| {
                let storm = self.players.storm_ids[p];
                self.players.forces[p] == force
                    && self.players.kinds[p] == player_kind::HUMAN
                    && storm < 8
                    && net.state[usize::from(storm)] == NET_ACTIVE
            })
            .count()
    }
}
