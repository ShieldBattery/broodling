//! The trigger step of a melee game (`map-init.md` 3.10, `death.md` 1.9 to 1.11), as fixed code:
//! every active player runs "commands at most 0 Buildings: Defeat" and "at most 0 Opponents:
//! Victory" every 31 frames, then the states are resolved.
//!
//! Two other countdowns run every frame (witnessed in the Pole Star captures, where nothing else
//! in the trigger step changes state): the elapsed-time tick, which counts the game's seconds at
//! game +0xE608 every 16 frames, and the leaderboard refresh timer with the same cycle.
//!
//! The run writes observable state beyond the results: each trigger's execution flags and
//! current action, the per-run victory states, the current player and the result-check timer.
//! Each player's list holds only Melee.trg's two triggers, so a list is their two run states.

use crate::game::Game;
use crate::players::PLAYERS;
use crate::setup::player_kind;
use broodling_rules::generated::units;

/// The execution timer's reload after a run.
const TRIGGER_PERIOD: u16 = 30;
/// The elapsed-time tick's reload: a game second is 16 frames.
const TICK_PERIOD: u16 = 15;
/// `schedule_trigger_result_check_delayed`: the result-check timer a Victory or
/// Defeat action sets.
const RESULT_CHECK_DELAY: u16 = 45;
/// A trigger's action slots; the current action reads this once its actions are done.
const ACTIONS: u8 = 64;
/// The value `trigger_current_player` is left at by every run: `next_active_player_id`'s end.
const NO_PLAYER: u8 = 8;

/// A trigger's execution flag bits (the CHK `TRIG` flags) that the run reads or writes.
pub mod trigger_flags {
    /// Its conditions held and its actions are running; a trigger that stops on an action
    /// resumes there at the next run without testing its conditions.
    pub const RUNNING: u32 = 0x1;
    /// Ignore Defeat and Draw: running it puts its player's state at 4.
    pub const IGNORE_DEFEAT: u32 = 0x2;
    /// Preserve Trigger: rearmed when its actions are done.
    pub const PRESERVE: u32 = 0x4;
    /// Done, skipped by every later run.
    pub const DISABLED: u32 = 0x8;
    /// What rearming clears: running, and the wait and ignore-once bits 0x10 and 0x40.
    pub const REARM_CLEARS: u32 = 0x51;
}

/// One of Melee.trg's two triggers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Melee {
    /// "Current Player has at most 0 Opponents: Victory."
    Victory,
    /// "Current Player commands at most 0 Buildings: Defeat."
    Defeat,
}

/// What running a trigger writes into it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TriggerRun {
    /// The execution flags ([`trigger_flags`]).
    pub flags: u32,
    /// The action a running trigger resumes at; 64 once its actions are done.
    pub current_action: u8,
}

/// A player's trigger list: the two melee triggers. Each record of the file is pushed at the
/// list's head, so the list reads Victory then Defeat; `execute_player_triggers` walks it from
/// the tail, so Defeat runs first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MeleeList {
    pub victory: TriggerRun,
    pub defeat: TriggerRun,
}

impl MeleeList {
    /// The list in memory order, head first.
    pub fn in_order(&self) -> [(Melee, TriggerRun); 2] {
        [(Melee::Victory, self.victory), (Melee::Defeat, self.defeat)]
    }

    /// One trigger's run state.
    pub fn run(&self, which: Melee) -> TriggerRun {
        match which {
            Melee::Victory => self.victory,
            Melee::Defeat => self.defeat,
        }
    }

    fn run_mut(&mut self, which: Melee) -> &mut TriggerRun {
        match which {
            Melee::Victory => &mut self.victory,
            Melee::Defeat => &mut self.defeat,
        }
    }
}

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
    /// `trigger_current_player` (u32 in the game): 0 until the first run, 8 after every run.
    pub current_player: u8,
    /// `trigger_result_check_timer`: set to 45 by a Victory or Defeat action. Only a live game
    /// counts it down (`step_triggers` skips it in a replay), so in a replay it stays at 45.
    pub result_check_timer: u16,
    /// `player_trigger_victory_states`: the last run's per-player states, cleared when a run
    /// starts and kept until the next.
    pub victory_states: [u8; 8],
    /// Each player's trigger list; `None` once freed by a leave.
    pub lists: [Option<MeleeList>; 8],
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
            current_player: 0,
            result_check_timer: 0,
            victory_states: [0; 8],
            lists: [None; 8],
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
    /// melee triggers. Also the trigger-active flags of `initialize_trigger_runtime`,
    ///which runs earlier, before `init_unit_data`: in a shared control game its walk reads
    /// the main-player table before ShieldBattery restores it, as the replay's start leaves it,
    /// all zero, so only player 0 can be flagged (`live-vs-replay.md` 3.2 item 1; witnessed in
    /// `sbteam-full`).
    pub(crate) fn initialize_melee_triggers(&mut self) {
        let active = self.trigger_players_mask();
        let started = if self.play.shared_control() {
            core::array::from_fn(|p| p == 0 && self.player_is_active(0))
        } else {
            active
        };
        for p in 0..8 {
            self.triggers.lists[p] = active[p].then(MeleeList::default);
            self.triggers.started_active[p] = started[p];
        }
    }

    /// The players `next_active_player_id` walks, in its order: slots 0 to 7, or
    /// in a shared control game (`is_multiplayer` and a team count) the main-player table, so that only
    /// main players get triggers, count as opponents and are resolved (`live-vs-replay.md` B7).
    fn trigger_players(&self) -> impl Iterator<Item = usize> + '_ {
        let team = self.play.shared_control();
        let slots = (0..8).filter(move |_| !team);
        let mains = (self.shared_control.main_players.into_iter())
            .filter(move |_| team)
            .map(usize::from)
            .filter(|&p| p < 8);
        slots.chain(mains).filter(|&p| self.player_is_active(p))
    }

    /// [`Self::trigger_players`] as a set.
    fn trigger_players_mask(&self) -> [bool; 8] {
        let mut mask = [false; 8];
        for p in self.trigger_players() {
            mask[p] = true;
        }
        mask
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

    /// `step_triggers`. The result-check countdown at its start runs only outside
    /// a replay.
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

    /// One trigger run: the states cleared, each active player's list, then the resolution if
    /// any list ran.
    fn run_melee_triggers(&mut self) {
        self.triggers.victory_states = [0; 8];
        // `invalidate_trigger_unit_count_cache`: the first Command condition tested copies.
        let mut cached = false;
        let mut ran = false;
        let mut order = [0usize; 8];
        let mut n = 0;
        for p in self.trigger_players() {
            order[n] = p;
            n += 1;
        }
        for &p in &order[..n] {
            if self.triggers.lists[p].is_none() {
                continue;
            }
            ran = true;
            self.run_trigger(p, Melee::Defeat, &mut cached);
            self.run_trigger(p, Melee::Victory, &mut cached);
        }
        self.triggers.current_player = NO_PLAYER;
        if ran {
            self.resolve_victory_states();
        }
    }

    /// One trigger of `execute_player_triggers`. Action 0 is the trigger's own;
    /// the rest are empty, and the first empty one ends the actions.
    fn run_trigger(&mut self, p: usize, which: Melee, cached: &mut bool) {
        use trigger_flags as f;
        let Some(list) = self.triggers.lists[p] else {
            return;
        };
        let mut t = list.run(which);
        if t.flags & f::DISABLED != 0 {
            return;
        }
        if t.flags & f::RUNNING == 0 {
            let met = match which {
                Melee::Defeat => {
                    if !*cached {
                        self.copy_unit_count_cache();
                        *cached = true;
                    }
                    self.players.all.buildings[p] <= 0
                }
                Melee::Victory => self.opponent_count(p) == 0,
            };
            if !met {
                return;
            }
            t.current_action = 0;
        }
        t.flags |= f::RUNNING;
        if t.flags & f::IGNORE_DEFEAT != 0 {
            self.triggers.victory_states[p] = 4;
        }
        let mut done = true;
        while t.current_action < ACTIONS {
            if t.current_action == 0 {
                if !self.melee_action(p, which) {
                    done = false;
                    break;
                }
                t.current_action = 1;
            } else {
                t.current_action = ACTIONS;
            }
        }
        if done {
            if t.flags & f::PRESERVE == 0 {
                t.flags |= f::DISABLED;
            } else {
                t.current_action = 0;
                t.flags &= !f::REARM_CLEARS;
            }
        }
        if let Some(list) = &mut self.triggers.lists[p] {
            *list.run_mut(which) = t;
        }
    }

    /// `trigger_action_victory` and `trigger_action_defeat`.
    /// Returns whether the action completed: Defeat does not while the state is 3 or 4.
    fn melee_action(&mut self, p: usize, which: Melee) -> bool {
        let state = match which {
            Melee::Victory => 3,
            Melee::Defeat => {
                if matches!(self.triggers.victory_states[p], 3 | 4) {
                    return false;
                }
                2
            }
        };
        // `set_player_trigger_victory_state`: humans and computers only.
        if matches!(self.players.kinds[p], 1 | 2) {
            self.triggers.victory_states[p] = state;
        }
        // The delayed schedule: the immediate one is for a game paused by a trigger.
        self.triggers.result_check_timer = RESULT_CHECK_DELAY;
        true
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
        let walked = self.trigger_players_mask();
        let counted = |p: usize| {
            walked[p]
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

    /// `update_trigger_victory_states`.
    ///
    /// Its single-player cheat states do not apply. Giving the local player 2 also sets the
    /// result-check timer to 45, which a melee run has already done: a state of 3 or more comes
    /// only from a Victory action. The trigger lists of the players whose state is not 0 or 4
    /// are freed only in multiplayer (`is_multiplayer`), which stock playback is not: a winner
    /// keeps its list there (witnessed: anthem-f14195 frame 14232, fs2v2-f10745 10791,
    /// polestar-f14495 14542).
    fn resolve_victory_states(&mut self) {
        let active = self.trigger_players_mask();
        let mut state = self.triggers.victory_states;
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
        self.triggers.victory_states = state;
        for (p, &s) in state.iter().enumerate() {
            if s != 0 && self.triggers.results[p] == 0 {
                self.triggers.results[p] = s;
                if s == 2 {
                    self.eliminate_defeated_player(p as u8);
                }
            }
        }
        // Multiplayer only (`live-vs-replay.md` A2; witnessed under ShieldBattery playback:
        // polestar-sb-f14495 frame 14531, anthem-sb-f14195 14229).
        if self.play.multiplayer {
            for (p, &s) in state.iter().enumerate() {
                if !matches!(s, 0 | 4) {
                    self.triggers.lists[p] = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MeleeList, TriggerRun, trigger_flags as f};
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

    fn run(g: &mut crate::Game) {
        g.triggers.execution_timer = 0;
        g.step_triggers();
    }

    const FIRED: TriggerRun = TriggerRun {
        flags: f::RUNNING | f::DISABLED,
        current_action: 64,
    };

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
        // polestar-long: 0 at init, 8 after the first run; nothing else written.
        assert_eq!(g.triggers.current_player, 8);
        assert_eq!(g.triggers.lists[0], Some(MeleeList::default()));
        assert_eq!(g.triggers.result_check_timer, 0);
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
        run(&mut g);
        assert_eq!(g.triggers.results, [0, 0, 0, 2, 0, 0, 0, 0]);
        assert_eq!(g.triggers.victory_states, [0, 0, 0, 2, 0, 0, 0, 0]);
        assert_eq!(g.triggers.result_check_timer, 45);
        // The defeated player keeps its list in a replay, its Defeat done.
        let l = g.triggers.lists[3].expect("kept");
        assert_eq!((l.defeat, l.victory), (FIRED, TriggerRun::default()));
    }

    /// anthem-f14195: player 1 leaves at frame 14226 (its list freed), and at the run of frame
    /// 14231 player 0's Victory fires: flags 9, action 64, states [3, 0, ..], timer 45, and
    /// player 0 keeps its list. The next run (14262) clears the states and writes nothing else.
    #[test]
    fn a_leave_then_the_victory() {
        let mut g = melee();
        g.command_leave_game(3, 0);
        assert_eq!(g.triggers.lists[3], None);
        assert_eq!(g.triggers.results[3], 2);
        run(&mut g);
        assert_eq!(g.triggers.victory_states, [3, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(g.triggers.results, [3, 0, 0, 2, 0, 0, 0, 0]);
        assert_eq!(g.triggers.result_check_timer, 45);
        assert_eq!(g.triggers.current_player, 8);
        let won = MeleeList {
            victory: FIRED,
            defeat: TriggerRun::default(),
        };
        assert_eq!(g.triggers.lists[0], Some(won));
        run(&mut g);
        assert_eq!(g.triggers.victory_states, [0; 8]);
        assert_eq!(g.triggers.result_check_timer, 45);
        assert_eq!(g.triggers.lists[0], Some(won));
    }

    /// A preserved trigger is rearmed after its actions; one that ignores Defeat holds its
    /// player at 4, and its own Defeat then stops at action 0, running, to resume next run.
    #[test]
    fn preserve_and_ignore_defeat() {
        let mut g = melee();
        g.players.alliances[0][3] = 2;
        g.players.alliances[3][0] = 2;
        g.triggers.lists[0].as_mut().unwrap().victory.flags = f::PRESERVE;
        g.triggers.lists[3].as_mut().unwrap().defeat.flags = f::IGNORE_DEFEAT;
        g.players.all.buildings[3] = 0;
        run(&mut g);
        let l0 = g.triggers.lists[0].unwrap();
        assert_eq!(
            l0.victory,
            TriggerRun {
                flags: f::PRESERVE,
                current_action: 0
            }
        );
        let l3 = g.triggers.lists[3].unwrap();
        assert_eq!(
            l3.defeat,
            TriggerRun {
                flags: f::IGNORE_DEFEAT | f::RUNNING,
                current_action: 0
            }
        );
        // Player 3's own Victory then overwrites the 4 with 3.
        assert_eq!(g.triggers.victory_states[..4], [5, 0, 0, 5]);
    }
}
