//! Selection, hotkey and history rules (`commands.md` 3) on units made with `create_unit`.

use super::*;
use crate::testkit;
use broodling_rules::UnitId;

const SCV: UnitId = UnitId(7);
const CC: UnitId = UnitId(0x6a);

/// A unit of `id` for `player`, shown (its sprite not hidden).
fn unit(g: &mut Game, id: UnitId, player: u8, x: i16) -> (Slot, u32) {
    let u = g.create_unit(id, x, 500, player).expect("created");
    let s = g.units[u].flingy.sprite;
    g.sprites[s].flags &= !sprite_flags::HIDDEN;
    (u, g.command_tag(u))
}

fn sel(g: &Game, p: u8) -> Vec<Slot> {
    g.selections.units[usize::from(p)]
        .iter()
        .copied()
        .take_while(|s| s.is_some())
        .collect()
}

#[test]
fn slot_zero_takes_any_unit_later_slots_only_own_group_selectable() {
    let mut g = testkit::game();
    let (enemy, et) = unit(&mut g, SCV, 1, 100);
    let (cc, ct) = unit(&mut g, CC, 0, 300);
    let (scv, st) = unit(&mut g, SCV, 0, 600);
    g.command_select(0, &[et, ct, st], 1);
    assert_eq!(
        sel(&g, 0),
        vec![enemy, scv],
        "the building is refused after slot 0"
    );
    g.command_select(0, &[ct, st], 2);
    assert_eq!(sel(&g, 0), vec![cc, scv]);
    // More than 12 tags: nothing happens, the old selection stays.
    g.command_select(0, &[st; 13], 3);
    assert_eq!(sel(&g, 0), vec![cc, scv]);
}

#[test]
fn tags_resolve_only_with_the_current_use_counter() {
    let mut g = testkit::game();
    let (u, t) = unit(&mut g, SCV, 0, 100);
    assert_eq!(g.unit_from_command_tag(t), Some(u));
    let shift = crate::command::tag_shift(g.units.pool.capacity());
    assert_eq!(g.unit_from_command_tag(t + (1 << shift)), None);
    assert_eq!(g.unit_from_command_tag(0), None);
    g.units[u].order_state = 1;
    g.units[u].order = crate::orders::id::DIE;
    assert_eq!(g.unit_from_command_tag(t), None, "dying");
}

#[test]
fn history_takes_the_oldest_stamp_ties_to_the_highest_slot() {
    let mut g = testkit::game();
    let (_, a) = unit(&mut g, SCV, 0, 100);
    let (_, b) = unit(&mut g, SCV, 0, 200);
    g.command_select(0, &[a, b], 16);
    assert_eq!(g.selections.stamps[0][7], 16);
    assert_eq!(g.selections.groups[17][..2], [a, b]);
    g.command_select(0, &[b, a], 20);
    assert_eq!(g.selections.stamps[0][6], 20, "slot 6 is the next tie");
    // A single unit takes no snapshot.
    g.command_select(0, &[a], 30);
    assert_eq!(g.selections.stamps[0][5], 0);
}

#[test]
fn assign_add_and_recall() {
    let mut g = testkit::game();
    let (a, at) = unit(&mut g, SCV, 0, 100);
    let (b, bt) = unit(&mut g, SCV, 0, 200);
    let (cc, ct) = unit(&mut g, CC, 0, 400);
    g.command_select(0, &[at], 1);
    g.command_hotkey(0, 0, 1, 1);
    assert_eq!(g.selections.groups[1][..2], [at, 0]);
    g.command_select(0, &[bt, at], 2);
    g.command_hotkey(0, 2, 1, 2);
    assert_eq!(
        g.selections.groups[1][..3],
        [at, bt, 0],
        "a duplicate is skipped"
    );
    g.command_select(0, &[ct], 3);
    g.command_hotkey(0, 2, 1, 3);
    assert_eq!(
        g.selections.groups[1][2], 0,
        "a building is not added to a group"
    );
    g.command_select(0, &[ct], 4);
    g.command_hotkey(0, 1, 1, 9);
    assert_eq!(sel(&g, 0), vec![a, b]);
    assert_eq!(
        g.selections.stamps[0][6], 9,
        "recall of a number group snapshots"
    );
    // A lone building survives recall; with company it is dropped by swap-remove.
    g.selections.groups[2][..3].copy_from_slice(&[ct, at, bt]);
    g.command_hotkey(0, 1, 2, 10);
    assert_eq!(g.selections.groups[2][..3], [bt, at, 0]);
    assert_eq!(sel(&g, 0), vec![b, a]);
    g.selections.groups[3][0] = ct;
    g.command_hotkey(0, 1, 3, 11);
    assert_eq!(sel(&g, 0), vec![cc]);
}

#[test]
fn the_selection_walk_purges_dead_units_everywhere() {
    let mut g = testkit::game();
    let (a, at) = unit(&mut g, SCV, 0, 100);
    let (b, bt) = unit(&mut g, SCV, 0, 200);
    g.command_select(0, &[at, bt], 1);
    g.command_select(1, &[bt], 1);
    g.units[a].flingy.sprite = Slot::NONE;
    let (units, n) = g.selection_of(0);
    assert_eq!((units[0], n), (b, 1));
    g.units[b].order = crate::orders::id::DIE;
    g.units[b].order_state = 1;
    let (_, n) = g.selection_of(1);
    assert_eq!(n, 0);
    assert_eq!(
        sel(&g, 0),
        Vec::<Slot>::new(),
        "removed from the other selection too"
    );
}

/// ShieldBattery's `CommandsReachOnlyOwnedUnits`: from logic version 9 the walk passes over a
/// unit of another player, which keeps its slot.
#[test]
fn the_command_walk_yields_only_the_command_users_units_from_logic_version_9() {
    let mut g = testkit::game();
    let (other, ot) = unit(&mut g, SCV, 1, 100);
    let (own, st) = unit(&mut g, SCV, 0, 300);
    g.command_user = 0;
    g.unique_command_user = 0;
    g.command_select(0, &[ot, st], 1);
    let walk = |g: &mut Game| {
        let (units, n) = g.command_selection();
        units[..n].to_vec()
    };
    g.play.logic.version = 8;
    assert_eq!(walk(&mut g), vec![other, own]);
    g.play.logic.version = 9;
    assert_eq!(walk(&mut g), vec![own]);
    assert_eq!(sel(&g, 0), vec![other, own], "the selection keeps both");

    // The test is against the player the command acts as, not the slot that sent it.
    g.command_user = 1;
    assert_eq!(walk(&mut g), vec![other]);
    g.command_user = 0;

    // A unit of another player is still purged when the walk meets it removed.
    g.units[other].flingy.sprite = Slot::NONE;
    assert_eq!(walk(&mut g), vec![own]);
    assert_eq!(sel(&g, 0), vec![own]);
}

/// A right click with another player's Command Center in slot 0 (`commands.md` 4.2 step 7): the
/// rally point is written through logic version 8 and left alone from 9; the player's own unit
/// behind it takes its order either way.
#[test]
fn a_right_click_leaves_another_players_rally_alone_from_logic_version_9() {
    use crate::geom::Point;
    const NO_FOW: u16 = 0xe4;
    let click = Point::new(900, 700);
    for (version, reached) in [(0, true), (8, true), (9, false)] {
        let mut g = testkit::game();
        g.play.logic.version = version;
        let (theirs, tt) = unit(&mut g, CC, 1, 300);
        let (mine, mt) = unit(&mut g, CC, 0, 1300);
        let (scv, st) = unit(&mut g, SCV, 0, 600);
        for u in [theirs, mine, scv] {
            g.complete_unit_without_placement(u);
        }
        let before = g.units[theirs].rally;
        g.command_user = 0;
        g.unique_command_user = 0;

        g.command_select(0, &[tt], 1);
        g.command_right_click(0, click, 0, NO_FOW, false);
        assert_eq!(g.units[theirs].rally.pos == click, reached, "{version}");
        g.units[theirs].rally = before;

        g.command_select(0, &[mt], 2);
        g.command_right_click(0, click, 0, NO_FOW, false);
        assert_eq!(g.units[mine].rally.pos, click, "{version}");

        g.command_select(0, &[tt, st], 3);
        assert_eq!(sel(&g, 0), vec![theirs, scv]);
        g.command_right_click(0, click, 0, NO_FOW, false);
        assert_eq!(g.units[theirs].rally.pos == click, reached, "{version}");
        assert_eq!(g.units[scv].order.0, 0x06, "{version}: Move");
        assert_eq!(sel(&g, 0), vec![theirs, scv], "{version}");
    }
}

mod model_traces {
    use super::*;
    use Kind::*;
    use proptest::{collection, prelude::*, sample};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Kind {
        Select,
        Extend,
        Remove,
        Assign,
        Add,
        Recall,
    }
    const KINDS: [Kind; 6] = [Select, Extend, Remove, Assign, Add, Recall];

    #[derive(Clone, Debug)]
    struct Op {
        kind: Kind,
        group: u8,
        tags: Vec<u8>,
        stamp: u16,
    }

    // Player 0 has 14 visible SCVs. Tags 14 and 15 are stale and null.
    // Include player 1's group 0 for an Add spilling out of the last history group.
    #[derive(Default)]
    struct Model {
        selection: Vec<usize>,
        groups: [Vec<usize>; 19],
        stamps: [u16; 8],
    }

    impl Model {
        fn snapshot(&mut self, stamp: u16) {
            let slot = (0..8).rev().min_by_key(|&i| self.stamps[i]).unwrap();
            self.groups[10 + slot] = self.selection.clone();
            self.stamps[slot] = stamp;
        }

        fn step(&mut self, op: &Op) {
            let items: Vec<usize> = op.tags.iter().map(|&x| usize::from(x)).collect();
            match op.kind {
                Select | Extend if items.len() <= 12 => {
                    if op.kind == Extend && self.selection.len() + items.len() > 12 {
                        return;
                    }
                    if op.kind == Select {
                        self.selection.clear();
                    }
                    for x in items {
                        if x < 14 && !self.selection.contains(&x) {
                            self.selection.push(x);
                        }
                    }
                    if self.selection.len() > 1 {
                        self.snapshot(op.stamp);
                    }
                }
                Remove if items.len() <= 12 => {
                    self.selection.retain(|x| !items.contains(x));
                    if items.iter().any(|&x| x < 14) && self.selection.len() > 1 {
                        self.snapshot(op.stamp);
                    }
                }
                Assign => self.groups[usize::from(op.group)] = self.selection.clone(),
                Add => {
                    let index = usize::from(op.group);
                    for &x in &self.selection {
                        if !self.groups[index].contains(&x) {
                            if self.groups[index].len() == 12 {
                                let next = &mut self.groups[index + 1];
                                next.splice(..next.len().min(1), [x]);
                                break;
                            }
                            self.groups[index].push(x);
                            if self.groups[index].len() == 12 {
                                break;
                            }
                        }
                    }
                }
                Recall => {
                    let group = usize::from(op.group);
                    if self.groups[group].is_empty() {
                        return;
                    }
                    self.selection.clear();
                    for &x in &self.groups[group] {
                        if !self.selection.contains(&x) {
                            self.selection.push(x);
                        }
                    }
                    if group >= 10 {
                        self.stamps[group - 10] = op.stamp;
                    } else {
                        self.snapshot(op.stamp);
                    }
                }
                Select | Extend | Remove => {}
            }
        }
    }

    fn run(g: &mut Game, slots: &[Slot], tags: &[u32], ops: &[Op]) {
        g.selections = Selections::default();
        let mut model = Model::default();
        for op in ops {
            let input: Vec<u32> = op
                .tags
                .iter()
                .map(|&x| {
                    tags.get(usize::from(x)).copied().unwrap_or_else(|| {
                        if x == 14 {
                            tags[0] + (1 << crate::command::tag_shift(g.units.pool.capacity()))
                        } else {
                            0
                        }
                    })
                })
                .collect();
            match op.kind {
                Select => g.command_select(0, &input, op.stamp),
                Extend => g.command_select_add(0, &input, op.stamp),
                Remove => g.command_select_remove(0, &input, op.stamp),
                Assign => g.command_hotkey(0, 0, op.group, op.stamp),
                Recall => g.command_hotkey(0, 1, op.group, op.stamp),
                Add => g.command_hotkey(0, 2, op.group, op.stamp),
            }
            model.step(op);
            let expected: Vec<Slot> = model.selection.iter().map(|&i| slots[i]).collect();
            assert_eq!(sel(g, 0), expected, "{op:?}");
            assert_eq!(g.selections.stamps[0], model.stamps, "{op:?}");
            for (i, group) in model.groups.iter().enumerate() {
                let actual: Vec<u32> = g.selections.groups[i]
                    .iter()
                    .copied()
                    .take_while(|&t| t != 0)
                    .collect();
                let expected: Vec<u32> = group.iter().map(|&j| tags[j]).collect();
                assert_eq!(actual, expected, "group {i}, {op:?}");
            }
        }
    }

    #[test]
    fn selection_history_refines_vector_model() {
        let mut g = testkit::game();
        let (slots, tags): (Vec<_>, Vec<_>) =
            (0..14).map(|i| unit(&mut g, SCV, 0, 100 + i * 50)).unzip();
        let alphabet: Vec<Op> = KINDS
            .into_iter()
            .flat_map(|kind| {
                (0..3).map(move |v| Op {
                    kind,
                    group: v,
                    tags: vec![v, (v + 1) % 3],
                    stamp: 1,
                })
            })
            .collect();
        for a in &alphabet {
            for b in &alphabet {
                for c in &alphabet {
                    run(&mut g, &slots, &tags, &[a.clone(), b.clone(), c.clone()]);
                }
            }
        }
        let g = std::cell::RefCell::new(g);
        let op = (
            sample::select(&KINDS),
            0u8..18,
            collection::vec(0u8..16, 0..14),
            any::<u16>(),
        )
            .prop_map(|(kind, group, tags, stamp)| Op {
                kind,
                group,
                tags,
                stamp,
            });
        let strategy = collection::vec(op, 1..50);
        let mut runner = proptest::test_runner::TestRunner::default();
        runner
            .run(&strategy, |ops| {
                run(&mut g.borrow_mut(), &slots, &tags, &ops);
                Ok(())
            })
            .unwrap();
    }
}
