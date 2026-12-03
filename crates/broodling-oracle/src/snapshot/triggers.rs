//! The trigger step's state (`death.md` 1.9-1.11, `map-init.md` 3.10): its timers, the per-player
//! flags and wait timers, each player's trigger list with every trigger in it, and the unit-count
//! caches the conditions read. Offsets and evidence: the `trigger_*` fields of
//! [`Layout`](super::layout::Layout).

use super::Pools;
use super::globals::UNIT_TYPES;
use super::layout::{Layout, TRIGGER_ACTION_SIZE, TRIGGER_CONDITION_SIZE};
use crate::dump::Dump;
use crate::error::DumpError;

/// Players with a trigger list.
pub const TRIGGER_PLAYERS: usize = 8;

/// One condition (20 bytes, the CHK `TRIG` layout).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TriggerCondition {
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
    /// The trailing u16 (SC:R's mask).
    pub mask: u16,
}

/// One action (32 bytes, the CHK `TRIG` layout).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TriggerAction {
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

/// One trigger on a player's list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TriggerNode {
    pub conditions: [TriggerCondition; 16],
    pub actions: Vec<TriggerAction>,
    /// Execution flags (preserve, ignore, run state).
    pub flags: u32,
    /// Which players execute the trigger.
    pub players: [u8; 27],
    /// Index of the action a waiting trigger resumes at.
    pub current_action: u8,
}

/// The trigger step's state.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TriggerState {
    pub execution_timer: u16,
    /// The player whose triggers run (8 after a full pass).
    pub current_player: u32,
    pub elapsed_time_tick_timer: u16,
    pub result_check_timer: u16,
    pub leaderboard_refresh_timer: u16,
    /// `player_trigger_victory_states`, players 0..8.
    pub victory_states: [u8; 8],
    pub wait_active: [u8; 8],
    pub wait_timers: [u32; 8],
    /// Players whose trigger list is live.
    pub active: [u8; 8],
    /// Each player's list, in order.
    pub lists: [Vec<TriggerNode>; TRIGGER_PLAYERS],
    /// The count word of each list head.
    pub list_counts: [u32; TRIGGER_PLAYERS],
    /// `[unit type][player]` counts as of the last trigger run: all units, then completed.
    pub all_units_cache: Vec<[u32; 12]>,
    pub completed_units_cache: Vec<[u32; 12]>,
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn node(l: &Layout, b: &[u8]) -> TriggerNode {
    let cond = |i: usize| {
        let c = &b[l.trigger_conditions as usize + i * TRIGGER_CONDITION_SIZE as usize..];
        TriggerCondition {
            location: le32(c, 0),
            player: le32(c, 4),
            amount: le32(c, 8),
            unit_id: le16(c, 12),
            comparison: c[14],
            condition: c[15],
            kind: c[16],
            flags: c[17],
            mask: le16(c, 18),
        }
    };
    let action = |i: usize| {
        let a = &b[l.trigger_actions as usize + i * TRIGGER_ACTION_SIZE as usize..];
        TriggerAction {
            location: le32(a, 0),
            string: le32(a, 4),
            sound: le32(a, 8),
            time: le32(a, 12),
            player: le32(a, 16),
            param: le32(a, 20),
            unit_id: le16(a, 24),
            action: a[26],
            modifier: a[27],
            flags: a[28],
            padding: a[29],
            mask: le16(a, 30),
        }
    };
    let players = l.trigger_players as usize;
    TriggerNode {
        conditions: std::array::from_fn(cond),
        actions: (0..64).map(action).collect(),
        flags: le32(b, l.trigger_flags as usize),
        players: std::array::from_fn(|i| b[players + i]),
        current_action: b[players + 27],
    }
}

/// Walk one player's circular list: `first` at head +0, nodes linked `next` at +0, back to the
/// head's own address.
fn list(d: &Dump, l: &Layout, head_addr: u64, what: &str) -> Result<Vec<TriggerNode>, DumpError> {
    let mut out = Vec::new();
    let mut cur = d.word_abs(head_addr)?;
    while cur != head_addr {
        if cur == 0 || out.len() > 1 << 16 {
            return Err(DumpError::ListCycle { what: what.into() });
        }
        let bytes = d.read_abs(cur, l.trigger_node_size)?;
        out.push(node(l, &bytes));
        cur = d.word_abs(cur)?;
    }
    Ok(out)
}

pub(super) fn read(p: &Pools<'_>) -> Result<TriggerState, DumpError> {
    let d = p.dump;
    let range = |name: &str| d.only(name).and_then(|r| d.bytes(r));
    let u16_of = |name: &str| range(name).map(|b| le16(b, 0));
    let eight = |name: &str| -> Result<[u8; 8], DumpError> {
        let b = d.read(d.only(name)?, 0, 8)?;
        Ok(std::array::from_fn(|i| b[i]))
    };
    let l = p.layout;
    let heads = d.only("player_trigger_lists")?;
    let mut lists: [Vec<TriggerNode>; TRIGGER_PLAYERS] = Default::default();
    let mut list_counts = [0; TRIGGER_PLAYERS];
    for (i, (nodes, count)) in lists.iter_mut().zip(&mut list_counts).enumerate() {
        let at = i as u32 * l.trigger_list_head;
        *nodes = list(
            d,
            l,
            heads.start() + u64::from(at),
            &format!("player {i} triggers"),
        )?;
        *count = d.u32_at(heads, at + l.trigger_list_count)?;
    }
    let waits = d.read(d.only("player_trigger_wait_timers")?, 0, 32)?;
    let cache = |name: &str| -> Result<Vec<[u32; 12]>, DumpError> {
        Ok(d.read(d.only(name)?, 0, (UNIT_TYPES * 48) as u32)?
            .as_chunks::<48>()
            .0
            .iter()
            .map(|c| std::array::from_fn(|i| le32(c, 4 * i)))
            .collect())
    };
    Ok(TriggerState {
        execution_timer: u16_of("trigger_execution_timer")?,
        current_player: d.u32_at(d.only("trigger_current_player")?, 0)?,
        elapsed_time_tick_timer: u16_of("trigger_elapsed_time_tick_timer")?,
        result_check_timer: u16_of("trigger_result_check_timer")?,
        leaderboard_refresh_timer: u16_of("leaderboard_refresh_timer")?,
        victory_states: eight("player_trigger_victory_states")?,
        wait_active: eight("player_trigger_wait_active_flags")?,
        wait_timers: std::array::from_fn(|i| le32(waits, 4 * i)),
        active: eight("player_trigger_active_flags")?,
        lists,
        list_counts,
        all_units_cache: cache("trigger_all_units_cache")?,
        completed_units_cache: cache("trigger_completed_units_cache")?,
    })
}
