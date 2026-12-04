//! The trigger step (`map-settings.md` 6; melee: `map-init.md` 3.10, `death.md` 1.9 to 1.11):
//! every 31 frames, or the frame after a wait or the countdown ends, each active player's list
//! runs, then the victory states are resolved. A melee game's lists hold its victory file's
//! triggers (Melee.trg's two for Melee and One on One), a Use Map Settings game's the map's.
//!
//! Every frame also counts down the players' waits, the elapsed-time tick, which counts the
//! game's seconds at game +0xE608 every 16 frames and with them the countdown timer, and the
//! leaderboard refresh timer with the same cycle.
//!
//! A player's list holds copies of the game's trigger records ([`program`]): only a copy's run
//! state changes, so the records are shared.

mod actions;
mod conditions;
mod move_building;
pub mod program;
mod run;
mod unit_actions;
mod unit_moves;

use crate::game::{Game, Inexact};
use crate::players::PLAYERS;
use crate::setup::player_kind;
use crate::setup::ums::Location;
use broodling_rules::generated::units;
use program::{Program, TriggerCopy};

/// The execution timer's reload after a run.
const TRIGGER_PERIOD: u16 = 30;
/// The elapsed-time tick's reload: a game second is 16 frames.
const TICK_PERIOD: u16 = 15;
/// `trigger_current_player` after every run: `next_active_player_id`'s end.
const NO_PLAYER: u8 = 8;
/// A wait that only the viewer's interface ends (Center View, a stock Transmission).
pub const ENDLESS_WAIT: u32 = u32::MAX;
/// `game_speed_frame_delays`: a frame's milliseconds at each game speed, which
/// the waits count down by.
const FRAME_MS: [u32; 7] = [167, 111, 83, 67, 56, 48, 42];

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
    /// A single-player skip canceled its wait; no replay sets it.
    pub const WAIT_CANCELED: u32 = 0x10;
    /// What rearming clears: running, and the wait and ignore-once bits 0x10 and 0x40.
    pub const REARM_CLEARS: u32 = 0x51;
}

/// Which counts the unit-count caches hold (`trigger_unit_count_cache_valid`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CountCache {
    /// Stale: the next count query fills it.
    #[default]
    Stale,
    /// The whole map's counts.
    AllMap,
    /// The counts in one location.
    Location(u8),
}

/// The leaderboard settings at game +0xE618 (16 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Leaderboard {
    /// `computers_in_leaderboard` (u32).
    pub computers: u32,
    /// The leaderboard action that set it.
    pub kind: u8,
    /// Its location, less one.
    pub location: u8,
    /// Its unit id, or 2 for Greed.
    pub param: u16,
    /// Its goal or amount.
    pub goal: u32,
    /// Its label string.
    pub string: u32,
}

impl Leaderboard {
    /// The 16 bytes the game keeps.
    pub fn bytes(&self) -> [u8; 16] {
        let mut b = [0; 16];
        b[0..4].copy_from_slice(&self.computers.to_le_bytes());
        b[4] = self.kind;
        b[5] = self.location;
        b[6..8].copy_from_slice(&self.param.to_le_bytes());
        b[8..12].copy_from_slice(&self.goal.to_le_bytes());
        b[12..16].copy_from_slice(&self.string.to_le_bytes());
        b
    }

    /// The settings the game's 16 bytes hold.
    pub fn from_bytes(b: [u8; 16]) -> Self {
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        Self {
            computers: u32_at(0),
            kind: b[4],
            location: b[5],
            param: u16::from_le_bytes([b[6], b[7]]),
            goal: u32_at(8),
            string: u32_at(12),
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
    /// `trigger_result_check_timer`: the client's end-of-game dialog clock. A Victory, Defeat or
    /// Draw action sets it to 45 (1 while a trigger pauses the game, which the engine marks
    /// inexact), and so does the local player's forced defeat. Only a live game counts it down
    /// (`step_triggers` skips it in a replay), reloading 45 at 0 and then opening the victory
    /// or defeat dialog from the local player's result; nothing synced reads it. In a replay it
    /// stays as written; live it is each client's own, so the engine does not count it.
    pub result_check_timer: u16,
    /// `player_trigger_victory_states`: the last run's per-player states, cleared when a run
    /// starts and kept until the next.
    pub victory_states: [u8; 8],
    /// The trigger records every list copies.
    pub program: Program,
    /// Each player's trigger list in the order it runs (from the list's tail); empty once freed.
    pub lists: [Vec<TriggerCopy>; 8],
    /// `player_trigger_active_flags`: the players active at the start, never
    /// cleared when one leaves or is eliminated.
    pub started_active: [bool; 8],
    /// The per-type unit counts the last count query filled (`trigger_all_units_cache`,
    /// `trigger_completed_units_cache`), `[type][player]`.
    pub all_units_cache: Box<[[u32; PLAYERS]]>,
    pub completed_units_cache: Box<[[u32; PLAYERS]]>,
    /// The category counts filled with them: men, buildings and factories, all then completed.
    pub category_cache: [[u32; PLAYERS]; 6],
    /// What the caches hold.
    pub cache: CountCache,
    /// `player_trigger_wait_active_flags`.
    pub wait_active: [bool; 8],
    /// `player_trigger_wait_timers`: each player's wait in milliseconds.
    pub wait_timers: [u32; 8],
    /// The milliseconds a frame counts the waits down by: the game's speed.
    pub frame_ms: u32,
    /// The 256 switches (game +0xEB50).
    pub switches: [u32; 8],
    /// The countdown timer in game seconds (game +0xE604).
    pub countdown: u32,
    /// Pause Timer's flag (game +0xFF5C): the countdown holds while it is set.
    pub countdown_paused: bool,
    /// The custom score (game +0x3204).
    pub custom_score: [u32; PLAYERS],
    /// The leaderboard settings (game +0xE618).
    pub leaderboard: Leaderboard,
    /// Each player's mission objectives string (game +0xE5D4).
    pub mission_objectives: [u32; PLAYERS],
    /// The locations (game +0xEB70), as the map placed them; empty in melee, where they are
    /// zero.
    pub locations: Box<[Location]>,
    /// The map's unit properties (`UPRP`, 64 records of 20 bytes) Create Unit with Properties
    /// applies; empty in melee.
    pub unit_properties: Box<[[u8; 20]]>,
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
            program: program::melee_program(),
            lists: Default::default(),
            started_active: [false; 8],
            all_units_cache: vec![[0; PLAYERS]; units::COUNT].into_boxed_slice(),
            completed_units_cache: vec![[0; PLAYERS]; units::COUNT].into_boxed_slice(),
            category_cache: [[0; PLAYERS]; 6],
            cache: CountCache::Stale,
            wait_active: [false; 8],
            wait_timers: [0; 8],
            frame_ms: FRAME_MS[6],
            switches: [0; 8],
            countdown: 0,
            countdown_paused: false,
            custom_score: [0; PLAYERS],
            // Computer players count on the leaderboard from the start.
            leaderboard: Leaderboard {
                computers: 1,
                ..Default::default()
            },
            mission_objectives: [0; PLAYERS],
            locations: Box::default(),
            unit_properties: Box::default(),
        }
    }
}

/// A frame's milliseconds at game speed `speed` (the fastest past the table), as a live game
/// at that speed counts its trigger waits down.
pub fn frame_ms(speed: u8) -> u32 {
    FRAME_MS[usize::from(speed.min(6))]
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
    ///which runs earlier, before `init_unit_data`: in a shared control game its
    /// walk reads the main-player table before ShieldBattery restores it, as the replay's start
    /// leaves it, all zero, so only player 0 can be flagged (`live-vs-replay.md` 3.2 item 1;
    /// witnessed in `sbteam-full`).
    pub(crate) fn initialize_melee_triggers(&mut self) {
        let active = self.trigger_players_mask();
        self.set_started_active(active);
        self.triggers.program = program::melee_program();
        for p in 0..8 {
            self.triggers.lists[p].clear();
            if active[p] {
                self.triggers.lists[p]
                    .extend([0, 1].map(|b| TriggerCopy::of(&self.triggers.program, b)));
            }
        }
    }

    /// The trigger-active flags alone, for a game that loads no trigger file (map default, High
    /// Score, a victory condition above 7): `initialize_trigger_runtime` sets them whatever the
    /// victory condition (witnessed: `scn-victory-none`).
    pub(crate) fn initialize_trigger_runtime(&mut self) {
        let active = self.trigger_players_mask();
        self.set_started_active(active);
    }

    /// The trigger-active flags of `initialize_trigger_runtime`, set before
    /// `init_unit_data` from the players walked then: in a shared control game the walk reads
    /// the main-player table before ShieldBattery restores it, as the replay's start leaves it,
    /// all zero, so only player 0 can be flagged (`live-vs-replay.md` 3.2 item 1).
    fn set_started_active(&mut self, active: [bool; 8]) {
        let started = if self.play.shared_control() {
            core::array::from_fn(|p| p == 0 && self.player_is_active(0))
        } else {
            active
        };
        self.triggers.started_active = started;
    }

    /// A Use Map Settings game's triggers: the map's `TRIG` records distributed in file order
    /// (`distribute_chk_trigger_to_players`): a copy for each active player
    /// whose byte is set among the record's players 0 to 7, for every active player when byte
    /// 17 is set, and for the active players of force `k - 17` when byte 18 to 21 is. Copies go
    /// to the list's head and run from its tail, so each list runs in file order. Also the
    /// map's locations and the game speed the waits count by.
    ///
    /// A copy takes its execution flags, current action and actions' flag 1 from its own
    /// record, and refers to the first record equal to it under `record_key`: after the copy is
    /// made nothing else of a record is read, so records equal under the key are one record, and
    /// a copy imported from a game dump (which keeps only its record's contents) finds the same
    /// index (`map-settings.md` 3 step 5).
    pub(crate) fn distribute_map_triggers(&mut self, ums: &crate::setup::ums::UmsSetup) {
        self.distribute_triggers(ums.triggers.clone());
        self.triggers.locations = ums.locations.to_vec().into_boxed_slice();
        self.triggers.unit_properties = ums.unit_properties.to_vec().into_boxed_slice();
        self.triggers.frame_ms = ums.trigger_frame_ms;
    }

    /// `initialize_game_victory_triggers` for a game that does not use the map's
    /// settings and loads a victory file other than Melee.trg
    /// (`load_builtin_victory_trigger_file`): its records distributed as a map's
    /// are, by `distribute_chk_trigger_to_players`.
    pub(crate) fn initialize_victory_triggers(&mut self, name: &str) {
        let file = broodling_rules::trg::file(name).expect("the start names only baked files");
        self.distribute_triggers(program::trg_program(file));
    }

    /// The distribution both share.
    fn distribute_triggers(&mut self, program: program::Program) {
        let canonical = program::first_equal_records(&program);
        let active = self.trigger_players_mask();
        self.set_started_active(active);
        for list in &mut self.triggers.lists {
            list.clear();
        }
        for (i, body) in program.iter().enumerate() {
            let Ok(index) = u16::try_from(i) else {
                self.mark_inexact(Inexact::NonStock("more than 65535 trigger records"));
                break;
            };
            for (k, &set) in body.players.iter().enumerate() {
                if set == 0 {
                    continue;
                }
                for (p, &on) in active.iter().enumerate() {
                    let gets = match k {
                        0..=7 => p == k,
                        17 => true,
                        18..=21 => usize::from(self.players.forces[p]) == k - 17,
                        _ => false,
                    };
                    if on && gets {
                        let mut copy = TriggerCopy::of(&program, index);
                        copy.body = canonical[i];
                        self.triggers.lists[p].push(copy);
                    }
                }
            }
        }
        self.triggers.program = program;
        self.mark_none_at_most();
    }

    /// The "at most" form of Command or Bring of None (unit 228) in a condition some list can
    /// test (enabled, before the record's first type 0), for a player or group that counts (not
    /// 12, 22 to 25 or past 26) and, for Bring, a location: the engine has no value for it, so
    /// the start marks the run.
    fn mark_none_at_most(&mut self) {
        let t = &self.triggers;
        let counts = |c: &program::Condition| {
            let player = c.player < 12 || (13..=21).contains(&c.player) || c.player == 26;
            let located = c.condition == 2 || c.location as u8 != 0;
            matches!(c.condition, 2 | 3)
                && c.comparison == 1
                && c.unit_id == 228
                && player
                && located
        };
        let held = t.lists.iter().flatten().any(|copy| {
            let conditions = &t.program[usize::from(copy.body)].conditions;
            conditions
                .iter()
                .filter(|c| c.flags & 0x2 == 0)
                .take_while(|c| c.condition != 0)
                .any(counts)
        });
        if held {
            self.mark_inexact(Inexact::NonStock("Command or Bring of None at most"));
        }
    }

    /// The players `next_active_player_id` walks, in its order: slots 0 to 7, or
    /// in a shared control game (`is_multiplayer` and a team count) the main-player table, so
    /// that only main players get triggers, count as opponents and are resolved
    /// (`live-vs-replay.md` B7).
    fn trigger_players(&self) -> impl Iterator<Item = usize> + '_ {
        let team = self.play.shared_control();
        let slots = (0..8).filter(move |_| !team);
        let mains = (self.shared_control.main_players.into_iter())
            .filter(move |_| team)
            .map(usize::from)
            .filter(|&p| p < 8);
        slots.chain(mains).filter(|&p| self.player_is_active(p))
    }

    /// [`Self::trigger_players`] in order, as an array and its length.
    fn trigger_player_order(&self) -> ([usize; 8], usize) {
        let mut order = [0usize; 8];
        let mut n = 0;
        for p in self.trigger_players() {
            if n < order.len() {
                order[n] = p;
                n += 1;
            }
        }
        (order, n)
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

    /// `step_triggers` with `update_trigger_timers_and_leaderboard`:
    ///the waits, the leaderboard timer, the elapsed-time tick with the
    /// countdown, then the execution timer. A wait or countdown that ends sets the execution
    /// timer to 1, so the lists run on the next frame. The game's result-check countdown at the
    /// start runs only outside a replay and drives only the client's end-of-game dialog
    /// (`Triggers::result_check_timer`), so it is not counted here.
    pub fn step_triggers(&mut self) {
        let t = &mut self.triggers;
        let dt = t.frame_ms;
        for p in 0..8 {
            if !t.wait_active[p] || t.wait_timers[p] == ENDLESS_WAIT {
                continue;
            }
            if t.wait_timers[p] > dt {
                t.wait_timers[p] -= dt;
            } else {
                t.wait_active[p] = false;
                t.wait_timers[p] = 0;
                t.execution_timer = 1;
            }
        }
        tick(&mut t.leaderboard_timer);
        if tick(&mut t.tick_timer) {
            t.elapsed_seconds = t.elapsed_seconds.wrapping_add(1);
            if t.countdown != 0 && !t.countdown_paused {
                t.countdown -= 1;
                if t.countdown == 0 {
                    t.execution_timer = 1;
                }
            }
        }
        let read = t.execution_timer;
        t.execution_timer = read.wrapping_sub(1);
        if read == 0 {
            t.execution_timer = TRIGGER_PERIOD;
            self.run_triggers();
        }
    }

    /// One trigger run: the states cleared, each active player's list, then the resolution if
    /// any list ran.
    fn run_triggers(&mut self) {
        self.triggers.victory_states = [0; 8];
        self.triggers.cache = CountCache::Stale;
        let mut ran = false;
        let (order, n) = self.trigger_player_order();
        // The records outlive the run; holding them here costs a reference count, not a copy.
        let program = self.triggers.program.clone();
        for &p in &order[..n] {
            self.triggers.current_player = p as u8;
            if self.triggers.lists[p].is_empty() {
                continue;
            }
            ran = true;
            let mut i = 0;
            while i < self.triggers.lists[p].len() {
                self.run_trigger(&program, p, i);
                i += 1;
            }
        }
        self.triggers.current_player = NO_PLAYER;
        if ran {
            self.resolve_victory_states();
        }
    }

    /// `update_trigger_victory_states`.
    ///
    /// Outside multiplayer it first applies the result cheats to the local player
    /// (`local_player_id`, [`crate::setup::GameSetup::replay_local_player`]): There Is No Cow
    /// Level gives it 3, else Game Over Man 2, and Staying Alive then takes a 2 or more back to
    /// 0. When any active player's state is 3 or more, each active player at 0 gets 2, and that
    /// forced defeat of the local player sets the result-check timer to 45. A
    /// Victory in the same run has already set it, but a state of 4 from a trigger that ignores
    /// Defeat forces the others with no action writing the timer. The trigger lists of the
    /// players whose state is not 0 or 4 are freed only in multiplayer (`is_multiplayer`), which
    /// stock playback is not: a winner keeps its list there (witnessed: anthem-f14195 frame
    /// 14232, fs2v2-f10745 10791, polestar-f14495 14542).
    fn resolve_victory_states(&mut self) {
        let active = self.trigger_players_mask();
        let mut state = self.triggers.victory_states;
        if !self.play.multiplayer {
            use crate::cheats::bit;
            let results = bit::NO_COW_LEVEL | bit::GAME_OVER_MAN | bit::STAYING_ALIVE;
            match self.play.local_player.map(usize::from) {
                Some(local) => {
                    if self.cheat(bit::NO_COW_LEVEL) {
                        state[local] = 3;
                    } else if self.cheat(bit::GAME_OVER_MAN) {
                        state[local] = 2;
                    }
                    if self.cheat(bit::STAYING_ALIVE) && state[local] >= 2 {
                        state[local] = 0;
                    }
                }
                None if self.cheat(results) => {
                    self.mark_inexact(Inexact::Unsupported(
                        "a result cheat with the local player unknown",
                    ));
                }
                None => {}
            }
        }
        if (0..8).any(|p| active[p] && state[p] >= 3) {
            for p in 0..8 {
                if active[p] && state[p] == 0 {
                    state[p] = 2;
                    self.local_forced_defeat(p);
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
                    self.triggers.lists[p].clear();
                }
            }
        }
    }

    /// The result-check timer at player `p`'s forced defeat: 45 when `p` is the local player.
    /// Live, each client writes its own, which no synced state reads. In a replay whose local
    /// player the engine cannot tell, the run is inexact only if the write could change the
    /// timer.
    fn local_forced_defeat(&mut self, p: usize) {
        let delay = actions::RESULT_CHECK_DELAY;
        match self.play.local_player {
            Some(local) if usize::from(local) == p => self.triggers.result_check_timer = delay,
            None if self.play.replay && self.triggers.result_check_timer != delay => {
                self.mark_inexact(Inexact::Unsupported(
                    "a forced defeat with the local player unknown",
                ));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
