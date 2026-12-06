//! The interpreters on stock programs (`production.md` 1.2).

use super::*;
use crate::testkit;
use broodling_rules::requirements::Op;

const SCV: UnitId = UnitId(7);
const CC: UnitId = UnitId(0x6a);
const PROBE: UnitId = UnitId(0x40);

/// A completed, landed unit of `id` for player 0, counted.
fn unit(g: &mut Game, id: UnitId) -> Slot {
    let u = g.create_unit(id, 500, 500, 0).expect("created");
    g.units[u].status_flags |= status::COMPLETED;
    g.count_completed(u, 1, false);
    u
}

#[test]
fn the_scv_program_is_the_command_center_idle_and_landed() {
    assert_eq!(
        UNITS.program(SCV.index()),
        Some(
            &[
                Op::CurrentUnitIs(CC),
                Op::NotConstructing,
                Op::Landed,
                Op::End
            ][..]
        )
    );
    let mut g = testkit::game();
    let cc = unit(&mut g, CC);
    assert!(g.check_unit_requirements(SCV, 0, cc));
    assert!(
        !g.check_unit_requirements(SCV, 1, cc),
        "another player's building"
    );
    // A full queue position 4 refuses before the program.
    g.units[cc].build_queue[4] = SCV.0;
    assert!(!g.check_unit_requirements(SCV, 0, cc));
    g.units[cc].build_queue[4] = NONE_TYPE;
    // Not landed: the program's 0xFF05 fails.
    g.units[cc].status_flags &= !status::GROUNDED_BUILDING;
    assert!(!g.check_unit_requirements(SCV, 0, cc));
}

#[test]
fn a_mismatched_current_unit_fails_under_both_rules() {
    let mut g = testkit::game();
    let scv = unit(&mut g, SCV);
    let _cc = unit(&mut g, CC);
    assert!(!g.check_unit_requirements(SCV, 0, scv));
    g.ruleset.current_unit_requirement = CurrentUnitRequirement::Legacy;
    assert!(!g.check_unit_requirements(SCV, 0, scv));
}

#[test]
fn harvest_orders_need_a_worker_and_move_needs_a_right_click_action() {
    let mut g = testkit::game();
    let probe = unit(&mut g, PROBE);
    let cc = unit(&mut g, CC);
    assert!(g.check_order_requirements(OrderId(0x55), 0, probe));
    assert!(
        !g.check_order_requirements(OrderId(0x55), 0, cc),
        "not a worker"
    );
    assert!(g.check_order_requirements(OrderId(0x06), 0, probe));
    assert!(
        !g.check_order_requirements(OrderId(0x06), 0, cc),
        "a landed building has no eligible right-click action"
    );
    assert!(
        !g.check_order_requirements(OrderId(0x06), 1, probe),
        "not the owner"
    );
    g.units[probe].status_flags |= status::HALLUCINATION;
    assert!(
        g.check_order_requirements(OrderId(0x06), 0, probe),
        "0xFF1E allows it"
    );
    assert!(
        !g.check_order_requirements(OrderId(0x55), 0, probe),
        "no 0xFF1E"
    );
}

/// An SCV constructing (0x21) is in a selection that right clicks a mineral; the game leaves it
/// building.
#[test]
fn a_constructing_scv_takes_only_stop() {
    let mut g = testkit::game();
    let scv = unit(&mut g, SCV);
    assert!(g.check_order_requirements(OrderId(0x55), 0, scv));
    g.units[scv].order = OrderId(0x21);
    assert!(!g.check_order_requirements(OrderId(0x55), 0, scv));
    assert!(!g.check_order_requirements(OrderId(0x06), 0, scv));
    assert!(g.check_order_requirements(OrderId(0x01), 0, scv));
    let archon = unit(&mut g, UnitId(0x44));
    g.units[archon].order = OrderId(0x6a);
    assert!(
        !g.check_order_requirements(OrderId(0x01), 0, archon),
        "a merging archon takes not even Stop"
    );
}

/// The research and upgrade preambles leave the codes the computer AI reads: a level at its
/// maximum (0xE) and one in progress (0xC) keep a request, a researched tech (0xD, always under
/// Medieval Man) or an unavailable one (2) discards it.
#[test]
fn research_and_upgrade_refusals_leave_their_codes() {
    let mut g = testkit::game();
    let bay = unit(&mut g, UnitId(0x7a));
    let code = |g: &Game| g.requirement_error;
    assert!(g.check_upgrade_requirements(7, 0, bay));
    assert!(!g.check_upgrade_requirements(61, 0, bay));
    assert_eq!(code(&g), 0x12);
    assert!(!g.check_upgrade_requirements(7, 1, bay));
    assert_eq!(code(&g), 1);
    g.players.upgrading[0] |= 1 << 7;
    assert!(!g.check_upgrade_requirements(7, 0, bay));
    assert_eq!(code(&g), 0xc);
    g.players.upgrading[0] = 0;
    g.players.upgrade_level[0][7] = g.players.upgrade_max[0][7];
    assert!(!g.check_upgrade_requirements(7, 0, bay));
    assert_eq!(code(&g), 0xe);

    let academy = unit(&mut g, UnitId(0x70));
    assert!(g.check_tech_research_requirements(0, 0, academy));
    assert_eq!(code(&g), 0);
    assert!(!g.check_tech_research_requirements(0x2c, 0, academy));
    assert_eq!(code(&g), 0x11);
    g.players.cheat_flags |= MEDIEVAL_MAN;
    assert!(!g.check_tech_research_requirements(0, 0, academy));
    assert_eq!(code(&g), 0xd);
    g.players.cheat_flags = 0;
    g.players.tech_available[0][0] = 0;
    assert!(!g.check_tech_research_requirements(0, 0, academy));
    assert_eq!(code(&g), 2);
}

const LARVA: UnitId = UnitId(0x23);
const HYDRALISK: UnitId = UnitId(0x26);
const DRONE: UnitId = UnitId(0x29);
const LURKER: UnitId = UnitId(0x67);
const MOVE: OrderId = OrderId(0x06);
const UNIT_MORPH: OrderId = OrderId(0x2a);
const LURKER_ASPECT: u8 = 0x20;

fn queue(g: &mut Game, unit: Slot, order: OrderId) {
    let queued = crate::orders::QueuedOrder {
        order,
        ..Default::default()
    };
    g.append_order(unit, queued);
}

/// ShieldBattery's `UnstartedMorphRefusesOrders`: a Hydralisk whose paid Lurker morph waits in
/// its order queue, or is current and yet to run, passes neither check from logic version 8.
#[test]
fn a_paid_unstarted_morph_refuses_orders_and_tech_use_from_logic_version_8() {
    let mut g = testkit::game();
    g.players.tech_researched[0][usize::from(LURKER_ASPECT)] = 1;
    let hydralisk = unit(&mut g, HYDRALISK);
    let takes = |g: &mut Game| {
        let order = g.check_order_requirements(MOVE, 0, hydralisk);
        let tech = g.check_tech_use_requirements(LURKER_ASPECT, 0, hydralisk);
        assert_eq!(order, tech);
        order
    };
    g.units[hydralisk].build_queue[0] = LURKER.0;
    queue(&mut g, hydralisk, MOVE);
    queue(&mut g, hydralisk, UNIT_MORPH);
    g.play.logic.version = 7;
    assert!(takes(&mut g), "the game's own rule");
    g.play.logic.version = 8;
    assert!(!takes(&mut g), "the morph waits in the queue");

    g.clear_order_queue(hydralisk);
    assert!(takes(&mut g), "a build queue entry with no morph order");
    g.units[hydralisk].order = UNIT_MORPH;
    assert!(!takes(&mut g), "the morph order has yet to run");
    g.units[hydralisk].order_state = 1;
    queue(&mut g, hydralisk, UNIT_MORPH);
    assert!(takes(&mut g), "a current morph order hides a queued one");
    g.units[hydralisk].order_state = 0;
    g.units[hydralisk].current_build_slot = 1;
    assert!(takes(&mut g), "the entry is not the current slot's");
    g.units[hydralisk].current_build_slot = 0;
    g.units[hydralisk].status_flags &= !status::COMPLETED;
    assert!(
        !takes(&mut g),
        "the checks' own refusal of an incomplete unit"
    );

    // Another type in the same state is not held.
    let drone = unit(&mut g, DRONE);
    g.units[drone].build_queue[0] = DRONE.0;
    g.units[drone].order = UNIT_MORPH;
    assert!(g.check_order_requirements(MOVE, 0, drone));
}

/// A Stop in the same turn as a larva's morph command: the game replaces the Unit Morph order
/// and keeps the Drone's cost; from logic version 8 the larva refuses the Stop and morphs.
#[test]
fn a_stop_behind_the_morph_command_loses_the_morph_before_logic_version_8() {
    for (version, kept) in [(0, false), (7, false), (8, true)] {
        let mut g = testkit::game();
        g.play.logic.version = version;
        let larva = unit(&mut g, LARVA);
        g.players.minerals[0] = 50;
        g.players.completed.supply[0][0] = 2;
        g.selections.units[0][0] = larva;
        g.unique_command_user = 0;
        g.command_unit_morph(0, DRONE);
        assert_eq!(g.units[larva].order, UNIT_MORPH);
        assert_eq!(g.players.minerals[0], 0);
        g.command_stop(0, false);
        assert_eq!(g.units[larva].order == UNIT_MORPH, kept, "{version}");
        assert_eq!(g.players.minerals[0], 0, "no refund either way");
    }
}

/// The Heal and Place Mine order bodies take any result but 0. A group that counts nothing ends
/// the check with -1, an op that fails it with 0.
#[test]
fn an_unmet_group_is_not_a_refusal() {
    const SPIDER_MINES: u8 = 3;
    let mut g = testkit::game();
    let vulture = unit(&mut g, UnitId(2));
    g.units[vulture].mine_count = 3;
    assert!(!g.check_tech_use_requirements(SPIDER_MINES, 0, vulture));
    assert!(
        g.tech_use_not_refused(SPIDER_MINES, 0, vulture),
        "not researched: -1"
    );
    assert_eq!(g.requirement_error, 8);
    g.players.tech_researched[0][usize::from(SPIDER_MINES)] = 1;
    assert!(g.check_tech_use_requirements(SPIDER_MINES, 0, vulture));
    g.units[vulture].mine_count = 0;
    assert!(
        !g.tech_use_not_refused(SPIDER_MINES, 0, vulture),
        "no mines: 0"
    );
    let marine = unit(&mut g, UnitId(0));
    g.units[marine].mine_count = 3;
    assert!(
        !g.tech_use_not_refused(SPIDER_MINES, 0, marine),
        "a pending mismatch: 0"
    );
    assert_eq!(g.requirement_error, 0x19);

    // ShieldBattery's hook turns only a result of 1.
    let hydralisk = unit(&mut g, HYDRALISK);
    g.units[hydralisk].build_queue[0] = LURKER.0;
    g.units[hydralisk].order = UNIT_MORPH;
    g.play.logic.version = 8;
    assert!(g.tech_use_not_refused(LURKER_ASPECT, 0, hydralisk));
    g.players.tech_researched[0][usize::from(LURKER_ASPECT)] = 1;
    assert!(!g.tech_use_not_refused(LURKER_ASPECT, 0, hydralisk));
}
