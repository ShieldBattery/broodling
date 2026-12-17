//! Per-player selections, hotkey groups and the selection history (`commands.md` 3).
//!
//! A selection is a compacted prefix of up to 12 units, in the order every command walks it. The
//! 18 groups of each player hold unit tags, not units, so a dead unit's tag stays until a recall
//! or add drops it. Groups 10 to 17 are the selection history, chosen by a stamp per group.

use crate::game::Game;
use crate::list::Slot;
use crate::ruleset::LogicFix;
use crate::sprite::sprite_flags;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// Units a selection or group holds.
pub const SELECTION_SIZE: usize = 12;
/// Players with a selection.
const SELECTING_PLAYERS: usize = 8;
/// Hotkey groups per player: ten number keys and eight history groups.
pub const GROUPS: usize = 18;
/// The first history group.
const HISTORY: usize = 10;
/// The Nuclear Missile, which Select skips.
const NUCLEAR_MISSILE: u16 = 0x0e;

/// Every player's selection, hotkey groups and history stamps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selections {
    /// Indexed by `unique_command_user`; a prefix of non-empty slots.
    pub units: [[Slot; SELECTION_SIZE]; SELECTING_PLAYERS],
    /// Group `g` of player `p` at `p * 18 + g`, as the game's flat array (group 18 of one player
    /// is the next player's group 0).
    pub groups: [[u32; SELECTION_SIZE]; SELECTING_PLAYERS * GROUPS],
    /// `selection_hotkey_last_used_frames`: one stamp per history group.
    pub stamps: [[u16; 8]; SELECTING_PLAYERS],
}

impl Default for Selections {
    fn default() -> Self {
        Self {
            units: [[Slot::NONE; SELECTION_SIZE]; SELECTING_PLAYERS],
            groups: [[0; SELECTION_SIZE]; SELECTING_PLAYERS * GROUPS],
            stamps: [[0; 8]; SELECTING_PLAYERS],
        }
    }
}

impl Selections {
    /// The number of units in a selection.
    pub fn len(&self, player: u8) -> usize {
        self.units[usize::from(player)]
            .iter()
            .take_while(|s| s.is_some())
            .count()
    }

    /// `remove_unit_from_player_selection_array`: later slots move down. Returns the size left.
    fn remove(&mut self, player: usize, unit: Slot) -> usize {
        let sel = &mut self.units[player];
        if let Some(i) = sel.iter().position(|&s| s == unit) {
            sel.copy_within(i + 1.., i);
            sel[SELECTION_SIZE - 1] = Slot::NONE;
        }
        sel.iter().take_while(|s| s.is_some()).count()
    }

    /// `remove_from_selections`: out of every selection.
    pub fn remove_everywhere(&mut self, unit: Slot) {
        for p in 0..SELECTING_PLAYERS {
            self.remove(p, unit);
        }
    }

    /// The history group with the smallest stamp, scanning 7 down to 0 with a strict `<`.
    fn oldest_history_slot(&self, player: usize) -> usize {
        let mut best = 7;
        let mut low = u16::MAX;
        for s in (0..8).rev() {
            if self.stamps[player][s] < low {
                low = self.stamps[player][s];
                best = s;
            }
        }
        best
    }
}

/// The number of leading non-zero tags of a group.
fn group_len(group: &[u32; SELECTION_SIZE]) -> usize {
    group.iter().take_while(|&&t| t != 0).count()
}

impl Game {
    /// `unit_from_unique_id` (`commands.md` 2.2): the unit a tag names, if it is
    /// not removed and not dying.
    pub fn unit_from_command_tag(&self, tag: u32) -> Option<Slot> {
        if tag == 0 {
            return None;
        }
        let shift = crate::command::tag_shift(self.units.pool.capacity());
        let index = (tag & ((1 << shift) - 1)) as usize;
        if index == 0 || index > self.units.records.len() {
            return None;
        }
        let slot = Slot::new(index - 1);
        let u = &self.units[slot];
        let dying = u.order.0 == 0 && u.order_state == 1;
        let matches = u32::from(self.units.pool.counter(slot)) == tag >> shift;
        (matches && u.flingy.sprite.is_some() && !dying).then_some(slot)
    }

    /// The command tag of a unit.
    fn command_tag(&self, unit: Slot) -> u32 {
        self.units.pool.tag_of(unit).raw()
    }

    /// `unit_is_hidden`: sprite flag 0x20.
    fn selection_hidden(&self, unit: Slot) -> bool {
        let s = self.units[unit].flingy.sprite;
        s.is_none() || self.sprites[s].flags & sprite_flags::HIDDEN != 0
    }

    /// `unit_can_be_group_selected`.
    pub(crate) fn can_be_group_selected(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        let flags = units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()];
        let e = &u.effects;
        !(flags & (special_ability::BUILDING | special_ability::SINGLE_ENTITY) != 0
            || u.status_flags & status::DISABLED != 0
            || e.lockdown != 0
            || e.stasis != 0
            || e.maelstrom != 0
            || matches!(
                u.unit_id.0,
                0xcb..=0xd5 | 0x0d | 0x24 | 0x59 | 0x5a | 0x5d..=0x60 | 0xca | 0x69
            ))
    }

    /// `add_unit_to_player_selection` with the Select rules (`commands.md` 3.2): slot 0 takes
    /// any visible unit, later slots only the player's group-selectable ones.
    fn try_select(&mut self, player: u8, unit: Slot, slot: usize) -> bool {
        if slot >= SELECTION_SIZE || self.selection_hidden(unit) {
            return false;
        }
        if slot >= 1
            && (!self.can_be_group_selected(unit) || self.units[unit].player != self.command_user)
        {
            return false;
        }
        self.selections.units[usize::from(player)][slot] = unit;
        true
    }

    /// Add each resolved tag from `slot` on, with the duplicate and Nuclear Missile tests.
    fn add_tags(&mut self, player: u8, tags: &[u32], mut slot: usize) -> usize {
        for &tag in tags {
            let Some(u) = self.unit_from_command_tag(tag) else {
                continue;
            };
            let sel = &self.selections.units[usize::from(player)];
            if sel.contains(&u) || self.units[u].unit_id.0 == NUCLEAR_MISSILE {
                continue;
            }
            if self.try_select(player, u, slot) {
                slot += 1;
            }
        }
        slot
    }

    /// Select (0x09, 0x63).
    pub(crate) fn command_select(&mut self, player: u8, tags: &[u32], stamp: u16) {
        if tags.len() > SELECTION_SIZE || usize::from(player) >= SELECTING_PLAYERS {
            return;
        }
        self.selections.units[usize::from(player)] = [Slot::NONE; SELECTION_SIZE];
        if self.add_tags(player, tags, 0) > 1 {
            self.record_selection_history(player, stamp);
        }
    }

    /// Shift select (0x0a, 0x64).
    pub(crate) fn command_select_add(&mut self, player: u8, tags: &[u32], stamp: u16) {
        if tags.len() > SELECTION_SIZE || usize::from(player) >= SELECTING_PLAYERS {
            return;
        }
        let start = self.selections.len(player);
        if start + tags.len() > SELECTION_SIZE {
            return;
        }
        self.add_tags(player, tags, start);
        if self.selections.len(player) > 1 {
            self.record_selection_history(player, stamp);
        }
    }

    /// Shift deselect (0x0b, 0x65).
    pub(crate) fn command_select_remove(&mut self, player: u8, tags: &[u32], stamp: u16) {
        if tags.len() > SELECTION_SIZE || usize::from(player) >= SELECTING_PLAYERS {
            return;
        }
        let mut last = None;
        for &tag in tags {
            if let Some(u) = self.unit_from_command_tag(tag) {
                last = Some(self.selections.remove(usize::from(player), u));
            }
        }
        if last.is_some_and(|n| n > 1) {
            self.record_selection_history(player, stamp);
        }
    }

    /// `record_selection_history_snapshot`.
    fn record_selection_history(&mut self, player: u8, stamp: u16) {
        let p = usize::from(player);
        let s = self.selections.oldest_history_slot(p);
        let mut group = [0; SELECTION_SIZE];
        let owned = self.selections.units[p]
            .iter()
            .take_while(|s| s.is_some() && self.units[**s].player == self.command_user);
        for (g, &u) in group.iter_mut().zip(owned) {
            *g = self.command_tag(u);
        }
        self.selections.groups[p * GROUPS + HISTORY + s] = group;
        self.selections.stamps[p][s] = stamp;
    }

    /// Hotkey (0x13) with operation 0 (assign), 1 (recall) or 2 (add).
    pub(crate) fn command_hotkey(&mut self, player: u8, op: u8, group: u8, stamp: u16) {
        let g = usize::from(group);
        if g > GROUPS || usize::from(player) >= SELECTING_PLAYERS {
            return;
        }
        let index = usize::from(player) * GROUPS + g;
        if index >= self.selections.groups.len() {
            // Player 7's group 18 has no next player's group to address (`commands.md` 3.5).
            self.mark_inexact(crate::game::Inexact::NonStock(
                "hotkey group 18 of player 7",
            ));
            return;
        }
        match op {
            0 => self.update_hotkey(player, index, true),
            1 => self.recall_hotkey(player, index, g, stamp),
            2 => self.update_hotkey(player, index, false),
            _ => {}
        }
    }

    /// `update_selection_hotkey`. Add counts the tags it has stored so far, for
    /// the duplicate scan and the group-selectable test, and writes its next tag at that count
    /// before testing for 12: so adding to a full group writes one tag over the first tag of the
    /// next group in the array (`commands.md` 3.5).
    fn update_hotkey(&mut self, player: u8, index: usize, replace: bool) {
        if replace {
            self.selections.groups[index] = [0; SELECTION_SIZE];
        } else if let Some(first) = self.unit_from_command_tag(self.selections.groups[index][0])
            && !self.can_be_group_selected(first)
        {
            return;
        }
        let mut len = group_len(&self.selections.groups[index]);
        let sel = self.selections.units[usize::from(player)];
        for &u in sel.iter().take_while(|s| s.is_some()) {
            if self.units[u].player != self.command_user {
                break;
            }
            let tag = self.command_tag(u);
            if !replace
                && (self.selections.groups[index][..len].contains(&tag)
                    || (len != 0 && !self.can_be_group_selected(u)))
            {
                continue;
            }
            if len < SELECTION_SIZE {
                self.selections.groups[index][len] = tag;
            } else if let Some(next) = self.selections.groups.get_mut(index + 1) {
                next[0] = tag;
            }
            // Player 7's group 17 is the last, with no next group to take the tag: the groups stay
            // as they are.
            len += 1;
            if len >= SELECTION_SIZE {
                break;
            }
        }
    }

    /// `recall_selection_hotkey`: rewrites the group as it walks it.
    fn recall_hotkey(&mut self, player: u8, index: usize, g: usize, stamp: u16) {
        let mut group = self.selections.groups[index];
        let mut n = group_len(&group);
        if n == 0 {
            return;
        }
        let p = usize::from(player);
        self.selections.units[p] = [Slot::NONE; SELECTION_SIZE];
        let mut slot = 0;
        let mut i = 0;
        while i < n {
            let unit = self.unit_from_command_tag(group[i]).filter(|&u| {
                self.units[u].player == self.command_user
                    && !self.selection_hidden(u)
                    && (n <= 1 || self.can_be_group_selected(u))
            });
            let Some(u) = unit else {
                n -= 1;
                group[i] = group[n];
                group[n] = 0;
                continue;
            };
            if !self.selections.units[p].contains(&u) && self.try_select(player, u, slot) {
                slot += 1;
            }
            i += 1;
        }
        self.selections.groups[index] = group;
        if g >= HISTORY {
            self.selections.stamps[p][g - HISTORY] = stamp;
        } else {
            self.record_selection_history(player, stamp);
        }
    }

    /// `next_command_selected_unit` over the command's selection, the
    /// `unique_command_user`'s: the units a command's handler is given, in slot order.
    ///
    /// Under ShieldBattery's `CommandsReachOnlyOwnedUnits` the walk passes over a unit that is
    /// not `command_user`'s, after the purge has seen it. Only what the handler is given changes:
    /// the unit keeps its slot in the selection (`commands.md` 3.7).
    pub(crate) fn command_selection(&mut self) -> ([Slot; SELECTION_SIZE], usize) {
        let (sel, n) = self.selection_of(self.unique_command_user);
        if !self.logic_fix(LogicFix::CommandsReachOnlyOwnedUnits) {
            return (sel, n);
        }
        let mut owned = [Slot::NONE; SELECTION_SIZE];
        let mut k = 0;
        for &u in &sel[..n] {
            if self.units[u].player == self.command_user {
                owned[k] = u;
                k += 1;
            }
        }
        (owned, k)
    }

    /// `next_command_selected_unit` over `player`'s whole selection: removed and dying units are
    /// dropped from every selection as they are met. Returns the units in slot order.
    pub(crate) fn selection_of(&mut self, player: u8) -> ([Slot; SELECTION_SIZE], usize) {
        let p = usize::from(player).min(SELECTING_PLAYERS - 1);
        let mut i = 0;
        while i < SELECTION_SIZE {
            let u = self.selections.units[p][i];
            if u.is_none() {
                break;
            }
            let r = &self.units[u];
            if r.flingy.sprite.is_none() || (r.order.0 == 0 && r.order_state == 1) {
                self.selections.remove_everywhere(u);
                continue;
            }
            i += 1;
        }
        (self.selections.units[p], i)
    }
}

#[cfg(test)]
mod tests;
