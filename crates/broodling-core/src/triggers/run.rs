//! One trigger of `execute_player_triggers`: its conditions, then its actions
//! from the one it stopped at.

use super::program::{ACTIONS, TriggerBody, TriggerCopy};
use super::trigger_flags as f;
use crate::game::Game;

/// A condition's "disabled" flag (+0x11).
const CONDITION_DISABLED: u8 = 0x2;
/// An action's "disabled" flag (+0x1C).
const ACTION_DISABLED: u8 = 0x2;
/// Condition types past the table.
const CONDITION_TYPES: u8 = 24;
/// Action types past the table, which complete without running.
const ACTION_TYPES: u8 = 60;

impl Game {
    /// Runs copy `i` of player `p`'s list.
    ///
    /// A done trigger is skipped. One not running tests its conditions in order: a disabled
    /// one is skipped, type 0 ends them, and a type past the table or a false one fails the
    /// trigger, which is left as it was. Then the trigger runs from its current action: a
    /// disabled action is passed over, type 0 ends the actions, and an action that does not
    /// complete (a wait, or a Defeat while the player's state is 3 or 4) stops the trigger
    /// there, running, to resume at the next run. Done, a preserved trigger is rearmed and any
    /// other is disabled.
    pub(super) fn run_trigger(&mut self, program: &[TriggerBody], p: usize, i: usize) {
        let Some(&copy) = self.triggers.lists[p].get(i) else {
            return;
        };
        let mut t = copy;
        if t.flags & f::DISABLED != 0 {
            return;
        }
        let body = &program[usize::from(t.body)];
        if t.flags & f::RUNNING == 0 {
            for c in &body.conditions {
                if c.flags & CONDITION_DISABLED != 0 {
                    continue;
                }
                if c.condition == 0 {
                    break;
                }
                if c.condition >= CONDITION_TYPES || !self.trigger_condition(c, p) {
                    return;
                }
            }
            t.current_action = 0;
        }
        t.flags |= f::RUNNING;
        if t.flags & f::IGNORE_DEFEAT != 0 {
            self.triggers.victory_states[p] = 4;
        }
        let done = loop {
            let ca = t.current_action;
            if usize::from(ca) >= ACTIONS {
                break true;
            }
            let a = &body.actions[usize::from(ca)];
            if a.flags & ACTION_DISABLED != 0 {
                t.current_action += 1;
                continue;
            }
            if a.action == 0 {
                t.current_action = ACTIONS as u8;
                break true;
            }
            if a.action < ACTION_TYPES && !self.trigger_action(a, p, &mut t) {
                break false;
            }
            t.current_action += 1;
        };
        if done {
            if t.flags & f::PRESERVE == 0 {
                t.flags |= f::DISABLED;
            } else {
                t.current_action = 0;
                t.flags &= !f::REARM_CLEARS;
            }
        }
        if let Some(slot) = self.triggers.lists[p].get_mut(i) {
            *slot = t;
        }
    }
}

/// The current action's flag 1 on a copy.
pub(super) fn started(t: &TriggerCopy) -> bool {
    t.started & (1 << t.current_action) != 0
}

/// Sets or clears the current action's flag 1 on a copy.
pub(super) fn set_started(t: &mut TriggerCopy, on: bool) {
    let bit = 1u64 << t.current_action;
    if on {
        t.started |= bit;
    } else {
        t.started &= !bit;
    }
}
