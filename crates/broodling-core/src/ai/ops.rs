//! The opcodes of `step_ai_script` (`computer-ai-scripts.md` 5.4), each run from
//! its decoded instruction. A jump names the instruction it lands on; the script's position
//! follows from it.

use super::regions::rflag;
use super::scripts::{Flow, ScriptError, flag as sflag};
use super::{NONE, flag};
use crate::finder::Rect;
use crate::game::{Game, Inexact};
use broodling_rules::OrderId;
use broodling_rules::aiscript::{Instr as I, Program};

/// Units of a type the game counts, with siege and tank mode as one (unit 30 and 5).
const SIEGE: u16 = 30;
const TANK: u16 = 5;
const JUNK_YARD_DOG: OrderId = OrderId(0xbb);

/// Continues at `target` when `taken`, else with the next instruction.
fn jump_if(taken: bool, target: u16) -> Flow {
    if taken {
        Flow::Jump(target)
    } else {
        Flow::Next
    }
}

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

    /// Instruction `i` of `prog`, `ins`, run for script `s`. Unit operands are below 228, the
    /// generator's check, so the game's error path for one of 228 or more cannot come up.
    pub(super) fn ai_opcode(
        &mut self,
        s: u16,
        ins: I,
        prog: &Program,
        i: u16,
    ) -> Result<Flow, ScriptError> {
        let op = ins.opcode();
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
        let town = rec.town;
        let need_town = || {
            if town == NONE {
                Err(ScriptError)
            } else {
                Ok(town)
            }
        };
        // The byte offset of an instruction, for the opcodes that hand a position on.
        let pos_of = |t: u16| prog.offset(t).ok_or(ScriptError);
        Ok(match ins {
            I::Goto(t) | I::Debug(t) => Flow::Jump(t),
            I::NotownsJump { unit, target } => jump_if(self.ai_count(unit, p, false) == 0, target),
            I::Wait(n) => Flow::Wait(u32::from(n)),
            I::StartTown | I::StartAreatown => {
                let started = if op == 0x03 {
                    self.ai_start_town(s)
                } else {
                    self.ai_start_areatown(s)
                };
                if started { Flow::Next } else { Flow::Stop }
            }
            I::Expand { towns, target } => {
                let t = pos_of(target)?;
                if self.ai_town_count(p) <= u32::from(towns) {
                    self.ai_script_try_expand(s, t, towns);
                }
                Flow::Next
            }
            I::Build {
                count,
                unit,
                priority,
            } => {
                let t = need_town()?;
                if count <= 30 {
                    self.insert_town_request(t, 0, count, unit, priority, 0);
                }
                Flow::Next
            }
            I::Upgrade {
                level,
                upgrade,
                priority,
            } => {
                let t = need_town()?;
                if level <= 3 && upgrade < 61 {
                    self.insert_town_request(t, 1, level, upgrade, priority, 0);
                }
                Flow::Next
            }
            I::Tech { tech, priority } => {
                let t = need_town()?;
                if tech < 44 {
                    self.insert_town_request(t, 2, 1, tech, priority, 0);
                }
                Flow::Next
            }
            I::WaitBuild { count, unit } | I::WaitBuildstart { count, unit } => {
                let t = need_town()?;
                if self.ai_town_has_built(t, count, unit, op == 0x09) {
                    Flow::Next
                } else {
                    Flow::Block
                }
            }
            I::AttackClear => {
                self.ai_attack_clear(p, true);
                Flow::Next
            }
            I::AttackAdd { count, unit } => {
                self.ai_attack_add(p, count, unit);
                Flow::Next
            }
            I::AttackPrepare | I::AttackDo | I::QuickAttack => {
                // attack_prepare, attack_do (waits while a staging region gathers or was
                // just chosen), quick_attack (gives the force five seconds more).
                let p8 = rec.player as u8;
                let done = self.ai_attack_prepare(p8, rec.center, true, false);
                if op == 0x64 {
                    // Built, not confirmed against a dump.
                    self.ai_unbuilt("quick_attack");
                    let now = self.triggers.elapsed_seconds;
                    self.ai_mut().players[p].last_attack_second =
                        now.wrapping_add(5).wrapping_sub(180);
                }
                if op == 0x0e && !done {
                    Flow::Block
                } else {
                    Flow::Next
                }
            }
            I::WaitFinishattack => {
                // Built, not confirmed against a dump.
                self.ai_unbuilt("wait_finishattack");
                if self.ai_player_has_attack_region(rec.player as u8) {
                    Flow::Block
                } else {
                    Flow::Next
                }
            }
            I::CaptExpand => {
                need_town()?;
                self.propagate_ai_town_region_coverage(u8::try_from(p).unwrap_or(u8::MAX));
                Flow::Next
            }
            I::WaitSecure => {
                need_town()?;
                if self.ai().players[p].flags & flag::SPENT == 0 {
                    Flow::Block
                } else {
                    Flow::Next
                }
            }
            I::BuildBunkers | I::BuildTurrets => {
                // Built, not confirmed against a dump.
                self.ai_unbuilt(ins.name());
                self.mark_ai_regions_missing(rec.player as u8, op == 0x11);
                Flow::Next
            }
            I::WaitBunkers | I::WaitTurrets => {
                // Built, not confirmed against a dump.
                self.ai_unbuilt(ins.name());
                let bit = if op == 0x12 {
                    rflag::BUNKER
                } else {
                    rflag::TURRET
                };
                if self.ai_no_region_flagged(rec.player as u8, bit) {
                    Flow::Next
                } else {
                    Flow::Block
                }
            }
            I::DefensebuildGg { count, unit }
            | I::DefensebuildAg { count, unit }
            | I::DefensebuildGa { count, unit }
            | I::DefensebuildAa { count, unit }
            | I::DefenseuseGg { count, unit }
            | I::DefenseuseAg { count, unit }
            | I::DefenseuseGa { count, unit }
            | I::DefenseuseAa { count, unit } => {
                let list = usize::from(op - 0x13);
                if count <= 10 {
                    let l = &mut self.ai_mut().players[p].defense_units[list];
                    if let Some(first) = l.iter().position(|&v| v == 0) {
                        for slot in l[first..].iter_mut().take(usize::from(count)) {
                            *slot = unit + 1;
                        }
                    }
                }
                Flow::Next
            }
            I::DefenseclearGg | I::DefenseclearAg | I::DefenseclearGa | I::DefenseclearAa => {
                // Each clears its build list and the use list of the same kind.
                let k = usize::from(op - 0x1b);
                let lists = &mut self.ai_mut().players[p].defense_units;
                lists[k] = [0; 20];
                lists[k + 4] = [0; 20];
                Flow::Next
            }
            I::SendSuicide(mode) => {
                self.ai_send_suicide(p, mode != 0);
                Flow::Next
            }
            I::DefaultMin(v) => {
                self.ai_mut().players[p].default_min_strength = v;
                Flow::Next
            }
            I::Stop => Flow::Stop,
            I::EnterBunker | I::EnterTransport | I::ExitTransport => {
                self.ai_script_area_orders(s, op);
                Flow::Next
            }
            I::DefaultbuildOff | I::DefaultBuild => {
                // An idle producer's default army.
                self.ai_flags(p, flag::DEFAULT_BUILD_OFF, op == 0x23);
                Flow::Next
            }
            I::TransportsOff => {
                self.ai_flags(p, flag::TRANSPORTS_OFF, true);
                Flow::Next
            }
            I::CheckTransports => {
                self.ai_flags(p, flag::TRANSPORTS_OFF, false);
                Flow::Next
            }
            I::MaxForce(v) => {
                // `set_ai_region_strength_limit`.
                self.ai_mut().players[p].max_region_strength_need = v;
                Flow::Next
            }
            I::ClearCombatdata => {
                // `clear_ai_regions_in_rect` over the area.
                self.clear_ai_regions_in_rect(rec.player as u8, rec.area);
                Flow::Next
            }
            I::RandomJump { chance, target } => {
                jump_if((self.rng.draw() & 0xff) as u8 <= chance, target)
            }
            I::TimeJump { minutes, target } => jump_if(
                self.triggers.elapsed_seconds >= u32::from(minutes) * 60,
                target,
            ),
            I::FarmsNotiming | I::FarmsTiming => {
                self.ai_flags(p, flag::FARMS_NOTIMING, op == 0x32);
                Flow::Next
            }
            I::StartCampaign => {
                self.ai_flags(p, flag::CAMPAIGN, true);
                Flow::Next
            }
            I::RaceJump {
                terran,
                zerg,
                protoss,
            } => {
                let t = need_town()?;
                let at = self.ai().towns.rec[usize::from(t)].position;
                match self.nearest_enemy_building_race(p as u8, at) {
                    0 => Flow::Jump(zerg),
                    1 => Flow::Jump(terran),
                    2 => Flow::Jump(protoss),
                    _ => Flow::Next,
                }
            }
            I::GroundmapJump(to) => {
                need_town()?;
                let at = crate::geom::Point {
                    x: rec.center.0 as i16,
                    y: rec.center.1 as i16,
                };
                jump_if(self.any_enemy_building_reaches(p as u8, at), to)
            }
            I::PlaceGuard { unit, kind } => {
                let t = need_town()?;
                self.place_guard(p, t, unit, kind);
                Flow::Next
            }
            I::GuardResources(unit) => {
                if p >= super::PLAYERS {
                    return Ok(self.ai_beyond_players());
                }
                self.guard_resources(p, unit);
                Flow::Next
            }
            I::GuardAll => {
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
            I::WaitForce { count, unit }
            | I::DoMorph { count, unit }
            | I::Train { count, unit } => {
                if self.ai_count_paired(unit, p, op != 0x4c) >= i32::from(count) {
                    Flow::Next
                } else {
                    self.ai_mut().players[p].train_unit_id = unit + 1;
                    if op == 0x46 { Flow::Next } else { Flow::Block }
                }
            }
            I::Call(t) => {
                // The position after the call: the next instruction's, as it falls through.
                let after = i.checked_add(1).ok_or(ScriptError)?;
                self.scripts.ret = u32::from(pos_of(after)?);
                Flow::Jump(t)
            }
            I::Return => {
                let to = self.scripts.ret;
                self.scripts.ret = 0;
                Flow::Return(to)
            }
            I::Creep(mode) => {
                need_town()?;
                self.ai_flags(p, flag::CREEP, mode == 4);
                Flow::Next
            }
            I::Panic(pos) => {
                self.ai_mut().players[p].panic_script_pos = pos;
                Flow::Next
            }
            I::PlayerNeed { count, unit } => {
                let t = need_town()?;
                if count <= 30 {
                    self.insert_town_request(t, 0, count, unit, 80, 1);
                }
                Flow::Next
            }
            I::Multirun(target) => {
                let t = pos_of(target)?;
                let area = Some(rec.area);
                let bw = rec.flags & sflag::BWSCRIPT != 0;
                if let Some(n) = self.scripts.create(rec.player, u32::from(t), area, bw) {
                    self.scripts.pool.rec[usize::from(n)].town = rec.town;
                }
                Flow::Next
            }
            // A staged attack on a weak enough enemy goes on; otherwise jump.
            I::Rush { mode, target } => jump_if(!self.ai_rush(p, mode, rec.center), target),
            I::ScoutWith(_) | I::HarassLocation => Flow::Next,
            I::DefineMax { count, unit } => {
                self.ai_mut().players[p].build_limits[usize::from(unit)] = count;
                Flow::Next
            }
            I::WaitTrain { count, unit } => {
                if self.ai_count_paired(unit, p, true) < i32::from(count) {
                    Flow::Block
                } else {
                    Flow::Next
                }
            }
            I::ResourcesJump { ore, gas, target } => jump_if(
                self.players.minerals[p] as i32 >= i32::from(ore)
                    && self.players.gas[p] as i32 >= i32::from(gas),
                target,
            ),
            I::SharedvisionOn(n) | I::SharedvisionOff(n) => {
                let Some(word) = self.players.shared_vision.get_mut(usize::from(n)) else {
                    return Err(ScriptError);
                };
                let bit = 1u32 << (rec.player & 31);
                if op == 0x57 {
                    *word |= bit;
                } else {
                    *word &= !bit;
                }
                Flow::Next
            }
            I::EnemyownsJump { unit, target } => jump_if(self.ai_enemy_owns(p, unit), target),
            I::IfDif {
                mode,
                difficulty,
                target,
            } => {
                let d = self.ai().players[p].difficulty;
                jump_if(
                    (mode == 0 && d < difficulty) || (mode != 0 && d > difficulty),
                    target,
                )
            }
            I::EasyAttack { count, unit } => {
                if self.ai().players[p].difficulty == 0 {
                    self.ai_attack_add(p, count, unit);
                }
                Flow::Next
            }
            I::KillThread => {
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
            I::Killable => {
                self.scripts.pool.rec[usize::from(s)].flags |= sflag::KILLABLE;
                Flow::Next
            }
            I::JunkyardDog => {
                // `order_player_units_in_rect(p, area, 0xBB)`.
                self.order_player_units_in_rect(s, JUNK_YARD_DOG);
                Flow::Next
            }
            I::PlayerEnemy | I::PlayerAlly => {
                self.ai_set_relation_in_area(s, if op == 0x20 { 0 } else { 2 });
                Flow::Next
            }
            I::SwitchRescue => {
                self.ai_switch_rescue(p);
                Flow::Next
            }
            I::MoveDt => {
                self.ai_move_dark_templars(p, rec.center);
                Flow::Next
            }
            I::ValueArea => {
                self.ai_value_area(p, rec.center);
                Flow::Next
            }
            I::SetGencmd => {
                // `set_ai_patrol_target_area`.
                self.ai_mut().players[p].gencmd_area = rec.area;
                Flow::Next
            }
            I::MakePatrol => {
                self.ai_make_patrol(s);
                Flow::Next
            }
            I::NukeLocation => {
                self.ai_script_nuke(s, None);
                Flow::Next
            }
            I::NukePos { x, y } => {
                let at = crate::geom::Point {
                    x: x as i16,
                    y: y as i16,
                };
                self.ai_script_nuke(s, Some(at));
                Flow::Next
            }
            I::NukeRate(minutes) => {
                // The minutes between a Ghost's own nukes.
                self.ai_mut().players[p].nuke_rate_minutes = minutes;
                Flow::Next
            }
            I::FakeNuke => {
                // `start_ai_nuke_cooldown`, a launch one second ahead.
                let now = self.triggers.elapsed_seconds;
                self.ai_mut().players[p].previous_nuke_timer = now.wrapping_add(1);
                Flow::Next
            }
            I::SetRandomseed(seed) => {
                // The game's seed word, not the generator.
                self.game_seed = seed;
                Flow::Next
            }
            I::GiveMoney => {
                self.ai_give_money(p);
                Flow::Next
            }
            I::EnemyresourcesJump { ore, gas, target } => {
                jump_if(self.ai_enemy_has_resources(p, ore, gas), target)
            }
            I::CreateNuke => {
                self.ai_create_nuke(rec.player as u8);
                Flow::Next
            }
            I::CreateUnit { unit, x, y } => {
                self.ai_create_unit(rec.player as u8, unit, x, y);
                Flow::Next
            }
            I::HelpIftrouble => {
                self.ai_help_iftrouble(rec.player as u8);
                Flow::Next
            }
            I::AlliesWatch { area, target } => {
                // A script at the target for resource area `area`, once the area is reserved.
                let t = pos_of(target)?;
                if self.ai_reserve_resource_area(area) {
                    let bw = rec.flags & sflag::BWSCRIPT != 0;
                    self.spawn_ai_script_for_area(rec.player, bw, area, t);
                }
                Flow::Next
            }
            I::DisruptionWeb | I::RecallLocation => {
                self.ai_script_cast(s, op == 0x68);
                Flow::Next
            }
            I::IfOwned { unit, target } => jump_if(self.ai_count(unit, p, false) != 0, target),
            I::TryTownpoint { towns, target } => {
                jump_if(self.ai_town_count(p) == u32::from(towns), target)
            }
            // Not built: reported by name and run as if they did nothing.
            I::FatalError
            | I::HarassFactor(_)
            | I::RegionSize { .. }
            | I::GetOldpeons(_)
            | I::EvalHarass(_)
            | I::WaitUpgrades
            | I::TargetExpansion
            | I::SetAttacks(_)
            | I::PrepDown { .. }
            | I::Implode => {
                self.mark_inexact(Inexact::Unsupported(ins.name()));
                Flow::Next
            }
        })
    }

    /// `clear_ai_regions_in_rect(p, area)`: each region from 1 whose center
    /// lies in the area (inclusive, signed) goes to state 0, whatever its state.
    fn clear_ai_regions_in_rect(&mut self, p: u8, [l, t, r, b]: [i32; 4]) {
        for reg in 1..self.ai().region_count {
            let c = self.region_center(reg);
            let (x, y) = (i32::from(c.x), i32::from(c.y));
            if (l..=r).contains(&x) && (t..=b).contains(&y) {
                self.change_ai_region_state(p, reg, 0);
            }
        }
    }

    /// A guard opcode run by a script of a player past the eighth: marked.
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
