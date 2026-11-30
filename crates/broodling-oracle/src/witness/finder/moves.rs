//! Spec 3.3 against two consecutive dumps: start from the earlier arrays, apply what happened in
//! between, and the result must be the later arrays exactly.

use super::alt::{Alt, Ties};
use super::{Check, adopt, alt_from, box_of, diff_finder, diff_pairs, in_finder};
use crate::snapshot::Snapshot;
use broodling_core::finder::{Finder, FinderBox};
use broodling_core::list::Slot;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
enum Op {
    Shift(usize, i32, i32),
    Remove(usize),
    Insert(usize, FinderBox),
}

impl Op {
    /// 0 for a move, 1 for a removal, 2 for an insertion.
    const fn class(self) -> usize {
        match self {
            Self::Shift(..) => 0,
            Self::Remove(_) => 1,
            Self::Insert(..) => 2,
        }
    }
}

/// How the operations are sequenced.
#[derive(Clone, Copy, Debug)]
struct Strategy {
    name: &'static str,
    /// Units in the earlier dump's active list order, its reverse or by slot.
    order: Order,
    /// `None`: each unit's operation at its own place. `Some`: all operations of one class
    /// first, in the given class order.
    classes: Option<[usize; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Active,
    Reverse,
    Slot,
}

const STRATEGIES: [Strategy; 9] = [
    Strategy {
        name: "interleaved in active-list order",
        order: Order::Active,
        classes: None,
    },
    Strategy {
        name: "moves, removals, insertions",
        order: Order::Active,
        classes: Some([0, 1, 2]),
    },
    Strategy {
        name: "moves, insertions, removals",
        order: Order::Active,
        classes: Some([0, 2, 1]),
    },
    Strategy {
        name: "removals, moves, insertions",
        order: Order::Active,
        classes: Some([1, 0, 2]),
    },
    Strategy {
        name: "removals, insertions, moves",
        order: Order::Active,
        classes: Some([1, 2, 0]),
    },
    Strategy {
        name: "insertions, moves, removals",
        order: Order::Active,
        classes: Some([2, 0, 1]),
    },
    Strategy {
        name: "insertions, removals, moves",
        order: Order::Active,
        classes: Some([2, 1, 0]),
    },
    Strategy {
        name: "interleaved in reverse active-list order",
        order: Order::Reverse,
        classes: None,
    },
    Strategy {
        name: "interleaved in slot order",
        order: Order::Slot,
        classes: None,
    },
];

/// Every unit that could change between the dumps, in the earlier dump's list order (active,
/// dying, revealers, hidden), then the later dump's new units in its active order.
fn units_in_order(prev: &Snapshot, next: &Snapshot, order: Order) -> Vec<usize> {
    let l = &prev.unit_lists;
    let mut seen = BTreeSet::new();
    let mut out: Vec<usize> = Vec::new();
    let lists = [&l.active, &l.dying, &l.revealers, &l.hidden];
    let first = if order == Order::Reverse {
        lists[0].iter().rev().copied().collect::<Vec<_>>()
    } else {
        lists[0].clone()
    };
    for s in first
        .into_iter()
        .chain(lists[1..].iter().flat_map(|v| v.iter().copied()))
        .chain(next.unit_lists.active.iter().copied())
        .chain(next.units.iter().map(|u| u.slot))
    {
        if seen.insert(s) {
            out.push(s);
        }
    }
    if order == Order::Slot {
        out.sort_unstable();
    }
    out
}

/// What changed for every unit between the two dumps, as operations in `strategy`'s sequence.
fn plan(prev: &Snapshot, next: &Snapshot, strategy: Strategy) -> Vec<Op> {
    let mut ops = Vec::new();
    for slot in units_in_order(prev, next, strategy.order) {
        let (p, n) = (prev.unit(slot), next.unit(slot));
        let was = p.is_some_and(in_finder);
        let is = n.is_some_and(in_finder);
        match (was, is, p, n) {
            (true, true, Some(p), Some(n)) => {
                let (a, b) = (p.flingy.position, n.flingy.position);
                let (dx, dy) = (
                    i32::from(b.x) - i32::from(a.x),
                    i32::from(b.y) - i32::from(a.y),
                );
                if dx != 0 || dy != 0 {
                    ops.push(Op::Shift(slot, dx, dy));
                }
            }
            (true, false, ..) => ops.push(Op::Remove(slot)),
            (false, true, _, Some(n)) => {
                if let Some(b) = box_of(n) {
                    ops.push(Op::Insert(slot, b));
                }
            }
            _ => {}
        }
    }
    if let Some(classes) = strategy.classes {
        let mut sorted = Vec::with_capacity(ops.len());
        for c in classes {
            sorted.extend(ops.iter().copied().filter(|o| o.class() == c));
        }
        return sorted;
    }
    ops
}

/// What the moves of one pair exercised.
#[derive(Clone, Copy, Debug, Default)]
struct Stats {
    moved: usize,
    entered: usize,
    left: usize,
    /// Edges that landed on another unit's coordinate while moving up or down.
    onto_up: usize,
    onto_down: usize,
    /// Other units' entries strictly between an edge's old and new coordinates.
    across: usize,
    /// Edges that left a coordinate another unit's entry also sits on.
    from_equal: usize,
}

fn count_events(f: &Finder, slot: usize, dx: i32, dy: i32, st: &mut Stats) {
    let Some(b) = f.stored_box(Slot::new(slot)) else {
        return;
    };
    let x: Vec<(Slot, i32)> = f.x_entries().collect();
    let y: Vec<(Slot, i32)> = f.y_entries().collect();
    for (entries, d, edges) in [(&x, dx, [b.left, b.right]), (&y, dy, [b.top, b.bottom])] {
        if d == 0 {
            continue;
        }
        for old in edges {
            let new = old + d;
            let (lo, hi) = (old.min(new), old.max(new));
            for &(_, c) in entries.iter().filter(|(o, _)| o.index() != slot) {
                if c == new {
                    if d > 0 {
                        st.onto_up += 1;
                    } else {
                        st.onto_down += 1;
                    }
                } else if c > lo && c < hi {
                    st.across += 1;
                } else if c == old {
                    st.from_equal += 1;
                }
            }
        }
    }
}

fn run_real(mut f: Finder, ops: &[Op], st: &mut Stats) -> Result<Finder, String> {
    for &op in ops {
        match op {
            Op::Shift(s, dx, dy) => {
                count_events(&f, s, dx, dy, st);
                st.moved += 1;
                f.shift(Slot::new(s), dx, dy);
            }
            Op::Remove(s) => {
                st.left += 1;
                f.remove(Slot::new(s));
            }
            Op::Insert(s, b) => {
                st.entered += 1;
                if f.contains(Slot::new(s)) {
                    return Err(format!("unit {s} inserted while already in the finder"));
                }
                f.insert(Slot::new(s), b);
            }
        }
    }
    Ok(f)
}

fn run_alt(prev: &Snapshot, ops: &[Op], ties: Ties) -> Alt {
    let mut a = alt_from(prev, ties);
    for &op in ops {
        match op {
            Op::Shift(s, dx, dy) => a.shift(s, dx, dy),
            Op::Remove(s) => a.remove(s),
            Op::Insert(s, b) => a.insert(s, b),
        }
    }
    a
}

/// Check one pair of consecutive dumps.
pub fn pair(prev: &Snapshot, next: &Snapshot) -> Check {
    if let Err(e) = adopt(prev) {
        return Check::Fail(format!("the earlier dump's arrays cannot be adopted: {e}"));
    }
    let mut best: Option<(Strategy, Stats, Vec<Op>)> = None;
    let mut matching = Vec::new();
    let mut first_failure = None;
    for strategy in STRATEGIES {
        let ops = plan(prev, next, strategy);
        let mut st = Stats::default();
        let done = run_real(
            adopt(prev).unwrap_or_else(|_| unreachable!()),
            &ops,
            &mut st,
        );
        let result = done.and_then(|f| diff_finder(&f, next).map_or(Ok(()), Err));
        match result {
            Ok(()) => {
                matching.push(strategy.name);
                best.get_or_insert((strategy, st, ops));
            }
            Err(e) => {
                first_failure.get_or_insert((strategy, st, e));
            }
        }
    }
    let Some((strategy, st, ops)) = best else {
        let (strategy, st, e) = first_failure.expect("a strategy ran");
        return Check::Fail(format!(
            "no sequencing of the changes reproduces the later arrays (tried {} orders). First \
             strategy `{}` ({} moved, {} left, {} entered): {e}{}",
            STRATEGIES.len(),
            strategy.name,
            st.moved,
            st.left,
            st.entered,
            inverted_note(prev, next),
        ));
    };
    // Would the opposite equal-coordinate rule have given the same arrays?
    let inverted = run_alt(prev, &ops, Ties::Inverted);
    let same = diff_pairs("x", &inverted.pairs(0), &next.finder.x).is_none()
        && diff_pairs("y", &inverted.pairs(1), &next.finder.y).is_none();
    let verdict = if same {
        "the opposite tie rule gives the same arrays (rule not exercised)"
    } else {
        "the opposite tie rule gives different arrays (rule exercised)"
    };
    let only_default = matching.len() == 1;
    Check::Pass(format!(
        "{} units in the finder; {} moved, {} left, {} entered; edges landing on an equal \
         coordinate {} up / {} down, crossing {} entries, leaving an equal coordinate {} times; \
         {verdict}; matched by {}",
        next.units.iter().filter(|u| in_finder(u)).count(),
        st.moved,
        st.left,
        st.entered,
        st.onto_up,
        st.onto_down,
        st.across,
        st.from_equal,
        if only_default {
            format!("`{}` only", strategy.name)
        } else {
            format!("{} of {} orders", matching.len(), STRATEGIES.len())
        },
    ))
}

fn inverted_note(prev: &Snapshot, next: &Snapshot) -> String {
    let ops = plan(prev, next, STRATEGIES[0]);
    let a = run_alt(prev, &ops, Ties::Inverted);
    if diff_pairs("x", &a.pairs(0), &next.finder.x).is_none()
        && diff_pairs("y", &a.pairs(1), &next.finder.y).is_none()
    {
        "; the opposite tie rule (interleaved) does reproduce them".into()
    } else {
        "; the opposite tie rule does not either".into()
    }
}
