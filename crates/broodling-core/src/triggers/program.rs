//! Triggers as data: the records a game's trigger lists copy (`TRIG`, or Melee.trg for a melee
//! game), shared by every copy, and the state each copy keeps (`death.md` 1.10, `map-init.md`
//! 3.10).

use std::sync::Arc;

/// Conditions and actions a trigger record holds.
pub const CONDITIONS: usize = 16;
pub const ACTIONS: usize = 64;
/// The size of one `TRIG` record.
pub const RECORD_SIZE: usize = 2400;

/// One condition (20 bytes, the `TRIG` layout).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Condition {
    pub location: u32,
    pub player: u32,
    pub amount: u32,
    pub unit_id: u16,
    pub comparison: u8,
    /// The condition type; 0 ends the list.
    pub condition: u8,
    /// Resource, score or switch type.
    pub kind: u8,
    pub flags: u8,
    pub mask: u16,
}

/// One action (32 bytes, the `TRIG` layout).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Action {
    pub location: u32,
    pub string: u32,
    pub sound: u32,
    pub time: u32,
    pub player: u32,
    /// Destination player, location, unit property or number.
    pub param: u32,
    pub unit_id: u16,
    /// The action type; 0 ends the list.
    pub action: u8,
    /// Unit count, switch action, order or modifier.
    pub modifier: u8,
    pub flags: u8,
    pub padding: u8,
    pub mask: u16,
}

/// A trigger as its record gives it: everything a copy shares with the others.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TriggerBody {
    pub conditions: [Condition; CONDITIONS],
    pub actions: [Action; ACTIONS],
    /// The execution flags the record starts with.
    pub flags: u32,
    /// Which players run it: 0 to 7 a player, 17 every active player, 18 to 21 a force.
    pub players: [u8; 27],
    /// The record's current action, normally 0.
    pub current_action: u8,
}

impl TriggerBody {
    /// Decodes one `TRIG` record.
    pub fn decode(r: &[u8; RECORD_SIZE]) -> Self {
        let u16_at = |at: usize| u16::from_le_bytes([r[at], r[at + 1]]);
        let u32_at = |at: usize| u32::from_le_bytes([r[at], r[at + 1], r[at + 2], r[at + 3]]);
        let conditions = core::array::from_fn(|i| {
            let b = i * 20;
            Condition {
                location: u32_at(b),
                player: u32_at(b + 4),
                amount: u32_at(b + 8),
                unit_id: u16_at(b + 12),
                comparison: r[b + 14],
                condition: r[b + 15],
                kind: r[b + 16],
                flags: r[b + 17],
                mask: u16_at(b + 18),
            }
        });
        let actions = core::array::from_fn(|i| {
            let b = 320 + i * 32;
            Action {
                location: u32_at(b),
                string: u32_at(b + 4),
                sound: u32_at(b + 8),
                time: u32_at(b + 12),
                player: u32_at(b + 16),
                param: u32_at(b + 20),
                unit_id: u16_at(b + 24),
                action: r[b + 26],
                modifier: r[b + 27],
                flags: r[b + 28],
                padding: r[b + 29],
                mask: u16_at(b + 30),
            }
        });
        Self {
            conditions,
            actions,
            flags: u32_at(2368),
            players: core::array::from_fn(|i| r[2372 + i]),
            current_action: r[2399],
        }
    }
}

impl TriggerBody {
    /// Whether `other` is the same record, as a copy of either shows it: the conditions,
    /// actions and players, with each action's flag 1 ("wait started", run state) left out.
    pub fn same_record(&self, other: &Self) -> bool {
        self.record_key() == other.record_key()
    }

    /// The record with what a copy changes cleared: the execution flags, the current action
    /// and each action's flag 1. Two bodies are the same record when their keys are equal.
    pub fn record_key(&self) -> Self {
        Self {
            conditions: self.conditions,
            actions: self.actions.map(|a| Action {
                flags: a.flags & !1,
                ..a
            }),
            flags: 0,
            players: self.players,
            current_action: 0,
        }
    }
}

/// For each record, the index of the first record equal to it under [`TriggerBody::record_key`]
/// (its own when it has no earlier twin).
pub fn first_equal_records(program: &[TriggerBody]) -> Vec<u16> {
    let mut first = std::collections::BTreeMap::new();
    program
        .iter()
        .enumerate()
        .map(|(i, b)| *first.entry(b.record_key()).or_insert(i as u16))
        .collect()
}

/// Every trigger record of a game, in file order; copies refer to them by index.
pub type Program = Arc<[TriggerBody]>;

/// One trigger on a player's list: which record it copies, and what running it has written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TriggerCopy {
    /// The record's index in the game's [`Program`].
    pub body: u16,
    /// The execution flags (`trigger_flags`).
    pub flags: u32,
    /// The action a running trigger resumes at; 64 once its actions are done.
    pub current_action: u8,
    /// Each action's flag 1, "wait started", bit `i` for action `i`: a Wait or another waiting
    /// action sets its own when it starts and clears it when it completes. A copy starts with
    /// the record's.
    pub started: u64,
}

impl TriggerCopy {
    /// A fresh copy of `program[body]`.
    pub fn of(program: &[TriggerBody], body: u16) -> Self {
        let b = &program[usize::from(body)];
        Self {
            body,
            flags: b.flags,
            current_action: b.current_action,
            started: b
                .actions
                .iter()
                .enumerate()
                .fold(0, |m, (i, a)| m | (u64::from(a.flags & 1) << i)),
        }
    }
}

/// A victory trigger file's records (`broodling_rules::trg`), in file order.
pub fn trg_program(file: &broodling_rules::trg::TrgFile) -> Program {
    let body = |r: &broodling_rules::trg::TrgRecord| {
        let mut conditions = [Condition::default(); CONDITIONS];
        for c in r.conditions {
            conditions[usize::from(c.index)] = Condition {
                location: c.location,
                player: c.player,
                amount: c.amount,
                unit_id: c.unit_id,
                comparison: c.comparison,
                condition: c.condition,
                kind: c.kind,
                flags: c.flags,
                mask: c.mask,
            };
        }
        let mut actions = [Action::default(); ACTIONS];
        for a in r.actions {
            actions[usize::from(a.index)] = Action {
                location: a.location,
                string: a.string,
                sound: a.sound,
                time: a.time,
                player: a.player,
                param: a.param,
                unit_id: a.unit_id,
                action: a.action,
                modifier: a.modifier,
                flags: a.flags,
                padding: a.padding,
                mask: a.mask,
            };
        }
        TriggerBody {
            conditions,
            actions,
            flags: r.flags,
            players: r.players,
            current_action: r.current_action,
        }
    };
    file.records.iter().map(body).collect()
}

/// Melee.trg's two records (`map-init.md` 3.10): "Current Player commands at most 0 Buildings:
/// Defeat" then "Current Player has at most 0 Opponents: Victory", both for All Players.
pub fn melee_program() -> Program {
    let all_players = {
        let mut p = [0u8; 27];
        p[17] = 1;
        p
    };
    let record = |condition: Condition, action: Action| {
        let mut conditions = [Condition::default(); CONDITIONS];
        conditions[0] = condition;
        let mut actions = [Action::default(); ACTIONS];
        actions[0] = action;
        TriggerBody {
            conditions,
            actions,
            flags: 0,
            players: all_players,
            current_action: 0,
        }
    };
    let defeat = record(
        Condition {
            player: 13,
            unit_id: 231,
            comparison: 1,
            condition: 2,
            ..Default::default()
        },
        Action {
            action: 2,
            ..Default::default()
        },
    );
    let victory = record(
        Condition {
            player: 13,
            comparison: 1,
            condition: 14,
            ..Default::default()
        },
        Action {
            action: 1,
            ..Default::default()
        },
    );
    Arc::from(vec![defeat, victory])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_baked_melee_file_is_the_two_records() {
        let file = broodling_rules::trg::file("melee.trg").expect("melee.trg is baked");
        assert_eq!(trg_program(file), melee_program());
    }

    #[test]
    fn every_victory_file_is_baked() {
        for name in [
            "ctf.trg",
            "suddendeath.trg",
            "greed2500.trg",
            "slaughter60.trg",
        ] {
            assert!(broodling_rules::trg::file(name).is_some(), "{name}");
        }
    }
}
