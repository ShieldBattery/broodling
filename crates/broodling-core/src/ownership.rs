//! A player leaving and ownership changes (`death.md` 1.8, `commands.md` 4.13): the Leave Game
//! command, `eliminate_defeated_player`, and `set_unit_player` with what it carries across.

use crate::game::Game;
use crate::list::Slot;
use crate::live::DROPPED;
use crate::orders::id as order;
use crate::setup::{player_kind, victory};
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::{orders, units};
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;

/// The neutral player every unit of a leaving player is given to.
const NEUTRAL: u8 = 11;
/// The slot types of a player who has left: human, computer.
const LEFT_HUMAN: u8 = 0x0a;
const LEFT_COMPUTER: u8 = 0x0b;

/// The techs each unit type uses (records `[type, techs..]` walked from the last).
const TECH_USERS: [(u16, &[u8]); 23] = [
    (0x00, &[0x00]),
    (0x20, &[0x00]),
    (0x09, &[0x06, 0x07, 0x02]),
    (0x01, &[0x01, 0x0a]),
    (0x02, &[0x03]),
    (0x05, &[0x05]),
    (0x1e, &[0x05]),
    (0x08, &[0x09]),
    (0x0c, &[0x08]),
    (0x2d, &[0x0c, 0x12, 0x0d, 0x11]),
    (0x25, &[0x0b]),
    (0x26, &[0x0b]),
    (0x29, &[0x0b]),
    (0x32, &[0x0b]),
    (0x2e, &[0x0b, 0x0e, 0x0f, 0x10]),
    (0x43, &[0x17, 0x13, 0x14]),
    (0x47, &[0x15, 0x16]),
    (0x22, &[0x22, 0x18, 0x1e]),
    (0x3c, &[0x19]),
    (0x3d, &[0x1c]),
    (0x3f, &[0x1b, 0x1d, 0x1f]),
    (0x67, &[0x20]),
    (0x26, &[0x20]),
];

/// The upgrades each unit type uses (records `[type, upgrades..]`, walked from the
/// last).
const UPGRADE_USERS: [(u16, &[u8]); 25] = [
    (0x00, &[0x10]),
    (0x02, &[0x11]),
    (0x09, &[0x13]),
    (0x01, &[0x14, 0x15]),
    (0x08, &[0x16]),
    (0x0c, &[0x17]),
    (0x2a, &[0x18, 0x19, 0x1a]),
    (0x25, &[0x1b, 0x1c]),
    (0x26, &[0x1d, 0x1e]),
    (0x2d, &[0x1f]),
    (0x2e, &[0x20]),
    (0x42, &[0x21]),
    (0x41, &[0x22]),
    (0x53, &[0x23, 0x24]),
    (0x45, &[0x25]),
    (0x54, &[0x26, 0x27]),
    (0x43, &[0x28]),
    (0x46, &[0x29, 0x2a]),
    (0x48, &[0x2b]),
    (0x47, &[0x2c]),
    (0x03, &[0x36]),
    (0x27, &[0x35, 0x34]),
    (0x22, &[0x33]),
    (0x3f, &[0x31]),
    (0x3c, &[0x2f]),
];

/// The first Brood War tech and upgrade, written only in a Brood War game.
const FIRST_BW_TECH: u8 = 0x18;
const FIRST_BW_UPGRADE: u8 = 0x2e;

/// Each `(record, id)` of a type in a table, records walked from the last.
fn uses(table: &'static [(u16, &'static [u8])], ty: u16) -> impl Iterator<Item = u8> {
    table
        .iter()
        .rev()
        .filter(move |(t, _)| *t == ty)
        .flat_map(|(_, ids)| ids.iter().copied())
}

impl Game {
    /// `mark_trigger_player_departed` and `mark_trigger_player_dropped` for a player below 8: its
    /// trigger list is freed (`clear_player_trigger_list`), and a player with no result yet gets 1
    /// for reason [`DROPPED`], 2 for any other, and is eliminated.
    pub(crate) fn mark_trigger_player_departed(&mut self, player: u8, reason: u32) {
        let i = usize::from(player);
        self.triggers.lists[i].clear();
        if self.triggers.results[i] == 0 {
            self.triggers.results[i] = if reason == DROPPED { 1 } else { 2 };
            self.eliminate_defeated_player(player);
        }
    }

    /// Departs a human player from a non-`LiveGame`, non-shared-control match: clears its
    /// selection, marks its trigger result (`1` for [`DROPPED`], `2` otherwise), runs the
    /// defeated-player elimination pass, and schedules immediate trigger evaluation so victory
    /// resolves on the next step.
    pub fn depart_player(&mut self, player: u8, reason: u32) {
        debug_assert!(!self.play.shared_control());
        let p = usize::from(player);
        if p >= 8 {
            return;
        }
        self.triggers.execution_timer = 1;
        self.mark_trigger_player_departed(player, reason);
        self.selections.units[p] = [Slot::NONE; crate::select::SELECTION_SIZE];
    }

    /// Leave Game (0x57) in a replay: `handle_game_player_departure(-1, command_user, reason)`,
    /// replay side.
    ///
    /// The player marked is the command user, except in a shared control game, where it is the
    /// command user's force byte: the replay side loads it into the variable the other path then
    /// overwrites with the player (`live-vs-replay.md` 3.5). A shared control game marks it only
    /// when no connected human remains on that force. Either way the selection cleared is the
    /// command user's.
    pub(crate) fn command_leave_game(&mut self, player: u8, reason: u32) {
        let p = usize::from(player);
        let marked = if self.play.shared_control() {
            let force = self.players.forces.get(p).copied();
            force.filter(|&f| self.connected_humans_in_force(f) == 0)
        } else {
            Some(player)
        };
        if let Some(m) = marked.filter(|&m| m < 8) {
            self.mark_trigger_player_departed(m, reason);
        }
        if p < 8 {
            // `clear_player_selection`.
            self.selections.units[p] = [Slot::NONE; crate::select::SELECTION_SIZE];
        }
        if !self.play.replay {
            // In a live game this command does nothing (`live-vs-replay.md` A1): departures come
            // from Storm, through `LiveGame`'s leaves. The work above is the replay's, so it is
            // wrong here.
            self.mark_inexact(crate::game::Inexact::Unsupported("a live departure"));
        } else if self.play.dispatch == crate::setup::Dispatch::ShieldBattery {
            // ShieldBattery's replay dispatch forces the next trigger pass after a replayed
            // Leave Game, as the live departure does.
            self.triggers.execution_timer = 1;
        }
    }

    /// `count_connected_human_players_on_team`: the human slots of `force` whose
    /// Storm id is a net player in the game.
    fn connected_humans_in_force(&self, force: u8) -> usize {
        (0..8)
            .filter(|&i| {
                self.players.forces[i] == force
                    && self.players.kinds[i] == player_kind::HUMAN
                    && self.net_player_in_game(self.players.storm_ids[i])
            })
            .count()
    }

    /// `is_active_game_net_player` during playback: the viewer is the only net
    /// player in the game, at Storm id 0, so the slot that had Storm id 0 counts as connected
    /// (`live-vs-replay.md` 3.5). Only a shared control game asks.
    const fn net_player_in_game(&self, storm_id: u8) -> bool {
        storm_id == 0
    }

    /// `eliminate_defeated_player(p)`: the slot becomes a left player's (in a
    /// shared control game every slot of p's force, `live-vs-replay.md` B8), then each of p's
    /// units, from the head of its list, goes to player 11. Under the Capture the Flag and
    /// Sudden Death victory conditions they die instead: subunits and removed or
    /// dying units skipped, hidden ones included, each next unit read before acting; a powerup
    /// with a carrier goes through its carrier (`unit_remove_cargo_and_carrier_state`), anything
    /// else gets `kill_unit`.
    pub(crate) fn eliminate_defeated_player(&mut self, player: u8) {
        let p = usize::from(player);
        let leave = |kind: &mut u8| match *kind {
            player_kind::COMPUTER => *kind = LEFT_COMPUTER,
            player_kind::HUMAN => *kind = LEFT_HUMAN,
            _ => {}
        };
        if self.play.shared_control() {
            let force = self.players.forces[p];
            for i in (0..8).rev() {
                if self.players.forces[i] == force {
                    leave(&mut self.players.kinds[i]);
                }
            }
        } else {
            leave(&mut self.players.kinds[p]);
        }
        let kill = matches!(
            self.play.victory,
            victory::CAPTURE_THE_FLAG | victory::SUDDEN_DEATH
        );
        let mut cur = self.units.players[p].head();
        while let Some(unit) = cur.get() {
            cur = self.units.player_links[unit.index()].next;
            if !kill {
                self.make_unit_neutral(unit);
                continue;
            }
            let u = &self.units[unit];
            if crate::collision::is_subunit_type(u.unit_id) || self.removed_or_dying(unit) {
                continue;
            }
            let carrier = u.powerup.carrier;
            if units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::SINGLE_ENTITY != 0
                && carrier.is_some()
            {
                self.remove_cargo_and_carrier_state(carrier);
            } else {
                self.kill_unit(unit);
            }
        }
        // In a replay the viewer stops seeing as the player: its bit leaves the
        // local and replay visions, which choose a cloaked unit's draw functions (sprites spec
        // 8.3; scenario `defeat-vision`).
        if self.play.replay && p < 8 {
            self.local_visions &= !(1u8 << p);
        }
    }

    /// `cancel_addon_construction_and_make_unit_neutral`: an add-on under
    /// construction canceled, the unit given to player 11, and unless a hallucination its
    /// secondary order Nothing.
    pub(crate) fn make_unit_neutral(&mut self, unit: Slot) {
        if self.constructing_addon(unit) {
            self.cancel_addon_construction(unit);
        }
        self.set_unit_player(unit, NEUTRAL);
        if self.units[unit].status_flags & status::HALLUCINATION == 0 {
            self.set_secondary_order(unit, order::NOTHING);
        }
    }

    /// `unit_is_constructing_secondary_target`: building an add-on that is not
    /// finished.
    pub(crate) fn constructing_addon(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        let t = u.secondary_order_target.unit;
        u.secondary_order.0 == 0x25
            && u.status_flags & status::GROUNDED_BUILDING != 0
            && t.is_some()
            && self.units[t].status_flags & status::COMPLETED == 0
    }

    /// `cancel_addon_construction`: the add-on being built, if still incomplete,
    /// is canceled.
    pub(crate) fn cancel_addon_construction(&mut self, b: Slot) {
        let a = self.units[b].secondary_order_target.unit;
        if a.is_some() && self.units[a].status_flags & status::COMPLETED == 0 {
            self.cancel_unit(a);
        }
    }

    /// `unit_detach_addon`: the add-on goes to player 11 and plays its LiftOff,
    /// with itself as the iscript unit; the sound, alert and interface refresh are local.
    pub(crate) fn detach_addon(&mut self, b: Slot) {
        let addon = self.units[b].building.addon;
        self.make_unit_neutral(addon);
        self.units[b].building.addon = Slot::NONE;
        self.unit_set_animation(addon, Animation::LiftOff, true);
    }

    /// `set_unit_player(unit, q)`.
    pub(crate) fn set_unit_player(&mut self, unit: Slot, q: u8) {
        let (old, ty) = (self.units[unit].player, self.units[unit].unit_id.0);
        let (o, n) = (usize::from(old), usize::from(q));
        for t in uses(&TECH_USERS, ty) {
            let ti = usize::from(t);
            let had = self.players.tech_researched[o][ti] != 0;
            if had
                && self.players.tech_researched[n][ti] == 0
                && (t < FIRST_BW_TECH || self.brood_war)
            {
                self.players.tech_researched[n][ti] = 1;
            }
        }
        let mut raised = false;
        for u in uses(&UPGRADE_USERS, ty) {
            let ui = usize::from(u);
            let level = self.players.upgrade_level[o][ui];
            if level > self.players.upgrade_level[n][ui] && (u < FIRST_BW_UPGRADE || self.brood_war)
            {
                self.players.upgrade_level[n][ui] = level;
                raised = true;
            }
        }
        if raised {
            // The new owner's units of the type may have a higher energy cap now.
            self.wake_player_units(q);
        }
        self.selections.remove_everywhere(unit);
        if self.units[unit].status_flags & status::GROUNDED_BUILDING != 0 {
            // `unit_build_queue_entry_is_unit(unit, 0)`: the current entry, at most 0x69.
            let u = &self.units[unit];
            if u.build_queue[usize::from(u.current_build_slot) % 5] <= 0x69 {
                self.clear_build_queue(unit);
                self.unit_set_animation(unit, Animation::WorkingToIdle, true);
            }
            if self.units[unit].building.tech != 0x2c {
                self.cancel_research(unit);
            }
            if self.units[unit].building.upgrade != 0x3d {
                self.cancel_upgrade(unit);
            }
        }
        if matches!(ty, 0x48 | 0x51..=0x53) {
            self.clear_build_queue(unit);
        }
        self.unit_changing_player(unit, q, true);
        if q < 8 {
            // `apply_to_unit_and_subunit_chain`: only a playing player's units
            // take its sprite player; a unit made player 11's keeps its old one. The images'
            // redraw flag it also sets is not kept.
            self.set_sprite_player_chain(unit, q);
        }
        // `player_gained_upgrade` for each of the type's upgrades the new owner has.
        for u in uses(&UPGRADE_USERS, ty) {
            if self.players.upgrade_level(q, u) != 0 {
                self.player_gained_upgrade(q, u);
            }
        }
        let u = &self.units[unit];
        let single =
            units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::SINGLE_ENTITY != 0;
        if self.constructing_addon(unit)
            || u.status_flags & status::COMPLETED == 0
            || single
            || matches!(ty, 0x49 | 0x55 | 0x0e)
            || u.status_flags & status::LOADED != 0
        {
            return;
        }
        let idle = match self.players.kinds[n] {
            player_kind::COMPUTER => units::COMPUTER_AI_IDLE[usize::from(ty)],
            player_kind::RESCUE_PASSIVE => 0xa1,
            player_kind::NEUTRAL => 0xa2,
            _ => units::HUMAN_AI_IDLE[usize::from(ty)],
        };
        self.issue_immediate_order_without_target(unit, OrderId(idle));
    }

    /// `unit_changing_player(unit, q, score)`: the AI forgets the unit, counters
    /// off the old owner, to the head of the new owner's list, counters on (scored when
    /// `score`), stale weapon targets, power, the new owner's AI, the turret, speed upgrades
    /// and a carried flag. The AI steps act only in a game with a computer.
    pub(crate) fn unit_changing_player(&mut self, unit: Slot, q: u8, score: bool) {
        if self.units[unit].player == q {
            return;
        }
        self.wake_unit(unit);
        self.ai_remove_unit(unit, false);
        let morphing = self.is_morphing_zerg_building(unit);
        if morphing {
            self.units[unit].status_flags |= status::COMPLETED;
        }
        let completed = self.units[unit].status_flags & status::COMPLETED != 0;
        self.count_unit(unit, -1);
        if completed {
            self.count_completed(unit, -1, false);
        }
        let old = usize::from(self.units[unit].player);
        self.units.players[old].unlink(&mut self.units.player_links, unit);
        self.units[unit].player = q;
        self.refresh_finder_key(unit);
        let lists = &mut self.units;
        lists.players[usize::from(q)].push_head(&mut lists.player_links, unit);
        self.count_unit(unit, 1);
        if completed {
            self.count_completed(unit, 1, score);
        }
        if morphing {
            self.units[unit].status_flags &= !status::COMPLETED;
        }
        self.clear_stale_weapon_targets(unit);
        let u = &self.units[unit];
        if crate::command::race_of(u.unit_id) == 2
            && u.status_flags & status::GROUNDED_BUILDING != 0
        {
            self.pylon_refresh = true;
        }
        self.give_ai(unit);
        let sub = self.units[unit].subunit;
        if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
            self.unit_changing_player(sub, q, score);
        }
        self.apply_speed_upgrades(unit);
        // A flag carrier given to the flag's own player, or to a non-playing slot, drops it.
        if self.carries_flag(unit) {
            let flag = self.units[unit].worker.powerup;
            if q == self.units[flag].player || q >= 8 {
                self.drop_powerup(unit);
            }
        }
    }

    /// `clear_stale_weapon_target_references(u)`: a weapon-targeting order's
    /// target is dropped where the two units are no longer enemies: `u`'s own, then that of
    /// every active and hidden unit (or its turret, which stands for it) aimed at `u`.
    fn clear_stale_weapon_targets(&mut self, u: Slot) {
        let weapon_order =
            |g: &Game, x: Slot| orders::USE_WEAPON_TARGETING[g.units[x].order.index()] != 0;
        let t = self.units[u].order_target.unit;
        if t.is_some() && weapon_order(self, u) && !self.units_are_enemies(u, t) {
            self.units[u].order_target.unit = Slot::NONE;
        }
        for hidden in [false, true] {
            let list = if hidden {
                self.units.hidden
            } else {
                self.units.active
            };
            let mut cur = list.head();
            while let Some(n) = cur.get() {
                cur = self.units.links[n.index()].next;
                let sub = self.units[n].subunit;
                let x = if sub.is_some()
                    && crate::collision::is_subunit_type(self.units[sub].unit_id)
                {
                    sub
                } else {
                    n
                };
                if self.units[x].order_target.unit == u
                    && weapon_order(self, x)
                    && !self.units_are_enemies(x, u)
                {
                    self.units[x].order_target.unit = Slot::NONE;
                }
            }
        }
    }
}
