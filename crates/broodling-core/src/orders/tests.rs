//! Issue and activation rules (orders spec 1.3, 1.4) on a bare unit record.

use super::*;
use crate::testkit;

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
    g.units[s].order_wait = 7;
    g.units[s].move_target_update_timer = 9;
    let target = Target {
        pos: Point::new(10, 20),
        unit: Slot::NONE,
    };
    g.issue_immediate_order(s, OrderId(0x06), target, NO_FOW);
    let u = &g.units[s];
    assert_eq!(u.order, OrderId(0x06));
    assert_eq!(u.order_target, target);
    assert_eq!((u.order_wait, u.move_target_update_timer), (0, 0));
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
