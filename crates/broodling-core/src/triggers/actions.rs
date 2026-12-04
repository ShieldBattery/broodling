//! The action table: each action returns whether it completed; one that does not
//! (a wait still running, a Defeat or Draw while its player's state is 3 or 4) stops its
//! trigger there until the next run.

use super::program::{Action, TriggerCopy};
use super::run::{set_started, started};
use super::trigger_flags as f;
use crate::game::{Game, Inexact};
use crate::players::PLAYERS;
use crate::scores::row;
use crate::setup::player_kind;

/// `schedule_trigger_result_check_delayed`: the result-check timer a Victory,
/// Defeat or Draw sets.
const RESULT_CHECK_DELAY: u16 = 45;
/// The modifiers: set, add, subtract for numbers; set, clear, toggle, randomize for switches.
const SET_TO: u8 = 7;
const ADD: u8 = 8;
const SUBTRACT: u8 = 9;
const SET: u8 = 4;
const CLEAR: u8 = 5;
const TOGGLE: u8 = 6;
const RANDOMIZE: u8 = 11;
/// Set Countdown Timer's ceiling: 99:59:59.
const COUNTDOWN_MAX: i32 = 359_999;
/// Unit id groups Set Deaths writes the lost rows for.
const MEN: u16 = 230;
const BUILDINGS: u16 = 231;
const FACTORIES: u16 = 232;
/// The actions by id: the name an action with no arm below marks the run inexact with.
const ACTION_NAMES: [&str; 60] = [
    "action 0",
    "Victory",
    "Defeat",
    "Preserve Trigger",
    "Wait",
    "Pause Game",
    "Unpause Game",
    "Transmission",
    "Play WAV",
    "Display Text",
    "Center View",
    "Create Unit with Properties",
    "Set Mission Objectives",
    "Set Switch",
    "Set Countdown Timer",
    "Run AI Script",
    "Run AI Script at Location",
    "Leaderboard Control",
    "Leaderboard Control at Location",
    "Leaderboard Resources",
    "Leaderboard Kills",
    "Leaderboard Points",
    "Kill Unit",
    "Kill Unit at Location",
    "Remove Unit",
    "Remove Unit at Location",
    "Set Resources",
    "Set Score",
    "Minimap Ping",
    "Talking Portrait",
    "Mute Unit Speech",
    "Unmute Unit Speech",
    "Leaderboard Computer Players",
    "Leaderboard Goal Control",
    "Leaderboard Goal Control at Location",
    "Leaderboard Goal Resources",
    "Leaderboard Goal Kills",
    "Leaderboard Goal Points",
    "Move Location",
    "Move Unit",
    "Leaderboard Greed",
    "Set Next Scenario",
    "Set Doodad State",
    "Set Invincibility",
    "Create Unit",
    "Set Deaths",
    "Order",
    "Comment",
    "Give Units to Player",
    "Modify Unit Hit Points",
    "Modify Unit Energy",
    "Modify Unit Shield Points",
    "Modify Unit Resource Amount",
    "Modify Unit Hanger Count",
    "Pause Timer",
    "Unpause Timer",
    "Draw",
    "Set Alliance Status",
    "Disable Debug Mode",
    "Enable Debug Mode",
];
/// The leaderboard actions that take a location.
const LEADERBOARD_AT_LOCATION: [u8; 2] = [18, 34];
const LEADERBOARD_GREED: u8 = 40;

impl Game {
    /// One action of the table for the trigger of player `cur`, whose copy is `t`.
    pub(super) fn trigger_action(&mut self, a: &Action, cur: usize, t: &mut TriggerCopy) -> bool {
        match a.action {
            1 => self.set_trigger_state(cur, 3, false),
            2 => self.set_trigger_state(cur, 2, true),
            56 => self.set_trigger_state(cur, 5, true),
            3 => {
                t.flags |= f::PRESERVE;
                true
            }
            4 => self.trigger_wait(cur, t, a.time),
            7 => self.trigger_transmission(a, cur, t),
            10 => self.trigger_center_view(a, cur, t),
            5 | 6 => {
                // Pause and Unpause Game act only outside multiplayer, for a human.
                if !self.play.multiplayer && !self.computer_controlled(cur) {
                    self.mark_inexact(Inexact::Unsupported("a trigger pausing the game"));
                }
                true
            }
            12 => {
                self.triggers.mission_objectives[cur] = a.string;
                true
            }
            13 => {
                self.trigger_set_switch(a);
                true
            }
            14 => {
                let t = self.triggers.countdown as i32;
                let v = match a.modifier {
                    SET_TO => a.time as i32,
                    ADD => t.wrapping_add(a.time as i32),
                    SUBTRACT => t.wrapping_sub(a.time as i32),
                    _ => t,
                };
                self.triggers.countdown = v.clamp(0, COUNTDOWN_MAX) as u32;
                true
            }
            17..=21 | 33..=37 | LEADERBOARD_GREED => {
                self.trigger_leaderboard(a);
                true
            }
            26 => {
                let kind = a.unit_id as u8;
                let m = self.trigger_members(a.player, cur);
                for p in m.iter() {
                    self.trigger_resources_op(p, kind, a.modifier, a.param);
                }
                true
            }
            32 => {
                let c = &mut self.triggers.leaderboard.computers;
                match a.modifier {
                    SET => *c = 1,
                    CLEAR => *c = 0,
                    TOGGLE => *c ^= 1,
                    _ => {}
                }
                true
            }
            27 => {
                let m = self.trigger_members(a.player, cur);
                for p in m.iter() {
                    self.trigger_score_op(p, a.unit_id as u8, a.modifier, a.param);
                }
                true
            }
            45 => {
                let m = self.trigger_members(a.player, cur);
                for p in m.iter() {
                    self.trigger_deaths_op(p, a.unit_id, a.modifier, a.param);
                }
                true
            }
            54 | 55 => {
                self.triggers.countdown_paused = a.action == 54;
                true
            }
            15 => {
                self.start_ai_script(a.param, cur, None);
                true
            }
            16 => {
                if let Some(loc) = (a.location as u8).checked_sub(1) {
                    let l = self.triggers.locations.get(usize::from(loc)).copied();
                    let l = l.unwrap_or_default();
                    let r = [l.left, l.top, l.right, l.bottom].map(|v| v as i32);
                    self.start_ai_script(a.param, cur, Some(r));
                }
                true
            }
            39 => {
                self.trigger_move_unit(a, cur);
                true
            }
            46 => {
                self.trigger_order(a, cur);
                true
            }
            38 => {
                self.trigger_move_location(a, cur);
                true
            }
            43 => {
                self.trigger_set_invincibility(a, cur);
                true
            }
            42 => {
                // The first unit of the location that the owner and type take; the unit-count
                // cache is left as it is.
                if let Some(loc) = (a.location as u8).checked_sub(1)
                    && let Some(u) = self.trigger_find_unit_at(a, cur, loc)
                {
                    self.set_doodad_state(u, a.modifier);
                }
                true
            }
            22..=25 => {
                let (remove, at) = (a.action >= 24, a.action % 2 == 1);
                self.trigger_kill_units(a, cur, remove, at);
                true
            }
            48..=53 => {
                use super::unit_actions::UnitEdit;
                let edit = match a.action {
                    48 => UnitEdit::Give,
                    49 => UnitEdit::HitPoints,
                    50 => UnitEdit::Energy,
                    51 => UnitEdit::Shields,
                    52 => UnitEdit::Resources,
                    _ => UnitEdit::Hangar,
                };
                self.trigger_edit_units(a, cur, edit);
                true
            }
            11 | 44 => {
                self.trigger_create_unit(a, cur);
                true
            }
            57 => {
                self.trigger_set_alliance(a.player, a.unit_id, cur);
                self.fix_weapon_orders_for_related_targets(cur as u8);
                true
            }
            // Play WAV, Display Text, Minimap Ping, Talking Portrait, Mute and Unmute Unit
            // Speech, Comment, Disable and Enable Debug Mode: the viewer's interface only. Set
            // Next Scenario keeps the next campaign map's name, which no game step
            // reads.
            8 | 9 | 28..=31 | 41 | 47 | 58 | 59 => true,
            other => {
                let name = ACTION_NAMES.get(usize::from(other)).copied();
                self.mark_inexact(Inexact::Unsupported(name.unwrap_or("a trigger action")));
                true
            }
        }
    }

    /// `trigger_set_alliance_for_player_selector`: for each player of the group
    /// other than the current one, the current player's alliance with it becomes 1 (allied), 2
    /// (allied victory) or 0 (enemy). A non-zero status different from the player's alliance
    /// with itself then replaces every non-zero entry of its row. The current player alone,
    /// groups 22 to 25 and selectors past 26 do nothing. A group's members are tested as the
    /// walk reaches them, after the earlier members' changes.
    fn trigger_set_alliance(&mut self, sel: u32, status: u16, cur: usize) {
        if super::conditions::is_group(sel) {
            for p in self.group_candidates(sel).iter() {
                if self.in_group(sel, cur, p as usize) {
                    self.trigger_set_alliance(p, status, cur);
                }
            }
            return;
        }
        if sel >= super::conditions::selector::CURRENT {
            return;
        }
        let p = sel as usize;
        if p == cur {
            return;
        }
        let v = match status {
            1 => 1,
            2 => 2,
            _ => 0,
        };
        // The game indexes the row flat: player 12 is the next row's player 0.
        let flat = cur * PLAYERS + p;
        let a = &mut self.players.alliances;
        a[flat / PLAYERS][flat % PLAYERS] = v;
        if v != 0 && v != a[cur][cur] {
            for x in a[cur].iter_mut().filter(|x| **x != 0) {
                *x = v;
            }
        }
    }

    /// `trigger_action_victory`, `_defeat` and `_draw`: Defeat and Draw do not complete while
    /// the player's state is 3 or 4. `set_player_trigger_victory_state` writes
    /// only for a human or computer.
    fn set_trigger_state(&mut self, cur: usize, state: u8, stalls: bool) -> bool {
        if stalls && matches!(self.triggers.victory_states[cur], 3 | 4) {
            return false;
        }
        if matches!(self.players.kinds[cur], 1 | 2) {
            self.triggers.victory_states[cur] = state;
        }
        // The delayed schedule: the immediate one is for a game paused by a trigger.
        self.triggers.result_check_timer = RESULT_CHECK_DELAY;
        true
    }

    /// Wait (`trigger_action_wait`): while any wait of the player runs, it does not
    /// complete. Once its own has ended (its flag 1 set) it clears the flag and completes;
    /// otherwise it starts the player's wait and sets the flag.
    fn trigger_wait(&mut self, cur: usize, t: &mut TriggerCopy, ms: u32) -> bool {
        if self.triggers.wait_active[cur] {
            return false;
        }
        if started(t) {
            set_started(t, false);
            return true;
        }
        if t.flags & f::WAIT_CANCELED != 0 {
            return true;
        }
        self.start_trigger_wait(cur, ms);
        set_started(t, true);
        false
    }

    /// `start_player_trigger_wait`.
    fn start_trigger_wait(&mut self, cur: usize, ms: u32) {
        self.triggers.wait_active[cur] = true;
        self.triggers.wait_timers[cur] = ms;
    }

    /// Transmission: a wait of the action's time adjusted by its modifier, in
    /// multiplayer. Outside it the wait has no end but the local player's portrait timer, a
    /// wall clock, so another player's never ends and the start refuses a game where player 0,
    /// the local player of stock playback, has one. The portrait, text and unit flash are the
    /// viewer's.
    fn trigger_transmission(&mut self, a: &Action, cur: usize, t: &mut TriggerCopy) -> bool {
        if a.location as u8 == 0 || self.computer_controlled(cur) {
            return true;
        }
        if self.triggers.wait_active[cur] {
            return false;
        }
        if started(t) {
            set_started(t, false);
            return true;
        }
        if t.flags & f::WAIT_CANCELED != 0 {
            return true;
        }
        let ms = match a.modifier {
            SET_TO => a.param,
            ADD => a.time.wrapping_add(a.param),
            SUBTRACT => a.time.saturating_sub(a.param),
            _ => a.time,
        };
        set_started(t, true);
        let ms = if self.play.multiplayer {
            ms
        } else {
            if cur == 0 {
                self.mark_inexact(Inexact::Unsupported("Transmission of the local player"));
            }
            super::ENDLESS_WAIT
        };
        self.start_trigger_wait(cur, ms);
        false
    }

    /// Center View: in multiplayer it moves the viewer's screen and completes.
    /// Outside it, it waits as Transmission does, with no end: only the local player's screen
    /// arriving ends it, and the start refuses a game where that is player 0, the local player
    /// of stock playback. A game paused by a trigger also completes it.
    fn trigger_center_view(&mut self, a: &Action, cur: usize, t: &mut TriggerCopy) -> bool {
        if a.location as u8 == 0 || self.computer_controlled(cur) || self.play.multiplayer {
            return true;
        }
        if self.triggers.wait_active[cur] {
            return false;
        }
        if started(t) {
            set_started(t, false);
            return true;
        }
        if t.flags & f::WAIT_CANCELED != 0 {
            return true;
        }
        if cur == 0 {
            self.mark_inexact(Inexact::Unsupported("Center View of the local player"));
        }
        set_started(t, true);
        self.start_trigger_wait(cur, super::ENDLESS_WAIT);
        false
    }

    /// `player_type_is_computer_controlled` of the player's slot type: computer,
    /// rescuable, unused or neutral.
    fn computer_controlled(&self, p: usize) -> bool {
        matches!(
            self.players.kinds[p],
            player_kind::COMPUTER
                | player_kind::RESCUE_PASSIVE
                | player_kind::UNUSED
                | player_kind::NEUTRAL
        )
    }

    /// Set Switch: set, clear, toggle, or randomize with one draw whose bit 7
    /// sets it. A switch past 255 is ignored.
    fn trigger_set_switch(&mut self, a: &Action) {
        let n = a.param;
        if n >= 256 {
            return;
        }
        let (word, bit) = ((n >> 5) as usize, 1u32 << (n & 31));
        let set = match a.modifier {
            RANDOMIZE => self.rng.draw() & 0x80 != 0,
            SET => true,
            CLEAR => false,
            TOGGLE => self.triggers.switches[word] & bit == 0,
            _ => return,
        };
        let w = &mut self.triggers.switches[word];
        *w = if set { *w | bit } else { *w & !bit };
    }

    /// `trigger_action_update_leaderboard`: the leaderboard's settings, and a
    /// refresh on the next frame.
    fn trigger_leaderboard(&mut self, a: &Action) {
        self.triggers.leaderboard_timer = 1;
        let l = &mut self.triggers.leaderboard;
        l.kind = a.action;
        if a.action == LEADERBOARD_GREED {
            l.goal = a.param;
            l.param = 2;
            return;
        }
        if LEADERBOARD_AT_LOCATION.contains(&a.action) && a.location as u8 != 0 {
            l.location = (a.location as u8) - 1;
        }
        l.param = a.unit_id;
        l.goal = a.param;
        l.string = a.string;
    }

    /// `trigger_set_resources`, `_add_` and `_subtract_` for one player below 8: ore, gas or
    /// both. Setting also sets the cumulative count, adding adds to it, subtracting stops at 0
    /// and leaves it.
    fn trigger_resources_op(&mut self, p: u32, kind: u8, modifier: u8, amount: u32) {
        let Some(p) = usize::try_from(p).ok().filter(|&p| p < 8) else {
            return;
        };
        let pl = &mut self.players;
        let ore = matches!(kind, 0 | 2);
        let gas = matches!(kind, 1 | 2);
        let apply = |res: &mut u32, cumulative: &mut u32| match modifier {
            SET_TO => {
                *res = amount;
                *cumulative = amount;
            }
            ADD => {
                *cumulative = cumulative.wrapping_add(amount);
                *res = res.wrapping_add(amount);
            }
            SUBTRACT => *res = res.saturating_sub(amount),
            _ => {}
        };
        if ore {
            apply(&mut pl.minerals[p], &mut pl.cumulative_minerals[p]);
        }
        if gas {
            apply(&mut pl.gas[p], &mut pl.cumulative_gas[p]);
        }
    }

    /// `trigger_set_score`, `_add_` and `_subtract_` for
    /// one player below 8: units, buildings, kills, razings or custom; total spreads a quarter
    /// (rounded up) over the first four, units and buildings or kills and razings a half each.
    /// Subtracting stops at 0.
    fn trigger_score_op(&mut self, p: u32, kind: u8, modifier: u8, amount: u32) {
        let Some(p) = usize::try_from(p).ok().filter(|&p| p < 8) else {
            return;
        };
        let quarter = amount.wrapping_add(3) >> 2;
        let half = amount.wrapping_add(1) >> 1;
        let (rows, value): (&[usize], u32) = match kind {
            0 => (
                &[
                    row::UNIT_SCORE,
                    row::BUILDING_SCORE,
                    row::KILL_SCORE,
                    row::RAZING_SCORE,
                ],
                quarter,
            ),
            1 => (&[row::UNIT_SCORE], amount),
            2 => (&[row::BUILDING_SCORE], amount),
            3 => (&[row::UNIT_SCORE, row::BUILDING_SCORE], half),
            4 => (&[row::KILL_SCORE], amount),
            5 => (&[row::RAZING_SCORE], amount),
            6 => (&[row::KILL_SCORE, row::RAZING_SCORE], half),
            7 => (&[], amount),
            _ => return,
        };
        let apply = |cell: &mut u32| match modifier {
            SET_TO => *cell = value,
            ADD => *cell = cell.wrapping_add(value),
            SUBTRACT => *cell = cell.saturating_sub(value),
            _ => {}
        };
        if kind == 7 {
            apply(&mut self.triggers.custom_score[p]);
        }
        for &r in rows {
            apply(&mut self.players.scores.rows[r][p]);
        }
    }

    /// `trigger_set_deaths`, `_add_` and `_subtract_` for one player below 8: a type's deaths, or
    /// the men, building or factory lost rows; Any unit writes nothing. Subtracting stops at 0.
    fn trigger_deaths_op(&mut self, p: u32, unit: u16, modifier: u8, amount: u32) {
        let Some(p) = usize::try_from(p).ok().filter(|&p| p < 8) else {
            return;
        };
        let s = &mut self.players.scores;
        let cell = match unit {
            MEN => &mut s.rows[row::MEN_LOST][p],
            BUILDINGS => &mut s.rows[row::BUILDINGS_LOST][p],
            FACTORIES => &mut s.rows[row::FACTORIES_LOST][p],
            u if usize::from(u) < s.deaths.len() => &mut s.deaths[usize::from(u)][p],
            _ => return,
        };
        match modifier {
            SET_TO => *cell = amount,
            ADD => *cell = cell.wrapping_add(amount),
            SUBTRACT => *cell = cell.saturating_sub(amount),
            _ => {}
        }
    }
}
