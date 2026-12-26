//! Zerg construction (`construction.md` 1.5.1 to 1.5.4): the Drone's Build, Land and Build
//! orders, the Drone becoming the building, and the building's Zerg Build Self.

use crate::events::{Action, Phase, Refusal, point};
use crate::flingy::Target;
use crate::game::{Game, Inexact};
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::orders::id;
use crate::production::NO_UNIT;
use crate::sprite::Placement;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::{ImageId, OrderId, UnitId};

const DRONE: u16 = 0x29;
const EXTRACTOR: u16 = 0x95;
const DRONE_LAND: OrderId = OrderId(0x46);
const DRONE_BUILD: OrderId = OrderId(0x1a);
const ZERG_BUILD_SELF: OrderId = OrderId(0x2d);
const BUILDING_MORPH: OrderId = OrderId(0x2b);
/// The order signal the building's iscript sends when its last animation ends.
const BUILT: u8 = 4;
/// The shadow's y offset while a Drone is on the ground.
const DRONE_SHADOW: i8 = 7;
/// The image under a gas building while it is built.
const GAS_BUILDING_BASE: ImageId = ImageId(0x159);
/// Order flag 4: die without the Death animation (`kill_unit_without_death_animation`).
const NO_DEATH_ANIMATION: u8 = 0x4;
/// Button sets of a Zerg building under construction, without and with a rally point, and of a
/// building morphing.
const BUILDING_CARD: u16 = 0xe9;
const BUILDING_RALLY_CARD: u16 = 0xea;
const MORPHING_CARD: u16 = 0xec;

use super::is_morph_result;

impl Game {
    /// `issue_build_order`'s Drone test: a Drone landing for good (0x46, not interruptible) or
    /// already building (0x1A) ignores a Build command.
    pub(crate) fn drone_ignores_build(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        let locked = status::ORDER_NOT_INTERRUPTIBLE | status::NO_BREAK;
        u.unit_id.0 == DRONE
            && ((u.order == DRONE_LAND && u.status_flags & locked != 0) || u.order == DRONE_BUILD)
    }

    /// Drone Start Build (0x19, `order_drone_build`), gated: Land at the target now,
    /// then Build there queued.
    pub(crate) fn order_drone_start_build(&mut self, unit: Slot) {
        let pos = self.units[unit].order_target.pos;
        let at = Target {
            pos,
            unit: Slot::NONE,
        };
        self.issue_immediate_order(unit, DRONE_LAND, at, NO_FOW);
        self.prepare_issue_order(unit, DRONE_BUILD, at, NO_FOW, false);
    }

    /// The queued building type, or `None` with the run marked inexact when there is none: a
    /// targeted order command can give Drone Build or Building Morph to a unit with no building
    /// queued, which has no defined result. Found by the `play_orders` fuzz target.
    fn drone_building(&mut self, unit: Slot) -> Option<UnitId> {
        let u = &self.units[unit];
        let ty = UnitId(u.build_queue[usize::from(u.current_build_slot) % 5]);
        if ty.index() < units::PLACEBOX_SIZE.len() {
            return Some(ty);
        }
        self.mark_inexact(Inexact::NonStock(
            "a Drone or building order with nothing queued",
        ));
        None
    }

    /// `update_building_placement_state` at the footprint around `(x, y)`, forced (1.1.6). The
    /// tile is the signed division, rounding toward 0.
    fn drone_placement(&mut self, unit: Slot, ty: UnitId, x: i16, y: i16) -> u8 {
        let [pw, ph] = units::PLACEBOX_SIZE[ty.index()].map(i32::from);
        let tx = ((i32::from(x) - pw / 2) / 32) as i16;
        let ty_tile = ((i32::from(y) - ph / 2) / 32) as i16;
        let player = self.units[unit].player;
        self.placement_state_forced(unit, player, (tx, ty_tile, ty), true, true)
    }

    /// Drone Land (0x46, `order_drone_land`), gated. Each step waits on its move
    /// target being set: a computer's Drone whose move is refused for a transport has Pick Up
    /// (0x60) in front by then, whose state stays 0.
    pub(crate) fn order_drone_land(&mut self, unit: Slot) {
        self.ai_builder_gathering(unit);
        match self.units[unit].order_state {
            0 => {
                let p = self.units[unit].order_target.pos;
                let to = crate::geom::Point::new(p.x, p.y.wrapping_sub(7));
                if self.set_unit_move_target_position(unit, to) {
                    self.units[unit].order_state = 1;
                }
            }
            1 => self.drone_land_arrive(unit),
            2 => self.drone_land_settle(unit),
            _ => {}
        }
    }

    /// The failure of state 1: drop a queued Build and go idle.
    fn drone_land_fail(&mut self, unit: Slot, ty: u16, reason: Refusal) {
        if ty != NO_UNIT {
            let site = point(self.units[unit].order_target.pos);
            self.event_refused(unit, Action::Build(ty), site, Phase::Arrival, reason);
        }
        if self.first_queued(unit) == Some(DRONE_BUILD) {
            let head = self.units[unit].order_queue.head();
            self.remove_queued_order(unit, head);
        }
        let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
        self.issue_immediate_order_without_target(unit, idle);
    }

    /// State 1: at the move target, test the spot, then step onto it.
    fn drone_land_arrive(&mut self, unit: Slot) {
        let r = self.reached(unit);
        if r == 0 {
            return;
        }
        let target = self.units[unit].order_target.pos;
        let u = &self.units[unit];
        let (ty, placement) = if u.build_queue[usize::from(u.current_build_slot) % 5] == NO_UNIT {
            (NO_UNIT, self.placement_state_nothing_queued(unit, target))
        } else {
            let Some(ty) = self.drone_building(unit) else {
                return self.drone_land_fail(unit, NO_UNIT, Refusal::Requirements);
            };
            (ty.0, self.drone_placement(unit, ty, target.x, target.y))
        };
        if ty == EXTRACTOR && r == 1 {
            if placement != 0 {
                return self.drone_land_fail(unit, ty, Refusal::Placement(placement));
            }
            if let Some(geyser) = self.geyser_in_tile(target)
                && self.units_within(unit, geyser, 32)
            {
                return self.drone_onto_geyser(unit, target);
            }
        }
        if placement != 0 {
            return self.drone_land_fail(unit, ty, Refusal::Placement(placement));
        }
        if r == 2 {
            return self.drone_land_fail(unit, ty, Refusal::Stuck);
        }
        let exact = self.units[unit].flingy.exact_position;
        if !crate::orders::position_in_range(exact, target, 128) {
            return self.drone_land_fail(unit, ty, Refusal::OutOfRange);
        }
        // A refused move still lands a Drone already uninterruptible or unbreakable.
        if !self.set_unit_move_target_position(unit, target)
            && self.units[unit].status_flags & (status::ORDER_NOT_INTERRUPTIBLE | status::NO_BREAK)
                == 0
        {
            return;
        }
        let sprite = self.units[unit].flingy.sprite;
        self.freeze_shadow(sprite, true);
        self.units[unit].status_flags |= status::ORDER_NOT_INTERRUPTIBLE;
        self.units[unit].order_state = 2;
    }

    /// State 1 beside a geyser for an Extractor: the Drone leaves the ground, queues its
    /// collision reset and idle order, and climbs onto the target.
    fn drone_onto_geyser(&mut self, unit: Slot, target: crate::geom::Point) {
        self.units[unit].status_flags &= !status::GROUND_UNIT;
        let e = units::ELEVATION_LEVEL[self.units[unit].unit_id.index()];
        let sprite = self.units[unit].flingy.sprite;
        self.set_sprite_elevation(sprite, e.wrapping_add(1));
        let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
        for o in [id::RESET_COLLISION, idle] {
            self.prepare_issue_order(unit, o, Target::default(), NO_FOW, false);
        }
        if self.set_unit_move_target_position(unit, target) {
            self.units[unit].status_flags |= status::ORDER_NOT_INTERRUPTIBLE;
            self.units[unit].order_state = 2;
        }
    }

    /// State 2: on arriving, the Build order takes over, or the Drone gives up.
    fn drone_land_settle(&mut self, unit: Slot) {
        let r = self.reached(unit);
        if r == 0 {
            return;
        }
        let sprite = self.units[unit].flingy.sprite;
        self.set_shadow_y_offset(sprite, 0);
        self.freeze_shadow(sprite, false);
        let build_next = self.first_queued(unit) == Some(DRONE_BUILD);
        if r == 2 {
            if build_next {
                let head = self.units[unit].order_queue.head();
                self.remove_queued_order(unit, head);
            }
        } else if build_next {
            let target = self.units[unit].order_target.pos;
            self.move_unit(unit, target);
            return self.begin_next_clearing(unit);
        }
        self.drone_back_up(unit);
    }

    /// The Drone stands up again: shadow at 7, the collision reset ahead of its next order.
    fn drone_back_up(&mut self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        self.set_shadow_y_offset(sprite, DRONE_SHADOW);
        self.prepend_order(unit, id::RESET_COLLISION, Target::default());
        self.begin_next_clearing(unit);
    }

    /// Drone Build (0x1A, `order_drone_build2`), every frame.
    pub(crate) fn order_drone_build(&mut self, unit: Slot) {
        let pos = self.unit_pos(unit);
        if pos != self.units[unit].order_target.pos {
            return self.drone_back_up(unit);
        }
        let Some(ty) = self.drone_building(unit) else {
            return self.drone_back_up(unit);
        };
        let player = self.units[unit].player;
        let code = self.drone_placement(unit, ty, pos.x, pos.y);
        let refusal = if code != 0 {
            Some(Refusal::Placement(code))
        } else if self.unit_pos(unit) != self.units[unit].order_target.pos {
            Some(Refusal::Moved)
        } else if !self.can_afford(player, ty) {
            Some(self.afford_refusal(player, ty, true))
        } else {
            None
        };
        if let Some(reason) = refusal {
            let action = Action::Build(ty.0);
            self.event_refused(unit, action, point(pos), Phase::Arrival, reason);
            return self.drone_back_up(unit);
        }
        self.spend_unit_cost(player, ty);
        // A carried powerup is dropped, then put back at its home once the Drone has gone on,
        // whichever way that went.
        let powerup = self.units[unit].worker.powerup;
        let carried = powerup.is_some();
        if carried {
            self.drop_powerup(unit);
        }
        if ty.0 == EXTRACTOR {
            self.drone_build_extractor(unit, ty);
        } else {
            self.event_construction(unit, unit, ty);
            self.count_completed(unit, -1, false);
            self.units[unit].status_flags &= !status::COMPLETED;
            self.transform_unit(unit, ty);
            self.reset_worker_ai_town_membership(unit);
            self.init_zerg_building(unit);
        }
        if carried {
            let home = self.units[powerup].powerup.origin;
            self.move_unit(powerup, home);
        }
    }

    /// The Extractor branch of 0x1A: the geyser becomes the Extractor and the Drone is removed
    /// without a death animation; with no geyser the Drone stands up again, its cost spent.
    fn drone_build_extractor(&mut self, unit: Slot, ty: UnitId) {
        let Some(extractor) = self.build_refinery(unit, ty) else {
            let sprite = self.units[unit].flingy.sprite;
            self.set_shadow_y_offset(sprite, DRONE_SHADOW);
            self.freeze_shadow(sprite, true);
            let p = self.unit_pos(unit);
            self.set_facing_target(unit, crate::geom::Point::new(p.x, p.y.wrapping_sub(7)));
            self.prepend_order(unit, id::RESET_COLLISION, Target::default());
            return self.begin_next_clearing(unit);
        };
        self.add_building_ai(unit, extractor);
        self.event_construction(unit, extractor, ty);
        self.units[unit].order_flags |= NO_DEATH_ANIMATION;
        self.kill_unit(unit);
        self.init_zerg_building(extractor);
        let sprite = self.units[extractor].flingy.sprite;
        if sprite.is_some() {
            self.create_image(sprite, GAS_BUILDING_BASE, (0, 0), Placement::AfterMain);
        }
    }

    /// `initialize_zerg_building_construction`: recession stops under the new
    /// building's footprint (creep.md 3.5).
    fn init_zerg_building(&mut self, unit: Slot) {
        self.stop_recession(unit);
        let card = if crate::command::can_rally(self.units[unit].unit_id.0) {
            BUILDING_RALLY_CARD
        } else {
            BUILDING_CARD
        };
        self.set_buttons(unit, card);
        self.switch_construction_image(unit, true);
        let max = self.unit_hit_points(self.units[unit].unit_id.index()) as u32;
        self.units[unit].flingy.hp = (max / 10) as i32;
        self.issue_immediate_order_without_target(unit, ZERG_BUILD_SELF);
        let u = &mut self.units[unit];
        u.build_queue[usize::from(u.current_build_slot) % 5] = NO_UNIT;
    }

    /// Zerg Build Self (0x2D, `order_zerg_build_self`), every frame.
    pub(crate) fn order_zerg_build_self(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let queued = u.build_queue[usize::from(u.current_build_slot) % 5];
        let q = if is_morph_result(queued) {
            UnitId(queued)
        } else {
            u.unit_id
        };
        let bt = u32::from(self.unit_build_time(q.index()));
        let remaining = u32::from(u.remaining_build_time);
        match u.order_state {
            0 => {
                if remaining < (bt * 3) >> 2 {
                    self.units[unit].order_state = 1;
                }
            }
            1 => {
                if self.units[unit].unit_id.0 == EXTRACTOR {
                    let sprite = self.units[unit].flingy.sprite;
                    let base = self
                        .sprite_images(sprite)
                        .find(|&i| self.images[i].id == GAS_BUILDING_BASE);
                    if let Some(i) = base {
                        self.end_image(i);
                    }
                }
                self.unit_set_animation(unit, Animation::SpecialState1, true);
                self.units[unit].order_state = 2;
            }
            2 => {
                if remaining < bt >> 1 {
                    self.units[unit].order_state = 3;
                }
            }
            3 => {
                self.unit_set_animation(unit, Animation::SpecialState2, true);
                self.units[unit].order_state = 4;
            }
            4 => {
                if remaining == 0 {
                    self.units[unit].order_state = 5;
                }
            }
            5 => {
                self.unit_set_animation(unit, Animation::AlmostBuilt, true);
                self.units[unit].order_state = 6;
            }
            6 => return self.finish_zerg_building(unit, q),
            _ => {}
        }
        self.step_zerg_building(unit, q);
    }

    /// The shared tail of build self's states 0 to 5 and above 6: the timer, then
    /// unless it is a morph the hit point gain through `unit_add_hitpoints`. That moves damage
    /// flames only on a completed building, which a Zerg building in this order never is, so
    /// here it only adds and clamps.
    fn step_zerg_building(&mut self, unit: Slot, q: UnitId) {
        let step = self.build_time_step();
        let u = &mut self.units[unit];
        if u.remaining_build_time != 0 {
            u.remaining_build_time = u.remaining_build_time.saturating_sub(step);
        }
        if !is_morph_result(q.0) {
            let gain = i32::from(self.effective_build_gain(self.units[unit].build_gain.0));
            self.add_hitpoints(unit, gain);
        }
    }

    /// State 6: on the building's signal it completes and lays its creep.
    fn finish_zerg_building(&mut self, unit: Slot, q: UnitId) {
        let u = &mut self.units[unit];
        if u.flingy.order_signal & BUILT == 0 {
            return;
        }
        u.flingy.order_signal &= !BUILT;
        if is_morph_result(q.0) {
            // The old type leaves the completed counts, the new type keeps the hit points
            // gained by its higher maximum, and the build time is spent.
            let h = self.units[unit].flingy.hp;
            self.units[unit].status_flags |= status::COMPLETED;
            self.count_completed(unit, -1, false);
            self.units[unit].status_flags &= !status::COMPLETED;
            self.transform_unit(unit, q);
            let previous = UnitId(self.units[unit].previous_unit_id);
            let hp = self
                .unit_hit_points(q.index())
                .wrapping_sub(self.unit_hit_points(previous.index()))
                .wrapping_add(h);
            self.set_hp(unit, hp.max(0x100));
            self.units[unit].remaining_build_time = 0;
        }
        self.complete_unit_without_placement(unit);
        self.stop_recession(unit);
        self.unit_set_animation(unit, Animation::AlmostBuilt, true);
        let pos = self.unit_pos(unit);
        self.place_completion_creep(q, pos.x.into(), pos.y.into());
    }

    /// Building Morph (0x35, `recv_building_morph`): a single selected Zerg building
    /// (0x82..=0x98) toward a type in the same range that passes its requirements reserves the
    /// type (a building, so nothing is spent) and, unless already morphing, starts 0x2B.
    pub(crate) fn command_building_morph(&mut self, player: u8, t: UnitId) {
        let (sel, n) = self.command_selection();
        if n != 1 {
            return;
        }
        let unit = sel[0];
        let in_range = |id: u16| id.wrapping_sub(0x82) <= 0x16;
        if !in_range(self.units[unit].unit_id.0) || !in_range(t.0) {
            return;
        }
        if !self.check_unit_requirements(t, player, unit) {
            return self.event_declined(unit, player, Action::Morph(t.0), None, Phase::Command);
        }
        if !self.prepare_build_unit(unit, t) {
            return self.event_unqueued(unit, Action::Morph(t.0), t);
        }
        self.event_production_queued(unit, t);
        if self.units[unit].order != BUILDING_MORPH {
            self.issue_immediate_order_without_target(unit, BUILDING_MORPH);
        }
    }

    /// Building Morph (0x2B, `order_building_morph`), gated: without the cost the
    /// idle order is queued behind it and it retries at the next gate; with it, the cost is
    /// spent, the building loses its completed flag (its counters stay), shows its construction
    /// image and goes to Zerg Build Self.
    pub(crate) fn order_building_morph(&mut self, unit: Slot) {
        let q = self.drone_building(unit);
        let player = self.units[unit].player;
        let Some(q) = q.filter(|&q| self.can_afford(player, q)) else {
            if let Some(q) = q
                && self.events_enabled()
            {
                let reason = self.afford_refusal(player, q, true);
                self.event_production_stalled(unit, q, reason);
            }
            let idle = OrderId(units::RETURN_TO_IDLE[self.units[unit].unit_id.index()]);
            return self.issue_order_without_target(unit, idle, false);
        };
        self.spend_unit_cost(player, q);
        self.event_morph_started(unit, q);
        self.units[unit].status_flags &= !status::COMPLETED;
        self.set_buttons(unit, MORPHING_CARD);
        self.switch_construction_image(unit, true);
        self.units[unit].remaining_build_time = self.unit_build_time(q.index());
        self.issue_immediate_order_without_target(unit, ZERG_BUILD_SELF);
        self.unit_set_animation(unit, Animation::SpecialState1, true);
    }

    /// `place_creep_spreading_unit(type, x, y)` (`creep.md` 3.3).
    fn place_completion_creep(&mut self, ty: UnitId, x: i32, y: i32) {
        self.with_creep(|creep, _| creep.place_creep_spreading_unit(ty, x, y));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morph_results_are_the_five_building_morphs() {
        let all: Vec<u16> = (0..0xe4).filter(|&i| is_morph_result(i)).collect();
        assert_eq!(all, [0x84, 0x85, 0x89, 0x90, 0x92]);
    }

    /// A Zerg game on a blank 64 by 64 map.
    fn game() -> Game {
        use crate::setup::{GameSetup, MapSetup, PlayerSetup, player_kind, race};
        let mut players = [PlayerSetup::default(); 12];
        players[0] = PlayerSetup {
            kind: player_kind::HUMAN,
            race: race::ZERG,
            force: 0,
            storm_id: 0,
        };
        let s = GameSetup {
            seed: 7,
            limits: crate::limits::PoolLimits::EXTENDED,
            source: crate::ruleset::GameSource::Live,
            template: crate::setup::GameTemplate::melee(1, 0),
            players,
            multiplayer: false,
            shared_control: None,
            dispatch: crate::setup::Dispatch::Stock,
            logic: crate::setup::LogicVersion::default(),
            rules_overrides: None,
            ums: None,
            client: crate::ruleset::ClientBuild::Bits64,
            map: MapSetup {
                width: 64,
                height: 64,
                tileset: 0,
                tiles: vec![0; 64 * 64],
                ..MapSetup::default()
            },
        };
        let mut g = Game::start(&s).expect("starts");
        g.run_early_steps();
        g
    }

    /// Found by the `play_orders` fuzz target: a targeted order command gave a building order to
    /// a unit with no building queued.
    #[test]
    fn a_building_order_with_nothing_queued_marks_the_run() {
        for order in [DRONE_BUILD, BUILDING_MORPH] {
            let mut g = game();
            let id = if order == BUILDING_MORPH { 0x83 } else { DRONE };
            let unit = g.create_unit(UnitId(id), 600, 600, 0).expect("created");
            g.complete_unit_without_placement(unit);
            let at = Target {
                pos: g.unit_pos(unit),
                unit: Slot::NONE,
            };
            g.issue_immediate_order(unit, order, at, NO_FOW);
            for _ in 0..300 {
                g.step_frame(&[]);
            }
            let event = g.inexact().unwrap_or_else(|| {
                let u = &g.units[unit];
                panic!(
                    "{order:?} unmarked, the unit at {:?} {} {:?} {:?}",
                    u.order, u.order_state, u.flingy.position, u.flingy.move_target
                )
            });
            assert_eq!(
                event.reason,
                Inexact::NonStock("a Drone or building order with nothing queued"),
                "{order:?}"
            );
        }
    }

    /// A Drone's building starts where the Drone stands, at the supply that still counts the
    /// Drone, which leaves the count once it has become the building or, for an Extractor,
    /// died. An Extractor is a unit of its own, and its geyser takes its id back once it is gone.
    #[test]
    fn a_drone_building_starts_where_it_stands_at_the_supply_with_the_drone() {
        use crate::events::{Cause, Event, EventOptions};
        const HATCHERY: u16 = 0x83;
        const GEYSER: u16 = 0xbc;
        let drain = |g: &mut Game| g.drain_events().map(|r| r.event).collect::<Vec<_>>();
        // Each Drone stands at its building's center already, its type queued: the order's
        // last step, without the walk there.
        for (ty, x, y) in [(HATCHERY, 704, 688), (EXTRACTOR, 320, 288)] {
            let mut g = game();
            g.players.minerals[0] = 500;
            let geyser = g
                .create_unit(UnitId(GEYSER), 320, 288, 11)
                .expect("created");
            g.complete_unit_without_placement(geyser);
            let drone = g.create_unit(UnitId(DRONE), x, y, 0).expect("created");
            g.complete_unit_without_placement(drone);
            let other = g
                .create_unit(UnitId(DRONE), 1000, 1000, 0)
                .expect("created");
            g.complete_unit_without_placement(other);
            let u = &mut g.units[drone];
            u.build_queue[usize::from(u.current_build_slot) % 5] = ty;
            u.order_target.pos = crate::geom::Point::new(x, y);
            g.enable_events(EventOptions::default());
            let d = g.event_unit_id(drone).expect("followed");
            let gy = g.event_unit_id(geyser).expect("followed");
            g.order_drone_build(drone);
            g.step_frame(&[]);
            let all = drain(&mut g);
            let started = all.iter().find_map(|e| match *e {
                Event::BuildingStarted {
                    unit,
                    builder,
                    supply,
                    ..
                } => Some((unit, builder.id, supply)),
                _ => None,
            });
            let Some((unit, builder, supply)) = started else {
                panic!("{ty:#x}: {all:?}");
            };
            let seen = (unit.unit_type, unit.x, unit.y, builder, supply);
            assert_eq!(seen, (ty, x, y, d, 4), "{ty:#x}");
            assert!(
                !all.iter().any(|e| matches!(e, Event::UnitMorphed { .. })),
                "{all:?}"
            );
            // The Drone leaves the count, an Extractor's with its death on the next step.
            assert_eq!(g.players.all.supply[0][0], 2, "{ty:#x}");
            if ty == HATCHERY {
                assert_eq!(unit.id, d);
                continue;
            }
            assert_ne!(unit.id, gy);
            assert!(
                all.iter().any(|e| matches!(e, Event::UnitDied {
                    unit,
                    cause: Cause::Consumed,
                    ..
                } if unit.id == d)),
                "{all:?}"
            );
            // The Extractor holds the geyser's slot.
            g.kill_unit(geyser);
            for _ in 0..30 {
                g.step_frame(&[]);
            }
            let all = drain(&mut g);
            assert!(
                all.iter().any(
                    |e| matches!(e, Event::BuildingDestroyed { unit: gone, .. } if gone.id == unit.id)
                ),
                "{all:?}"
            );
            assert_eq!(g.event_unit_id(geyser), Some(gy));
        }
    }

    /// A Drone Land with nothing queued is built (`construction.md` 1.5.2).
    #[test]
    fn a_drone_land_with_nothing_queued_is_exact() {
        let mut g = game();
        let unit = g.create_unit(UnitId(DRONE), 600, 600, 0).expect("created");
        g.complete_unit_without_placement(unit);
        let mut pos = g.unit_pos(unit);
        pos.y += 7;
        let at = Target {
            pos,
            unit: Slot::NONE,
        };
        g.issue_immediate_order(unit, DRONE_LAND, at, NO_FOW);
        for _ in 0..300 {
            g.step_frame(&[]);
        }
        assert!(g.inexact().is_none(), "{:?}", g.inexact());
    }
}
