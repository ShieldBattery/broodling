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

/// Witness: Pole Star TvP f7193, SCV 3113 constructing (0x21) is in a selection that right
/// clicks a mineral; the game leaves it building.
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
