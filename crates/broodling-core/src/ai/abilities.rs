//! A computer unit's own abilities on its Computer AI turn (`computer-ai-towns.md` 3.4):
//! `ai_try_special_ability_by_unit_type` before the AI kind's branch, and the race
//! tails after it; and the Burrowed order's turn for a unit with AI.

use super::UnitAi;
use super::regions::rflag;
use crate::finder::{Origin, Rect};
use crate::flingy::Target;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::unit::status;
use crate::unit::strength::{hp_displayed, max_hp_displayed};
use broodling_rules::OrderId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

const TOWER_GUARD: OrderId = OrderId(0x12);
const ATTACK_MOVE: OrderId = OrderId(0x0e);
const FOLLOW: OrderId = OrderId(0x31);
const RECHARGE_SHIELDS_AREA: OrderId = OrderId(0x43);
const SIEGE_MODE: OrderId = OrderId(0x62);
const UNLOAD: OrderId = OrderId(0x6f);
const BURROW: OrderId = OrderId(0x74);
const PLACE_MINE: OrderId = OrderId(0x84);
const CLOAK: OrderId = OrderId(0x6d);
const DECLOAK: OrderId = OrderId(0x6e);
const VULTURE: u16 = 0x02;
const SIEGE_TANK: u16 = 0x05;
const DROPSHIP: u16 = 0x0b;
const SPIDER_MINE: u16 = 0x0d;
const DRONE: u16 = 0x29;
const OVERLORD: u16 = 0x2a;
const SHUTTLE: u16 = 0x45;
const ARBITER: u16 = 0x47;
const SHIELD_BATTERY: u16 = 0xac;
/// Techs: Spider Mines, Tank Siege Mode, Burrowing.
const SPIDER_MINES: u8 = 0x03;
const TANK_SIEGE_MODE: u8 = 0x05;
const BURROWING: u8 = 0x0b;

impl Game {
    /// `ai_try_special_ability_by_unit_type`: true ends the unit's turn.
    pub(super) fn ai_try_special_ability(&mut self, u: Slot) -> bool {
        let r = &self.units[u];
        // A cloaked unit with nothing to fear and not in a Nuke order decloaks, then goes on
        // to its type.
        if r.secondary_order == CLOAK
            && units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()] & special_ability::CLOAKABLE != 0
            && !self.ai_can_target_attack_this(u, Slot::NONE)
            && self.units[u].previous_attacker.is_none()
            && self.find_nearest_enemy_attacker(u).is_none()
            && !(0x7b..=0x81).contains(&self.units[u].order.0)
        {
            self.set_secondary_order(u, DECLOAK);
        }
        match self.units[u].unit_id.0 {
            VULTURE => self.ai_lay_mine(u),
            SIEGE_TANK => self.ai_guard_siege(u),
            DROPSHIP
                if {
                    let x = &self.units[u];
                    hp_displayed(x) != max_hp_displayed(self, x)
                } =>
            {
                match self.find_nearest_repair_scv(u) {
                    Some(t) if !self.loaded_units(u) => self.issue_targeting(u, FOLLOW, t),
                    Some(_) => self.ai_transport_unload(u),
                    None => return self.ai_transport_home(u),
                }
                true
            }
            DROPSHIP | SHUTTLE => self.ai_transport_home(u),
            OVERLORD => self.ai_unload(u),
            ARBITER => self.ai_arbiter_assist(u),
            0x48 | 0x53 => {
                let p = self.units[u].player;
                self.train_fighter(u, p);
                false
            }
            0x7c | 0x90 | 0x92 | 0xa2 => {
                self.issue_immediate_order_without_target(u, TOWER_GUARD);
                true
            }
            SHIELD_BATTERY => {
                self.ai_battery_recharge(u);
                false
            }
            _ => false,
        }
    }

    /// `find_nearest_enemy_attacker_unit`: the nearest enemy with attack
    /// capability in the 0x100 box around the unit (`unit-finder.md` 4.4).
    fn find_nearest_enemy_attacker(&self, u: Slot) -> Option<Slot> {
        let at = self.unit_pos(u);
        let r = 0x100;
        let area = Rect::new(
            at.x.wrapping_sub(r),
            at.y.wrapping_sub(r),
            at.x.wrapping_add(r),
            at.y.wrapping_add(r),
        );
        let origin = Origin {
            x: at.x,
            y: at.y,
            unit: Some(u),
        };
        let pos = |x: Slot| {
            let q = self.unit_pos(x);
            (q.x, q.y)
        };
        self.finder.nearest(origin, area, pos, |c| {
            c != u && self.units_are_enemies(u, c) && self.has_attack_capability(c)
        })
    }

    /// Immediate Unload for a transport carrying units: true.
    fn ai_unload(&mut self, u: Slot) -> bool {
        if !self.loaded_units(u) {
            return false;
        }
        self.ai_transport_unload(u);
        true
    }

    /// Immediate Unload (`aud-4692-f22239` f22312, `aud-22-f26383` f29510).
    fn ai_transport_unload(&mut self, u: Slot) {
        self.issue_immediate_order_without_target(u, UNLOAD);
    }

    /// A Dropship at full hit points or a Shuttle: back to the nearest town region, else
    /// unload what it carries.
    fn ai_transport_home(&mut self, u: Slot) -> bool {
        self.ai_try_retreat_to_nearest_town_region(u) || self.ai_unload(u)
    }

    fn issue_targeting(&mut self, u: Slot, order: OrderId, t: Slot) {
        self.issue_immediate_order_targeting(u, order, t);
    }

    fn issue_at(&mut self, u: Slot, order: OrderId, pos: Point) {
        let target = Target {
            pos,
            unit: Slot::NONE,
        };
        self.issue_immediate_order(u, order, target, NO_FOW);
    }

    /// The Vulture: with Spider Mines usable, a mine at a drawn spot near one of the player's
    /// owned or important town regions.
    fn ai_lay_mine(&mut self, u: Slot) -> bool {
        let p = self.units[u].player;
        if !self.check_tech_use_requirements(SPIDER_MINES, p, u) {
            return false;
        }
        let Some(at) = self.find_ai_spider_mine_position(u) else {
            return false;
        };
        self.issue_at(u, PLACE_MINE, at);
        true
    }

    /// `find_ai_spider_mine_position(vulture)`: of the player's regions in state
    /// 4 or 5 with flag 0x01 or 0x40, one drawn (source 0x2C), its centre moved by two draws
    /// (0x2D, 0x2E) of -256..=255 each and clamped to the map; it fails off the Vulture's
    /// ground group, in an unwalkable region, or with one of the player's Spider Mines in the
    /// 0x60 box around it.
    fn find_ai_spider_mine_position(&mut self, u: Slot) -> Option<Point> {
        let p = self.units[u].player;
        if usize::from(p) >= super::PLAYERS {
            self.mark_ai_player_past_7();
            return None;
        }
        let mut regions = [0u16; 5000];
        let mut n = 0;
        for r in 1..self.ai().region_count {
            let reg = self.ai().region(p, r);
            if matches!(reg.state, 4 | 5) && reg.flags & (rflag::OWNED | rflag::IMPORTANT) != 0 {
                regions[n] = r;
                n += 1;
            }
        }
        if n == 0 {
            return None;
        }
        let r = regions[usize::from(self.rng.draw()) % n];
        let c = self.region_centre(r);
        let x = i32::from(c.x) + (i32::from(self.rng.draw()) & 0x1ff) - 0x100;
        let y = i32::from(c.y) + (i32::from(self.rng.draw()) & 0x1ff) - 0x100;
        let (w, h) = self.map_size_i32();
        let at = Point::new(x.clamp(0, w - 1) as i16, y.clamp(0, h - 1) as i16);
        let there = self.region_at_point(at);
        let terrain = self.world.terrain()?;
        let all = terrain.regions().regions();
        let group = |r: u16| all[usize::from(r)].group;
        if group(self.unit_region(u)) != group(there) || !self.walkable_region(there) {
            return None;
        }
        let rect = Rect::new(
            at.x.wrapping_sub(0x60),
            at.y.wrapping_sub(0x60),
            at.x.wrapping_add(0x60),
            at.y.wrapping_add(0x60),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let mined = found.iter().any(|&m| {
            let x = &self.units[m];
            x.unit_id.0 == SPIDER_MINE && x.player == p
        });
        self.query.give(found);
        (!mined).then_some(at)
    }

    /// A Siege Tank with guard AI that does not go home sieges, with the tech and an empty
    /// queue.
    fn ai_guard_siege(&mut self, u: Slot) -> bool {
        if !matches!(self.unit_ai(u), UnitAi::Guard(_)) || self.ai_return_home(u) {
            return false;
        }
        let p = self.units[u].player;
        if !self.check_tech_use_requirements(TANK_SIEGE_MODE, p, u)
            || !self.units[u].order_queue.is_empty()
        {
            return false;
        }
        self.issue_immediate_order_without_target(u, SIEGE_MODE);
        true
    }

    /// The Arbiter: Attack Move to the first unit of its player in the 0x280 box around it
    /// that has a previous attacker and is not a building (`c4342` f73522).
    fn ai_arbiter_assist(&mut self, u: Slot) -> bool {
        let at = self.unit_pos(u);
        let p = self.units[u].player;
        let rect = Rect::new(
            at.x.wrapping_sub(0x280),
            at.y.wrapping_sub(0x280),
            at.x.wrapping_add(0x280),
            at.y.wrapping_add(0x280),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let hit = found.iter().copied().find(|&c| {
            let x = &self.units[c];
            x.player == p && x.previous_attacker.is_some() && !self.unit_is_building(c)
        });
        self.query.give(found);
        let Some(c) = hit else {
            return false;
        };
        let to = self.unit_pos(c);
        self.issue_at(u, ATTACK_MOVE, to);
        true
    }

    /// The Shield Battery, with 50 energy or more: Recharge Shields (area) at the first unit
    /// of the player's list it can recharge, with no previous attacker, outside an AI attack
    /// region and with 40 shields or fewer. The turn goes on either way.
    fn ai_battery_recharge(&mut self, b: Slot) {
        if self.units[b].energy >> 8 < 50 {
            return;
        }
        let p = self.units[b].player;
        let hit = self.units.player_units(p).find(|&c| {
            let x = &self.units[c];
            self.can_shield_battery_recharge(c, b)
                && x.previous_attacker.is_none()
                && !self.ai_in_attack_region(c, false)
                && x.shields >> 8 <= 40
        });
        if let Some(c) = hit {
            let to = self.unit_pos(c);
            self.issue_at(b, RECHARGE_SHIELDS_AREA, to);
        }
    }

    /// `unit_is_in_ai_attack_region(unit, narrow)`: a unit with military AI
    /// whose region is in state 1 or 2, or, unless narrow, 8 or 9.
    pub(super) fn ai_in_attack_region(&self, u: Slot, narrow: bool) -> bool {
        let UnitAi::Military(m) = self.unit_ai(u) else {
            return false;
        };
        let (p, r) = self.ai().military.rec[usize::from(m)].region;
        // `add_military_ai` makes no record of a player past 7; the bound says so.
        if usize::from(p) >= super::PLAYERS {
            return false;
        }
        match self.ai().region(p, r).state {
            1 | 2 => true,
            8 | 9 => !narrow,
            _ => false,
        }
    }

    /// `find_nearest_unit_in_ai_search_bounds(unit)`: over the whole map, the
    /// nearest worker of the unit's player, not in a transport, that is its town's repair SCV.
    fn find_nearest_repair_scv(&mut self, u: Slot) -> Option<Slot> {
        let (w, h) = self.map_size_i32();
        let area = Rect::new(0, 0, w as i16, h as i16);
        let at = self.unit_pos(u);
        let origin = Origin {
            x: at.x,
            y: at.y,
            unit: Some(u),
        };
        let pos = |x: Slot| {
            let q = self.unit_pos(x);
            (q.x, q.y)
        };
        let p = self.units[u].player;
        let mut odd = false;
        let near = self.finder.nearest(origin, area, pos, |c| {
            let x = &self.units[c];
            if x.player != p
                || units::SPECIAL_ABILITY_FLAGS[x.unit_id.index()] & special_ability::WORKER == 0
                || x.status_flags & status::LOADED != 0
            {
                return false;
            }
            match x.held.ai {
                UnitAi::Worker(wk) => {
                    let ai = self.ai();
                    let t = ai.workers.rec[usize::from(wk)].town;
                    ai.towns.rec[usize::from(t)].building_scv == c
                }
                // The game has no defined result here: never this unit.
                UnitAi::Military(_) | UnitAi::None => false,
                // Unreachable: AI flag 0x2 refuses workers guard AI, and a cancelled Drone
                // rejoins its town as a worker.
                _ => {
                    odd = true;
                    false
                }
            }
        });
        if odd {
            self.ai_unbuilt("a worker with guard or building AI as a repair SCV");
        }
        near
    }

    /// The race tails of 0x9C, by the unit's type: a damaged Terran machine follows its town's
    /// repair SCV (and, finding none, ends the turn); a Siege Tank sieges; a burrowable unit
    /// other than a Drone burrows.
    pub(super) fn ai_race_tail(&mut self, u: Slot) {
        if self.removed_or_dying(u) {
            return;
        }
        let id = self.units[u].unit_id;
        let flags = units::SPECIAL_ABILITY_FLAGS[id.index()];
        if crate::command::race_of(id) == 1
            && flags & special_ability::MECHANICAL != 0
            && self.ai_seeks_repair(u)
        {
            if let Some(t) = self.find_nearest_repair_scv(u) {
                self.issue_targeting(u, FOLLOW, t);
            }
            return;
        }
        if id.0 == SIEGE_TANK {
            return self.ai_maybe_siege(u);
        }
        if flags & special_ability::BURROWABLE != 0 {
            self.ai_try_burrow(u);
        }
    }

    /// The damaged machine's remaining tests: outside an AI attack region, damaged (displayed
    /// hit points), able to move, unplagued, unirradiated, not a worker.
    fn ai_seeks_repair(&self, u: Slot) -> bool {
        let r = &self.units[u];
        !self.ai_in_attack_region(u, false)
            && hp_displayed(r) != max_hp_displayed(self, r)
            && r.status_flags & status::CAN_MOVE != 0
            && r.effects.plague == 0
            && r.effects.irradiate == 0
            && units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()] & special_ability::WORKER == 0
    }

    /// Standing at its move target in 0x9C or Guard.
    fn ai_idle_at_target(&self, u: Slot) -> bool {
        matches!(self.units[u].order.0, 0x9c | 0x02) && self.at_move_target(u)
    }

    /// `ai_maybe_order_siege_mode`: outside a campaign, an idle tank with the
    /// tech sieges (`scn-ai-tank-military`: tanks with military AI at their staging region).
    fn ai_maybe_siege(&mut self, u: Slot) {
        let p = self.units[u].player;
        if usize::from(p) >= super::PLAYERS || self.campaign(p) || !self.ai_idle_at_target(u) {
            return;
        }
        if self.check_tech_use_requirements(TANK_SIEGE_MODE, p, u) {
            self.issue_immediate_order_without_target(u, SIEGE_MODE);
        }
    }

    /// `ai_try_ability_from_unit_state` (its preamble is anti-tamper code that
    /// changes no game state): an idle burrower other than a Drone, not burrowed, with
    /// Burrowing, burrows.
    fn ai_try_burrow(&mut self, u: Slot) {
        if self.units[u].status_flags & status::BURROWED != 0
            || self.units[u].unit_id.0 == DRONE
            || !self.ai_idle_at_target(u)
        {
            return;
        }
        let p = self.units[u].player;
        if self.check_tech_use_requirements(BURROWING, p, u) {
            self.issue_immediate_order_without_target(u, BURROW);
        }
    }

    /// Burrowed (0x75) for a unit with AI (`order_burrowed`), past its gate: when
    /// the order timer has run out it is reloaded to 7 and the unit casts or retargets (an
    /// attack order on a burrowed unit unburrows it first).
    pub(crate) fn ai_burrowed_turn(&mut self, u: Slot) {
        if self.unit_ai(u) == UnitAi::None || self.units[u].order_timer != 0 {
            return;
        }
        self.units[u].order_timer = 7;
        if !self.ai_spell_cast(u, false) {
            self.ai_update_attack_target(u, true);
        }
    }
}
