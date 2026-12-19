//! Issue and activation rules (orders spec 1.3, 1.4) on a bare unit record.

use super::*;
use crate::testkit;
use proptest::prelude::*;

/// A game with one unit record in slot 0, running Nothing, with no sprite.
fn game() -> (Game, Slot) {
    let mut g = testkit::game();
    let s = Slot::new(0);
    g.units[s].order = id::NOTHING;
    (g, s)
}

fn queue(g: &Game, s: Slot) -> Vec<u8> {
    g.order_queue(s).map(|o| o.order.0).collect()
}

// (unit, order, clear, current order bypasses limits).
type QueueOp = (usize, u8, bool, bool);

fn queue_fixture() -> Game {
    testkit::game_with(crate::limits::PoolLimits {
        orders: 20,
        ..crate::limits::PoolLimits::EXTENDED
    })
}

fn highlights(queue: &[QueuedOrder]) -> usize {
    queue
        .iter()
        .filter(|o| orders::HIGHLIGHT[o.order.index()] != 0xffff)
        .count()
}

fn check_queue_trace(g: &mut Game, trace: &[QueueOp]) {
    for i in 0..4 {
        g.clear_order_queue(Slot::new(i));
    }
    assert_eq!(g.orders_used(), 0);
    let mut model: [Vec<QueuedOrder>; 4] = std::array::from_fn(|_| Vec::new());
    for (step, &(unit, order, clear, bypass)) in trace.iter().enumerate() {
        let s = Slot::new(unit);
        g.units[s].order = if bypass {
            id::RESET_HARVEST_COLLISION
        } else {
            id::NOTHING
        };
        // A repeated id replaces the old target. Give each issuance a distinct position.
        let target = Target {
            pos: Point::new(step as i16, 100),
            unit: if step % 2 == 0 {
                Slot::new((unit + 1) % 4)
            } else {
                Slot::NONE
            },
        };
        let order = OrderId(order);
        let keep = model[unit].iter().rposition(|o| {
            o.order != order && (!clear || orders::INTERRUPTIBLE[o.order.index()] == 0)
        });
        model[unit].truncate(keep.map_or(0, |i| i + 1));
        let used: usize = model.iter().map(Vec::len).sum();
        if (bypass || (used < 18 && highlights(&model[unit]) < 8)) && used < 20 {
            model[unit].push(QueuedOrder {
                order,
                target,
                fow: NO_FOW,
            });
        }
        g.prepare_issue_order(s, order, target, NO_FOW, clear);
        for (i, expected) in model.iter().enumerate() {
            let slot = Slot::new(i);
            assert_eq!(
                g.order_queue(slot).collect::<Vec<_>>(),
                *expected,
                "step {step}"
            );
            assert_eq!(
                g.units[slot].order_queue_count as usize,
                highlights(expected)
            );
            assert_eq!(
                g.units.queued_unit_targets[i] as usize,
                expected.iter().filter(|o| o.target.unit.is_some()).count()
            );
        }
        assert_eq!(
            g.orders_used() as usize,
            model.iter().map(Vec::len).sum::<usize>(),
            "trace: {trace:?}"
        );
    }
}

#[test]
fn queue_issue_traces_match_vec_model() {
    let fixture = std::cell::RefCell::new(queue_fixture());
    // Cloak activates orders; the construction reset special case requires current Build,
    // while these traces use Nothing or harvester reset as the current order.
    let choices: Vec<u8> = (1..orders::COUNT)
        .filter(|&i| i != id::CLOAK.index())
        .map(|i| i as u8)
        .collect();
    let operation = (
        0usize..4,
        prop::sample::select(choices),
        any::<bool>(),
        any::<bool>(),
    );
    proptest!(|(trace in prop::collection::vec(operation, 1..150))| {
        check_queue_trace(&mut fixture.borrow_mut(), &trace);
    });
}

#[test]
fn queue_issue_short_exhaustive_and_saturation() {
    let mut g = queue_fixture();
    let hard = order_with_interruptible(0, &[id::CLOAK.0]).0;
    let soft = order_with_interruptible(1, &[id::CLOAK.0]).0;
    let alphabet = [
        (0, hard, false, false),
        (0, soft, false, false),
        (0, hard, true, false),
        (0, soft, true, false),
        (1, soft, false, true),
    ];
    for mut value in 0..alphabet.len().pow(4) {
        let trace: [_; 4] = std::array::from_fn(|_| {
            let op = alphabet[value % alphabet.len()];
            value /= alphabet.len();
            op
        });
        check_queue_trace(&mut g, &trace);
    }
    let lit: Vec<_> = (1..orders::COUNT)
        .filter(|&i| i != id::CLOAK.index() && orders::HIGHLIGHT[i] != 0xffff)
        .take(2)
        .map(|i| i as u8)
        .collect();
    assert_eq!(lit.len(), 2);
    let mut trace: Vec<QueueOp> = (0..9).map(|i| (0, lit[i % 2], false, false)).collect();
    check_queue_trace(&mut g, &trace);
    assert_eq!(g.units[Slot::new(0)].order_queue_count, 8);
    trace = (0..20).map(|i| (i / 5, lit[i % 2], false, false)).collect();
    check_queue_trace(&mut g, &trace);
    assert_eq!(g.orders_used(), 18);
    trace.extend([
        (3, lit[1], false, true),
        (3, lit[0], false, true),
        (3, lit[1], false, true),
    ]);
    check_queue_trace(&mut g, &trace);
    assert_eq!(g.orders_used(), 20);
}

/// An order id whose rules `interruptible` column is `value`, other than `not`.
fn order_with_interruptible(value: u8, not: &[u8]) -> OrderId {
    let i = (0..orders::COUNT)
        .find(|&i| orders::INTERRUPTIBLE[i] == value && !not.contains(&(i as u8)) && i != 0)
        .expect("such an order");
    OrderId(i as u8)
}

#[test]
fn a_plain_issue_drops_trailing_duplicates_only() {
    let (mut g, s) = game();
    let (a, b) = (OrderId(0x06), OrderId(0x0a));
    for o in [a, b, a, a] {
        g.prepare_issue_order(s, o, Target::default(), NO_FOW, false);
    }
    // Issuing `a` again trims the two trailing `a`s, then appends one.
    assert_eq!(queue(&g, s), vec![a.0, b.0, a.0]);
    g.prepare_issue_order(s, b, Target::default(), NO_FOW, false);
    assert_eq!(queue(&g, s), vec![a.0, b.0, a.0, b.0]);
}

#[test]
fn a_replacing_issue_strips_back_to_the_last_uninterruptible_order() {
    let (mut g, s) = game();
    let hard = order_with_interruptible(0, &[]);
    let soft = order_with_interruptible(1, &[hard.0]);
    let new = order_with_interruptible(1, &[hard.0, soft.0]);
    for o in [soft, hard, soft, soft] {
        g.prepare_issue_order(s, o, Target::default(), NO_FOW, false);
    }
    g.prepare_issue_order(s, new, Target::default(), NO_FOW, true);
    assert_eq!(queue(&g, s), vec![soft.0, hard.0, new.0]);
    // The same id as the new order goes even when it is not interruptible, and trimming then
    // goes on past it.
    g.prepare_issue_order(s, hard, Target::default(), NO_FOW, true);
    assert_eq!(queue(&g, s), vec![hard.0]);
}

#[test]
fn a_dying_unit_takes_nothing() {
    let (mut g, s) = game();
    g.units[s].order = id::DIE;
    g.prepare_issue_order(s, OrderId(6), Target::default(), NO_FOW, false);
    assert!(queue(&g, s).is_empty());
    assert_eq!(g.orders_used(), 0);
}

#[test]
fn immediate_issue_activates_at_once() {
    let (mut g, s) = game();
    g.units[s].order_wait.0 = 7;
    g.units[s].move_target_update_timer.0 = 9;
    let target = Target {
        pos: Point::new(10, 20),
        unit: Slot::NONE,
    };
    g.issue_immediate_order(s, OrderId(0x06), target, NO_FOW);
    let u = &g.units[s];
    assert_eq!(u.order, OrderId(0x06));
    assert_eq!(u.order_target, target);
    assert_eq!((u.order_wait.0, u.move_target_update_timer.0), (0, 0));
    assert_eq!(u.order_flags & 1, 0);
    assert!(queue(&g, s).is_empty());
    assert_eq!(g.orders_used(), 0, "the activated order's slot is freed");
    let interruptible = orders::INTERRUPTIBLE[6] != 0;
    assert_eq!(
        u.status_flags & status::ORDER_NOT_INTERRUPTIBLE == 0,
        interruptible
    );
}

#[test]
fn an_uninterruptible_unit_keeps_its_queue() {
    let (mut g, s) = game();
    g.units[s].status_flags |= status::NO_BREAK;
    g.issue_immediate_order(s, OrderId(0x06), Target::default(), NO_FOW);
    assert_eq!(g.units[s].order, id::NOTHING);
    assert_eq!(queue(&g, s), vec![0x06]);
    assert_eq!(g.units[s].order_flags & 1, 1, "order flag 1 stays set");
}

#[test]
fn a_low_pool_refuses_unless_the_current_order_bypasses() {
    let mut g = testkit::game_with(crate::limits::PoolLimits {
        orders: 20,
        ..crate::limits::PoolLimits::EXTENDED
    });
    // Four units, five orders each (under the highlight limit of 8), three ids in turn so no
    // issue trims the tail.
    for u in 0..4 {
        let s = Slot::new(u);
        g.units[s].order = id::NOTHING;
        for o in [6, 0x0a, 0x0b].into_iter().cycle().take(5) {
            g.prepare_issue_order(s, OrderId(o), Target::default(), NO_FOW, false);
        }
    }
    // 18 of 20 is low (20 - 20 / 10): the last two are refused.
    assert_eq!(g.orders_used(), 18);
    let s = Slot::new(0);
    g.prepare_issue_order(s, OrderId(0x0c), Target::default(), NO_FOW, false);
    assert_eq!(g.orders_used(), 18);
    g.units[s].order = id::RESET_HARVEST_COLLISION;
    g.prepare_issue_order(s, OrderId(0x0b), Target::default(), NO_FOW, false);
    assert_eq!(
        g.orders_used(),
        19,
        "the harvester reset bypasses the limit"
    );
}

#[test]
fn the_highlight_count_follows_the_queue() {
    let (mut g, s) = game();
    let lit = (0..orders::COUNT)
        .find(|&i| orders::HIGHLIGHT[i] != 0xffff && i != 0)
        .map(|i| OrderId(i as u8))
        .unwrap();
    g.prepare_issue_order(s, lit, Target::default(), NO_FOW, false);
    assert_eq!(g.units[s].order_queue_count, 1);
    g.do_next_queued_order(s);
    assert_eq!(g.units[s].order_queue_count, 0);
}

#[test]
fn the_adjusted_border_keeps_only_the_left_and_top_edges_as_expected() {
    use crate::finder::FinderBox;
    use crate::geom::Point;
    // A mineral field (32/16/31/15) at (4000, 176) and an SCV (11 each way): the true border
    // is x 3956..=4043, y 148..=203; the binary's right bound is 4055 and its bottom 191.
    let field = FinderBox {
        left: 3968,
        top: 160,
        right: 4031,
        bottom: 191,
    };
    let scv = [11, 11, 11, 11];
    let on = |x, y| idle::on_adjusted_border(Point::new(x, y), field, scv);
    assert!(on(3956, 180), "the left edge");
    assert!(on(4000, 148), "the top edge");
    assert!(on(4055, 170), "the right edge, pushed out by left and top");
    assert!(!on(4043, 170), "the true right edge is not kept");
    assert!(!on(3956, 203), "the true lower corner is not kept");
    assert!(on(4000, 191), "the unexpanded bottom");
}

#[test]
fn set_doodad_state_issues_by_the_disabled_test() {
    let (mut g, s) = game();
    g.set_doodad_state(s, 4);
    assert_eq!(
        g.units[s].order,
        id::NOTHING,
        "enabling an enabled unit does nothing"
    );
    g.set_doodad_state(s, 0);
    assert_eq!(g.units[s].order, OrderId(0xad), "modifier 0 toggles too");
    let (mut g, s) = game();
    g.units[s].effects.lockdown = 5;
    g.set_doodad_state(s, 5);
    assert_eq!(
        g.units[s].order,
        id::NOTHING,
        "a locked-down unit counts as disabled"
    );
    g.units[s].status_flags |= status::DISABLED;
    g.set_doodad_state(s, 6);
    assert_eq!(g.units[s].order, OrderId(0xac));
    assert_eq!(g.units[s].status_flags & status::DISABLED, 0);
    let (mut g, s) = game();
    g.set_doodad_state(s, 0xff);
    assert_eq!(g.units[s].order, id::NOTHING);
}

/// Steps `a` and a copy whose every step rebuilds the movers list, so it walks all the active
/// units in Passes 6 and 8, and asserts the two stay equal.
fn assert_steps_as_with_full_walks(mut a: Game, frames: u32) {
    let mut b = a.clone();
    for frame in 0..frames {
        b.units.movers_dirty = true;
        a.step_frame(&[]);
        b.step_frame(&[]);
        assert!(a.export() == b.export(), "frame {frame}");
    }
}

/// A parked building that Disable Doodad cloaks keeps its cloak upkeep every frame, as it does
/// when every step walks all the active units.
#[test]
fn a_parked_building_cloaked_by_disable_doodad_keeps_its_cloak_upkeep() {
    const SUPPLY_DEPOT: u16 = 0x6d;
    let mut g = testkit::game();
    let depot = g
        .create_unit(broodling_rules::UnitId(SUPPLY_DEPOT), 800, 800, 0)
        .expect("created");
    assert!(g.finish_unit(depot), "placed");
    for _ in 0..40 {
        g.step_frame(&[]);
    }
    assert_eq!(g.units.mover_state[depot.index()], 1, "parked");
    g.set_doodad_state(depot, 5);
    assert_steps_as_with_full_walks(g, 40);
}

/// A wall trap is parked while it is shown and attacks; Hidden Gun then cloaks it again, and it
/// keeps its cloak upkeep from then on.
#[test]
fn a_wall_trap_hidden_again_keeps_its_cloak_upkeep() {
    const LEFT_WALL_MISSILE_TRAP: u16 = 0xd2;
    const MARINE: u16 = 0x00;
    let mut g = testkit::island_game();
    let trap = g
        .create_unit(broodling_rules::UnitId(LEFT_WALL_MISSILE_TRAP), 800, 800, 0)
        .expect("created");
    assert!(g.finish_unit(trap), "placed");
    let marine = g
        .create_unit(broodling_rules::UnitId(MARINE), 830, 900, 1)
        .expect("created");
    assert!(g.finish_unit(marine), "placed");
    assert_steps_as_with_full_walks(g.clone(), 200);
    for _ in 0..200 {
        g.step_frame(&[]);
    }
    assert_ne!(
        g.units[trap].status_flags & status::INVISIBILITY,
        0,
        "hidden again"
    );
}

/// The gate's AI air focus can have a computer caster mark the gated unit itself as its spell
/// target; the gate then clears the mark, so it lasts until the unit's next gate only when
/// set by others.
#[test]
fn the_gate_clears_a_spell_mark_its_own_air_focus_made() {
    const CARRIER: u16 = 0x48;
    const GHOST: u16 = 0x01;
    const LOCKDOWN_TECH: usize = 0x01;
    let mut g = testkit::island_game();
    g.players.kinds[1] = crate::setup::player_kind::COMPUTER;
    g.players.tech_available[1][LOCKDOWN_TECH] = 1;
    g.players.tech_researched[1][LOCKDOWN_TECH] = 1;
    let carrier = g
        .create_unit(broodling_rules::UnitId(CARRIER), 600, 600, 0)
        .expect("created");
    assert!(g.finish_unit(carrier), "placed");
    let ghost = g
        .create_unit(broodling_rules::UnitId(GHOST), 700, 600, 1)
        .expect("created");
    assert!(g.finish_unit(ghost), "placed");
    g.units[ghost].ai = crate::ai::UnitAi::Military(0);
    let rec = &mut g.ai_mut().military.rec[0];
    (rec.parent, rec.region) = (ghost, (1, 0));
    g.units[ghost].energy = 0xc800;
    let s = g.units[carrier].flingy.sprite;
    g.sprites[s].visibility |= 1 << 1;
    g.units[carrier].effects.acid_spore_count = 4;
    g.units[carrier].order_wait.0 = 0;
    g.run_gated_body(carrier);
    assert_eq!(g.units[ghost].order.0, 0x73, "the Ghost casts Lockdown");
    assert_eq!(g.units[ghost].order_target.unit, carrier, "at the Carrier");
    assert_eq!(g.units[carrier].ai_spell_flags, 0, "the mark is cleared");
}
