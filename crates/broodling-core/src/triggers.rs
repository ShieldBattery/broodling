//! The trigger step of a melee game (`map-init.md` 3.10, `death.md` 1.9 to 1.11), as fixed code:
//! every active player runs "commands at most 0 Buildings: Defeat" and "at most 0 Opponents:
//! Victory" every 31 frames, then the states are resolved.
//!
//! Two other countdowns run every frame (witnessed in the Pole Star captures, where nothing else
//! in the trigger step changes state): the elapsed-time tick, which counts the game's seconds at
//! game +0xE608 every 16 frames, and the leaderboard refresh timer with the same cycle.

use crate::game::Game;
use crate::players::PLAYERS;
use crate::setup::player_kind;
use broodling_rules::generated::units;

/// The execution timer's reload after a run.
const TRIGGER_PERIOD: u16 = 30;
/// The elapsed-time tick's reload: a game second is 16 frames.
const TICK_PERIOD: u16 = 15;

/// The trigger step's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Triggers {
    /// `trigger_execution_timer`: the triggers run when it reads 0.
    pub execution_timer: u16,
    /// `trigger_elapsed_time_tick_timer`.
    pub tick_timer: u16,
    /// `leaderboard_refresh_timer`.
    pub leaderboard_timer: u16,
    /// Game seconds elapsed (game +0xE608).
    pub elapsed_seconds: u32,
    /// The game result byte of players 0 to 7 (game +0xE610): 0 playing, 1 dropped, 2 defeated,
    /// 3 victorious and up.
    pub results: [u8; 8],
    /// Whether each player still has its trigger list.
    pub has_triggers: [bool; 8],
    /// `player_trigger_active_flags`: the players active at the start, never
    /// cleared when one leaves or is eliminated.
    pub started_active: [bool; 8],
    /// The per-type unit counts as the run's first Command condition copied them
    /// (`prepare_trigger_unit_count_cache_all_map`), all units and completed,
    /// `[type][player]`.
    pub all_units_cache: Box<[[u32; PLAYERS]]>,
    pub completed_units_cache: Box<[[u32; PLAYERS]]>,
}

impl Default for Triggers {
    fn default() -> Self {
        Self {
            execution_timer: 1,
            tick_timer: TICK_PERIOD,
            leaderboard_timer: TICK_PERIOD,
            elapsed_seconds: 0,
            results: [0; 8],
            has_triggers: [false; 8],
            started_active: [false; 8],
            all_units_cache: vec![[0; PLAYERS]; units::COUNT].into_boxed_slice(),
            completed_units_cache: vec![[0; PLAYERS]; units::COUNT].into_boxed_slice(),
        }
    }
}

/// Reload-or-decrement, the shape of both per-frame countdowns. Returns whether it reloaded.
fn tick(t: &mut u16) -> bool {
    if *t == 0 {
        *t = TICK_PERIOD;
        true
    } else {
        *t -= 1;
        false
    }
}

impl Game {
    /// `initialize_game_victory_triggers` for a melee game: every active player gets the two
    /// melee triggers.
    pub(crate) fn initialize_melee_triggers(&mut self) {
        for p in 0..8 {
            let active = self.player_is_active(p);
            self.triggers.has_triggers[p] = active;
            self.triggers.started_active[p] = active;
        }
    }

    /// `next_active_player_id`'s test: slot type 1 to 4 or 7 and not eliminated or departed.
    fn player_is_active(&self, p: usize) -> bool {
        let kind = self.players.kinds[p];
        matches!(kind, 1..=4 | player_kind::NEUTRAL) && !self.player_gone(p)
    }

    /// `player_is_eliminated_or_departed`: below 8, and slot type 0x0A or 0x0B,
    /// or a human or computer whose result byte is 1 or 2.
    pub(crate) fn player_gone(&self, p: usize) -> bool {
        if p >= 8 {
            return false;
        }
        let kind = self.players.kinds[p];
        let result = self.triggers.results[p];
        matches!(kind, 0x0a | 0x0b) || (matches!(kind, 1 | 2) && matches!(result, 1 | 2))
    }

    /// `step_triggers`.
    pub fn step_triggers(&mut self) {
        if tick(&mut self.triggers.tick_timer) {
            self.triggers.elapsed_seconds = self.triggers.elapsed_seconds.wrapping_add(1);
        }
        tick(&mut self.triggers.leaderboard_timer);
        let read = self.triggers.execution_timer;
        self.triggers.execution_timer = read.wrapping_sub(1);
        if read == 0 {
            self.triggers.execution_timer = TRIGGER_PERIOD;
            self.run_melee_triggers();
        }
    }

    /// One trigger run: each active player's two triggers, then the resolution.
    fn run_melee_triggers(&mut self) {
        let mut state = [0u8; 8];
        let mut cached = false;
        for (p, s) in state.iter_mut().enumerate() {
            if !self.triggers.has_triggers[p] || !self.player_is_active(p) {
                continue;
            }
            if !cached {
                // The first player's Defeat condition: nothing has changed a count since the
                // run invalidated the cache.
                self.copy_unit_count_cache();
                cached = true;
            }
            let kind = self.players.kinds[p];
            if !matches!(kind, 1 | 2) {
                continue;
            }
            if self.players.all.buildings[p] <= 0 && !matches!(*s, 3 | 4) {
                *s = 2;
            }
            if self.opponent_count(p) == 0 {
                *s = 3;
            }
        }
        self.resolve_victory_states(state);
    }

    /// The count copies of `prepare_trigger_unit_count_cache_all_map`. Its third copy, of the
    /// score and supply tables (game +0x2CF4, 0x540 bytes), is not kept: no capture holds it,
    /// and in a melee run nothing changes those tables between the copy and its reads.
    fn copy_unit_count_cache(&mut self) {
        let t = &mut self.triggers;
        let pairs = [
            (&mut t.all_units_cache, &self.players.all.by_type),
            (
                &mut t.completed_units_cache,
                &self.players.completed.by_type,
            ),
        ];
        for (cache, counts) in pairs {
            for (row, src) in cache.iter_mut().zip(counts.iter()) {
                *row = src.map(|n| n as u32);
            }
        }
    }

    /// `trigger_opponent_count`.
    fn opponent_count(&self, me: usize) -> u32 {
        let kind = self.players.kinds[me];
        if me >= 8 || matches!(kind, player_kind::NEUTRAL | player_kind::RESCUE_PASSIVE) {
            return 0;
        }
        let a = &self.players.alliances;
        let counted = |p: usize| {
            self.player_is_active(p)
                && !matches!(
                    self.players.kinds[p],
                    player_kind::NEUTRAL | player_kind::RESCUE_PASSIVE
                )
        };
        let mut marked = [false; 8];
        for p in (0..8).filter(|&p| counted(p)) {
            if p != me && !(a[me][p] == 2 && a[p][me] == 2) {
                continue;
            }
            for q in (0..8).filter(|&q| counted(q) && q != p) {
                if a[q][p] != 2 || a[p][q] != 2 {
                    marked[q] = true;
                }
            }
        }
        marked.iter().filter(|&&m| m).count() as u32
    }

    /// `update_trigger_victory_states` in a replay. The lists of the players whose
    /// state is not 0 or 4 are freed only in multiplayer (`is_multiplayer`), which a replay is
    /// not: a winner keeps its list, and its Defeat condition copies the unit count caches at
    /// every later run (witnessed: anthem-f14195 frame 14263, polestar-f14495 14573).
    fn resolve_victory_states(&mut self, mut state: [u8; 8]) {
        let active: [bool; 8] = core::array::from_fn(|p| self.player_is_active(p));
        if (0..8).any(|p| active[p] && state[p] >= 3) {
            for p in 0..8 {
                if active[p] && state[p] == 0 {
                    state[p] = 2;
                }
            }
            // Over the players active at the start: one who has left, at 0, keeps this from 5.
            let started = self.triggers.started_active;
            if (0..8).all(|p| !started[p] || state[p] >= 3) {
                for p in 0..8 {
                    if started[p] {
                        state[p] = 5;
                    }
                }
            }
        }
        for p in 0..8 {
            if state[p] != 0 && self.triggers.results[p] == 0 {
                self.triggers.results[p] = state[p];
                if state[p] == 2 {
                    self.eliminate_defeated_player(p as u8);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::setup::player_kind;
    use crate::testkit;

    fn melee() -> crate::Game {
        let mut g = testkit::game();
        g.players.kinds[0] = player_kind::HUMAN;
        g.players.kinds[3] = player_kind::HUMAN;
        g.players.all.buildings[0] = 1;
        g.players.all.buildings[3] = 1;
        g.initialize_melee_triggers();
        g
    }

    #[test]
    fn the_timers_follow_the_captured_cycle() {
        let mut g = melee();
        let mut runs = Vec::new();
        for frame in 1..=96u32 {
            let before = g.triggers.execution_timer;
            g.step_triggers();
            if before == 0 {
                runs.push(frame);
            }
        }
        assert_eq!(runs, vec![2, 33, 64, 95]);
        // Frame 96's end in the capture: execution 29, tick 15, six seconds.
        assert_eq!(g.triggers.execution_timer, 29);
        assert_eq!(g.triggers.tick_timer, 15);
        assert_eq!(g.triggers.leaderboard_timer, 15);
        assert_eq!(g.triggers.elapsed_seconds, 6);
    }

    #[test]
    fn opponents_and_defeat() {
        let mut g = melee();
        assert_eq!(g.opponent_count(0), 1);
        g.players.alliances[0][3] = 2;
        assert_eq!(
            g.opponent_count(0),
            1,
            "one-sided allied victory still counts"
        );
        g.players.alliances[3][0] = 2;
        assert_eq!(g.opponent_count(0), 0);
        let mut g = melee();
        g.players.all.buildings[3] = 0;
        g.triggers.execution_timer = 0;
        g.step_triggers();
        assert_eq!(g.triggers.results, [0, 0, 0, 2, 0, 0, 0, 0]);
    }
}
