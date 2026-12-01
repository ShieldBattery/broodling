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
    let (units, n) = g.command_selection(0);
    assert_eq!((units[0], n), (b, 1));
    g.units[b].order = crate::orders::id::DIE;
    g.units[b].order_state = 1;
    let (_, n) = g.command_selection(1);
    assert_eq!(n, 0);
    assert_eq!(
        sel(&g, 0),
        Vec::<Slot>::new(),
        "removed from the other selection too"
    );
}
