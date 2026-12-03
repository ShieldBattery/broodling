//! The opcodes of `step_ai_script` (`computer-ai.md` 3.3), each reading its
//! operands as the game does. Jumps store their target in the position.

use super::regions::rflag;
use super::scripts::{Cursor, Flow, OPCODE_NAMES, PastEnd, flag as sflag};
use super::{NONE, flag};
use crate::finder::Rect;
use crate::game::{Game, Inexact};
use broodling_rules::OrderId;

/// Each opcode's operands (b u8, w u16, u unit u16, j jump u16, d u32, s string), for the
/// opcodes not built, whose operands are skipped.
const OPERANDS: [&str; 113] = [
    "j", "uj", "w", "", "", "bj", "bub", "bwb", "wb", "bu", "bu", "", "bu", "", "", "", "", "", "",
    "bu", "bu", "bu", "bu", "bu", "bu", "bu", "bu", "", "", "", "", "b", "", "", "b", "", "", "",
    "", "js", "", "", "", "", "", "b", "w", "", "bj", "bj", "", "", "", "", "", "w", "", "jjj",
    "bj", "b", "j", "ub", "bu", "u", "j", "", "j", "b", "w", "bu", "bu", "", "j", "bj", "u", "bu",
    "bu", "", "bu", "b", "", "", "", "bbu", "wwj", "", "", "b", "b", "", "", "", "", "uj", "wwj",
    "bbj", "bu", "", "", "", "", "", "", "", "", "d", "uj", "", "uww", "ww", "", "bj", "bj",
];

/// Units of a type the game counts, with siege and tank mode as one (unit 30 and 5).
const SIEGE: u16 = 30;
const TANK: u16 = 5;
const JUNK_YARD_DOG: OrderId = OrderId(0xbb);

impl Game {
    /// Units of `unit` the player has: all (incomplete included) or completed.
    fn ai_count(&self, unit: u16, player: usize, completed: bool) -> i32 {
        let c = if completed {
            &self.players.completed
        } else {
            &self.players.all
        };
        c.by_type
            .get(usize::from(unit))
            .map_or(0, |row| row[player])
    }

    /// `get_player_unit_count_total`: with the siege pair counted together.
    fn ai_count_paired(&self, unit: u16, player: usize, completed: bool) -> i32 {
        let pair = match unit {
            SIEGE => Some(TANK),
            TANK => Some(SIEGE),
            _ => None,
        };
        let n = self.ai_count(unit, player, completed);
        pair.map_or(n, |q| n.wrapping_add(self.ai_count(q, player, completed)))
    }

    /// One opcode of script `s`; `cur` stands after the opcode byte.
    pub(super) fn ai_opcode(&mut self, s: u16, op: u8, cur: &mut Cursor) -> Result<Flow, PastEnd> {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let p = rec.player as usize;
        // Only the ungated scripts, and Rscu for a neutral player, run without AI data, and
        // they use none.
        let plain = matches!(
            op,
            0x00 | 0x02 | 0x24 | 0x25 | 0x27 | 0x29 | 0x4a | 0x55..=0x58 | 0x5a | 0x67
        );
        if self.ai.is_none() && !plain {
            self.mark_inexact(Inexact::NonStock("an AI opcode in a game without AI data"));
            return Ok(Flow::Stop);
        }
        // A unit operand of 228 or more takes the error path.
        let unit = |cur: &mut Cursor| -> Result<u16, PastEnd> {
            let u = cur.u16()?;
            if u >= 228 { Err(PastEnd) } else { Ok(u) }
        };
        let town = rec.town;
        let need_town = || if town == NONE { Err(PastEnd) } else { Ok(town) };
        Ok(match op {
            0x00 => {
                cur.pos = u32::from(cur.u16()?);
                Flow::Next
            }
            0x01 => {
                let u = unit(cur)?;
                let t = cur.u16()?;
                if self.ai_count(u, p, false) == 0 {
                    cur.pos = u32::from(t);
                }
                Flow::Next
            }
            0x02 => Flow::Wait(u32::from(cur.u16()?)),
            0x03 | 0x04 => {
                let started = if op == 0x03 {
                    self.ai_start_town(s)
                } else {
                    self.ai_start_areatown(s)
                };
                if started { Flow::Next } else { Flow::Stop }
            }
            0x05 => {
                let n = cur.u8()?;
                let t = cur.u16()?;
                if self.ai_town_count(p) <= u32::from(n) {
                    self.ai_script_try_expand(s, t, n);
                }
                Flow::Next
            }
            0x06 => {
                let count = cur.u8()?;
                let u = unit(cur)?;
                let prio = cur.u8()?;
                let t = need_town()?;
                if count <= 30 {
                    self.insert_town_request(t, 0, count, u, prio, 0);
                }
                Flow::Next
            }
            0x07 => {
                let level = cur.u8()?;
                let id = cur.u16()?;
                let prio = cur.u8()?;
                let t = need_town()?;
                if level <= 3 && id < 61 {
                    self.insert_town_request(t, 1, level, id, prio, 0);
                }
                Flow::Next
            }
            0x08 => {
                let id = cur.u16()?;
                let prio = cur.u8()?;
                let t = need_town()?;
                if id < 44 {
                    self.insert_town_request(t, 2, 1, id, prio, 0);
                }
                Flow::Next
            }
            0x09 | 0x0a => {
                let n = cur.u8()?;
                let u = unit(cur)?;
                let t = need_town()?;
                if self.ai_town_has_built(t, n, u, op == 0x09) {
                    Flow::Next
                } else {
                    Flow::Block(4)
                }
            }
            0x0b => {
                self.ai_attack_clear(p, true);
                Flow::Next
            }
            0x0c => {
                let n = cur.u8()?;
                let u = unit(cur)?;
                self.ai_attack_add(p, n, u);
                Flow::Next
            }
            0x0d | 0x0e | 0x64 => {
                // attack_prepare, attack_do (waits while a staging region gathers or was
                // just chosen), quick_attack (gives the force five seconds more).
                let p8 = rec.player as u8;
                let done = self.ai_attack_prepare(p8, rec.center, true, false);
                if op == 0x64 {
                    // Built, without a witness.
                    self.ai_unbuilt("quick_attack");
                    let now = self.triggers.elapsed_seconds;
                    self.ai_mut().players[p].last_attack_second =
                        now.wrapping_add(5).wrapping_sub(180);
                }
                if op == 0x0e && !done {
                    Flow::Block(1)
                } else {
                    Flow::Next
                }
            }
            0x63 => {
                // Built, without a witness.
                self.ai_unbuilt("wait_finishattack");
                if self.ai_player_has_attack_region(rec.player as u8) {
                    Flow::Block(1)
                } else {
                    Flow::Next
                }
            }
            0x10 => {
                need_town()?;
                self.propagate_ai_town_region_coverage(u8::try_from(p).unwrap_or(u8::MAX));
                Flow::Next
            }
            0x0f => {
                need_town()?;
                if self.ai().players[p].flags & flag::SPENT == 0 {
                    Flow::Block(1)
                } else {
                    Flow::Next
                }
            }
            0x11 | 0x34 => {
                // build_bunkers, build_turrets: built, without a witness.
                self.ai_unbuilt(OPCODE_NAMES[usize::from(op)]);
                self.mark_ai_regions_missing(rec.player as u8, op == 0x11);
                Flow::Next
            }
            0x12 | 0x35 => {
                // wait_bunkers, wait_turrets: built, without a witness.
                self.ai_unbuilt(OPCODE_NAMES[usize::from(op)]);
                let bit = if op == 0x12 {
                    rflag::BUNKER
                } else {
                    rflag::TURRET
                };
                if self.ai_no_region_flagged(rec.player as u8, bit) {
                    Flow::Next
                } else {
                    Flow::Block(1)
                }
            }
            0x13..=0x1a => {
                let n = cur.u8()?;
                let u = unit(cur)?;
                let list = usize::from(op - 0x13);
                if n <= 10 {
                    let l = &mut self.ai_mut().players[p].defense_units[list];
                    if let Some(first) = l.iter().position(|&v| v == 0) {
                        for slot in l[first..].iter_mut().take(usize::from(n)) {
                            *slot = u + 1;
                        }
                    }
                }
                Flow::Next
            }
            0x1b..=0x1e => {
                // Each clears its build list and the use list of the same kind.
                let k = usize::from(op - 0x1b);
                let lists = &mut self.ai_mut().players[p].defense_units;
                lists[k] = [0; 20];
                lists[k + 4] = [0; 20];
                Flow::Next
            }
            0x1f => {
                let b = cur.u8()?;
                self.ai_send_suicide(p, b != 0);
                Flow::Next
            }
            0x22 => {
                let v = cur.u8()?;
                self.ai_mut().players[p].default_min_strength = v;
                Flow::Next
            }
            0x24 => Flow::Stop,
            0x27 => {
                let t = cur.u16()?;
                while cur.u8()? != 0 {}
                cur.pos = u32::from(t);
                Flow::Next
            }
            0x29 | 0x55 | 0x56 => {
                self.ai_script_area_orders(s, op);
                Flow::Next
            }
            0x23 | 0x36 => {
                // defaultbuild_off, default_build: an idle producer's default army.
                self.ai_flags(p, flag::DEFAULT_BUILD_OFF, op == 0x23);
                Flow::Next
            }
            0x2b => {
                self.ai_flags(p, flag::TRANSPORTS_OFF, true);
                Flow::Next
            }
            0x2c => {
                self.ai_flags(p, flag::TRANSPORTS_OFF, false);
                Flow::Next
            }
            0x2e => {
                // max_force: `set_ai_region_strength_limit`.
                let v = cur.u16()?;
                self.ai_mut().players[p].max_region_strength_need = v;
                Flow::Next
            }
            0x2f => {
                // clear_combatdata: `clear_ai_regions_in_rect` over the area.
                self.clear_ai_regions_in_rect(rec.player as u8, rec.area);
                Flow::Next
            }
            0x30 => {
                let chance = cur.u8()?;
                let t = cur.u16()?;
                if (self.rng.draw() & 0xff) as u8 <= chance {
                    cur.pos = u32::from(t);
                }
                Flow::Next
            }
            0x31 => {
                let minutes = cur.u8()?;
                let t = cur.u16()?;
                if self.triggers.elapsed_seconds >= u32::from(minutes) * 60 {
                    cur.pos = u32::from(t);
                }
                Flow::Next
            }
            0x32 | 0x33 => {
                self.ai_flags(p, flag::FARMS_NOTIMING, op == 0x32);
                Flow::Next
            }
            0x38 => {
                self.ai_flags(p, flag::CAMPAIGN, true);
                Flow::Next
            }
            0x39 => {
                let terran = cur.u16()?;
                let zerg = cur.u16()?;
                let protoss = cur.u16()?;
                let t = need_town()?;
                let at = self.ai().towns.rec[usize::from(t)].position;
                match self.nearest_enemy_building_race(p as u8, at) {
                    0 => cur.pos = u32::from(zerg),
                    1 => cur.pos = u32::from(terran),
                    2 => cur.pos = u32::from(protoss),
                    _ => {}
                }
                Flow::Next
            }
            0x3c => {
                let to = cur.u16()?;
                need_town()?;
                let at = crate::geom::Point {
                    x: rec.center.0 as i16,
                    y: rec.center.1 as i16,
                };
                if self.any_enemy_building_reaches(p as u8, at) {
                    cur.pos = u32::from(to);
                }
                Flow::Next
            }
            0x3d => {
                let t = need_town()?;
                let u = unit(cur)?;
                let kind = cur.u8()?;
                self.place_guard(p, t, u, kind);
                Flow::Next
            }
            0x3f => {
                let u = unit(cur)?;
                if p >= super::PLAYERS {
                    return Ok(self.ai_beyond_players());
                }
                self.guard_resources(p, u);
                Flow::Next
            }
            0x5c => {
                if p >= super::PLAYERS {
                    return Ok(self.ai_beyond_players());
                }
                let mut u = self.units.players[p].head();
                while let Some(x) = u.get() {
                    self.mark_ai_region_for_town_unit(p as u8, x);
                    u = crate::list::next_of(&self.units.player_links, x);
                }
                Flow::Next
            }
            0x3e | 0x46 | 0x4c => {
                let n = cur.u8()?;
                let u = unit(cur)?;
                if self.ai_count_paired(u, p, op != 0x4c) >= i32::from(n) {
                    Flow::Next
                } else {
                    self.ai_mut().players[p].train_unit_id = u + 1;
                    if op == 0x46 {
                        Flow::Next
                    } else {
                        Flow::Block(4)
                    }
                }
            }
            0x40 => {
                let t = cur.u16()?;
                self.scripts.ret = cur.pos;
                cur.pos = u32::from(t);
                Flow::Next
            }
            0x41 => {
                cur.pos = self.scripts.ret;
                self.scripts.ret = 0;
                Flow::Next
            }
            0x43 => {
                let v = cur.u8()?;
                need_town()?;
                self.ai_flags(p, flag::CREEP, v == 4);
                Flow::Next
            }
            0x44 => {
                let v = cur.u16()?;
                self.ai_mut().players[p].panic_script_pos = v;
                Flow::Next
            }
            0x45 => {
                let count = cur.u8()?;
                let u = unit(cur)?;
                let t = need_town()?;
                if count <= 30 {
                    self.insert_town_request(t, 0, count, u, 80, 1);
                }
                Flow::Next
            }
            0x48 => {
                let t = cur.u16()?;
                let area = Some(rec.area);
                let bw = rec.flags & sflag::BWSCRIPT != 0;
                if let Some(n) = self.scripts.create(rec.player, u32::from(t), area, bw) {
                    self.scripts.pool.rec[usize::from(n)].town = rec.town;
                }
                Flow::Next
            }
            0x49 => {
                // rush: a staged attack on a weak enough enemy goes on; otherwise jump.
                let b = cur.u8()?;
                let t = cur.u16()?;
                if !self.ai_rush(p, b, rec.center) {
                    cur.pos = u32::from(t);
                }
                Flow::Next
            }
            0x4a => {
                cur.u16()?;
                Flow::Next
            }
            0x4b => {
                let n = cur.u8()?;
                let u = unit(cur)?;
                self.ai_mut().players[p].build_limits[usize::from(u)] = n;
                Flow::Next
            }
            0x4e => {
                let n = cur.u8()?;
                let u = unit(cur)?;
                if self.ai_count_paired(u, p, true) < i32::from(n) {
                    Flow::Block(4)
                } else {
                    Flow::Next
                }
            }
            0x54 => {
                let ore = cur.u16()?;
                let gas = cur.u16()?;
                let t = cur.u16()?;
                if self.players.minerals[p] as i32 >= i32::from(ore)
                    && self.players.gas[p] as i32 >= i32::from(gas)
                {
                    cur.pos = u32::from(t);
                }
                Flow::Next
            }
            0x57 | 0x58 => {
                let n = cur.u8()?;
                let Some(word) = self.players.shared_vision.get_mut(usize::from(n)) else {
                    return Err(PastEnd);
                };
                let bit = 1u32 << (rec.player & 31);
                if op == 0x57 {
                    *word |= bit;
                } else {
                    *word &= !bit;
                }
                Flow::Next
            }
            0x5a => Flow::Next,
            0x5d => {
                let u = unit(cur)?;
                let t = cur.u16()?;
                if self.ai_enemy_owns(p, u) {
                    cur.pos = u32::from(t);
                }
                Flow::Next
            }
            0x5f => {
                let mode = cur.u8()?;
                let v = cur.u8()?;
                let t = cur.u16()?;
                let d = self.ai().players[p].difficulty;
                if (mode == 0 && d < v) || (mode != 0 && d > v) {
                    cur.pos = u32::from(t);
                }
                Flow::Next
            }
            0x60 => {
                let n = cur.u8()?;
                let u = unit(cur)?;
                if self.ai().players[p].difficulty == 0 {
                    self.ai_attack_add(p, n, u);
                }
                Flow::Next
            }
            0x61 => {
                let mut i = self.scripts.head;
                while i != NONE {
                    let r = &mut self.scripts.pool.rec[usize::from(i)];
                    if r.flags & sflag::KILLABLE != 0 {
                        r.flags |= sflag::DEAD;
                    }
                    i = self.scripts.pool.next[usize::from(i)];
                }
                Flow::Next
            }
            0x62 => {
                self.scripts.pool.rec[usize::from(s)].flags |= sflag::KILLABLE;
                Flow::Next
            }
            0x65 => {
                // junkyard_dog: `order_player_units_in_rect(p, area, 0xBB)`.
                self.order_player_units_in_rect(s, JUNK_YARD_DOG);
                Flow::Next
            }
            0x20 | 0x21 => {
                // player_enemy, player_ally.
                self.ai_set_relation_in_area(s, if op == 0x20 { 0 } else { 2 });
                Flow::Next
            }
            0x25 => {
                self.ai_switch_rescue(p);
                Flow::Next
            }
            0x26 => {
                self.ai_move_dark_templars(p, rec.center);
                Flow::Next
            }
            0x2a => {
                self.ai_value_area(p, rec.center);
                Flow::Next
            }
            0x50 => {
                // set_gencmd: `set_ai_patrol_target_area`.
                self.ai_mut().players[p].gencmd_area = rec.area;
                Flow::Next
            }
            0x51 => {
                self.ai_make_patrol(s);
                Flow::Next
            }
            0x59 => {
                self.ai_script_nuke(s, None);
                Flow::Next
            }
            0x6d => {
                let x = cur.u16()?;
                let y = cur.u16()?;
                // Built, without a witness: only TB2A holds it, beside opcodes not built.
                self.ai_unbuilt("nuke_pos");
                let at = crate::geom::Point {
                    x: x as i16,
                    y: y as i16,
                };
                self.ai_script_nuke(s, Some(at));
                Flow::Next
            }
            0x2d => {
                // nuke_rate: the minutes between a Ghost's own nukes.
                let v = cur.u8()?;
                self.ai_mut().players[p].nuke_rate_minutes = v;
                Flow::Next
            }
            0x66 => {
                // fake_nuke: `start_ai_nuke_cooldown`, a launch one second ahead.
                let now = self.triggers.elapsed_seconds;
                self.ai_mut().players[p].previous_nuke_timer = now.wrapping_add(1);
                Flow::Next
            }
            0x69 => {
                // set_randomseed: the game's seed word, not the generator.
                self.game_seed = cur.u32()?;
                Flow::Next
            }
            0x52 => {
                self.ai_give_money(p);
                Flow::Next
            }
            0x5e => {
                let ore = cur.u16()?;
                let gas = cur.u16()?;
                let t = cur.u16()?;
                if self.ai_enemy_has_resources(p, ore, gas) {
                    cur.pos = u32::from(t);
                }
                Flow::Next
            }
            0x6b => {
                self.ai_create_nuke(rec.player as u8);
                Flow::Next
            }
            0x6c => {
                let u = unit(cur)?;
                let x = cur.u16()?;
                let y = cur.u16()?;
                self.ai_create_unit(rec.player as u8, u, x, y);
                Flow::Next
            }
            0x6e => {
                self.ai_help_iftrouble(rec.player as u8);
                Flow::Next
            }
            0x6f => {
                // allies_watch: a script at t for resource area b, once the area is reserved.
                let area = cur.u8()?;
                let t = cur.u16()?;
                if self.ai_reserve_resource_area(area) {
                    let bw = rec.flags & sflag::BWSCRIPT != 0;
                    self.spawn_ai_script_for_area(rec.player, bw, area, t);
                }
                Flow::Next
            }
            0x67 | 0x68 => {
                // disruption_web, recall_location.
                self.ai_script_cast(s, op == 0x68);
                Flow::Next
            }
            0x6a => {
                let u = unit(cur)?;
                let t = cur.u16()?;
                if self.ai_count(u, p, false) != 0 {
                    cur.pos = u32::from(t);
                }
                Flow::Next
            }
            0x70 => {
                let n = cur.u8()?;
                let t = cur.u16()?;
                if self.ai_town_count(p) == u32::from(n) {
                    cur.pos = u32::from(t);
                }
                Flow::Next
            }
            _ => {
                for c in OPERANDS[usize::from(op)].bytes() {
                    match c {
                        b'b' => {
                            cur.u8()?;
                        }
                        b'w' | b'u' | b'j' => {
                            cur.u16()?;
                        }
                        b'd' => {
                            cur.u32()?;
                        }
                        _ => while cur.u8()? != 0 {},
                    }
                }
                self.mark_inexact(Inexact::Unsupported(OPCODE_NAMES[usize::from(op)]));
                Flow::Next
            }
        })
    }

    /// `clear_ai_regions_in_rect(p, area)`: each region from 1 whose centre
    /// lies in the area (inclusive, signed) goes to state 0, whatever its state.
    fn clear_ai_regions_in_rect(&mut self, p: u8, [l, t, r, b]: [i32; 4]) {
        for reg in 1..self.ai().region_count {
            let c = self.region_centre(reg);
            let (x, y) = (i32::from(c.x), i32::from(c.y));
            if (l..=r).contains(&x) && (t..=b).contains(&y) {
                self.change_ai_region_state(p, reg, 0);
            }
        }
    }

    /// A guard opcode run by a script of a player past the eighth, which has no defined result.
    fn ai_beyond_players(&mut self) -> Flow {
        self.mark_inexact(Inexact::NonStock(
            "a guard opcode for a player past the eighth",
        ));
        Flow::Stop
    }

    /// Sets or clears bits of a player's AI flags. A player without AI data (a human running
    /// an ungated script) has none to change.
    fn ai_flags(&mut self, p: usize, bits: u16, on: bool) {
        if let Some(ai) = self.ai.as_deref_mut() {
            let f = &mut ai.players[p].flags;
            if on {
                *f |= bits;
            } else {
                *f &= !bits;
            }
        }
    }

    /// `append_ai_attack_force_units`: `n` copies of `unit + 1` from the first
    /// empty slot, up to 63 entries.
    fn ai_attack_add(&mut self, p: usize, n: u8, unit: u16) {
        if n >= 63 {
            return;
        }
        let f = &mut self.ai_mut().players[p].attack_force;
        if let Some(first) = f[..63].iter().position(|&v| v == 0) {
            for slot in f[first..63].iter_mut().take(usize::from(n)) {
                *slot = unit + 1;
            }
        }
    }

    /// `enemyowns_jump`: some active unit of the type is an enemy of the player.
    fn ai_enemy_owns(&self, p: usize, unit: u16) -> bool {
        let row = &self.players.alliances[p];
        self.units.walk(self.units.active).any(|u| {
            let r = &self.units[u];
            r.unit_id.0 == unit && row.get(usize::from(r.player)) == Some(&0)
        })
    }

    /// `order_player_units_in_rect(p, area, order)`: each of the owner's units
    /// the border query over the script's area (its corners cut to 16 bits) finds, in finder
    /// order, takes the order at once.
    fn order_player_units_in_rect(&mut self, s: u16, order: OrderId) {
        let rec = self.scripts.pool.rec[usize::from(s)];
        let [l, t, r, b] = rec.area.map(|v| v as i16);
        let mut found = self.query.take();
        self.finder.border_query(Rect::new(l, t, r, b), &mut found);
        for &u in &found {
            if u32::from(self.units[u].player) == rec.player {
                self.issue_immediate_order_without_target(u, order);
            }
        }
        found.clear();
        self.query.give(found);
    }
}
