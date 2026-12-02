use super::NONE;
use super::scripts::{Scripts, flag};

/// A new script heads the active list, its centre at the area's midpoints, and a slot freed by
/// a killed script hands its next script the killed flag.
#[test]
fn scripts_reuse_slots_newest_first() {
    let mut s = Scripts::default();
    let a = s.create(1, 0x10, Some([9, 9, 11, 12]), false).unwrap();
    let b = s.create(2, 0x20, None, true).unwrap();
    assert_eq!((a, b), (0, 1));
    assert_eq!(s.active().collect::<Vec<_>>(), [1, 0]);
    assert_eq!(s.pool.rec[0].center, (10, 10));
    assert_eq!(s.pool.rec[1].flags, flag::BWSCRIPT);
    s.pool.rec[1].flags |= flag::KILLABLE | flag::DEAD;
    s.free(1);
    let c = s.create(3, 0x30, None, false).unwrap();
    assert_eq!(c, 1);
    assert_eq!(s.pool.rec[1].flags, flag::KILLABLE | flag::DEAD);
    assert_eq!(s.pool.rec[1].town, NONE);
}

/// A game with AI state for regions 0 to 3 and no terrain.
fn ai_game() -> crate::game::Game {
    let mut g = crate::testkit::game();
    g.ai = Some(Box::new(super::AiState::new(4)));
    g
}

/// A defence request clears flag 0x1 and sets 0x40; an Archon brings two High Templar one
/// priority lower; under flag 0x200 only a bypassing request is made.
#[test]
fn a_military_request_brings_its_prerequisites() {
    use super::{Context, flag};
    let mut g = ai_game();
    g.ai_mut().players[0].flags = flag::SPENT;
    g.ai_request_unit(0, Context::Region(0, 2), 0x44, 0x30, false, false);
    let a = &g.ai().players[0];
    assert_eq!(a.flags, flag::REQUESTED);
    assert_eq!(a.request_count, 3);
    let mut got: Vec<_> = a.requests[..3].iter().map(|r| (r.id, r.priority)).collect();
    got.sort_unstable();
    assert_eq!(got, [(0x43, 0x2f), (0x43, 0x2f), (0x44, 0x30)]);
    g.ai_mut().players[1].flags = flag::ARMY_COMPARED | flag::SPENT;
    g.ai_request_unit(1, Context::Region(1, 2), 0x25, 0x30, false, false);
    assert_eq!(g.ai().players[1].request_count, 0);
    g.ai_request_unit(1, Context::Region(1, 2), 0x25, 0x30, true, true);
    let a = &g.ai().players[1];
    assert_eq!(a.request_count, 1);
    let both = flag::SPENT | flag::REQUESTED;
    assert_eq!(a.flags & both, both);
}

/// A record moved between regions keeps its slot (the free list is LIFO) and goes to the head
/// of its new list, the ground counts following; a freed record keeps its fields.
#[test]
fn moving_military_keeps_the_record() {
    use crate::list::Slot;
    let list = |ai: &super::AiState, r| {
        ai.military
            .iter(ai.region(0, r).military)
            .collect::<Vec<_>>()
    };
    let mut g = ai_game();
    let b = Slot::new(2);
    g.add_military_ai((0, 1), Slot::new(1), true);
    g.add_military_ai((0, 1), b, true);
    assert_eq!(list(g.ai(), 1), [1, 0]);
    assert_eq!(g.ai().region(0, 1).ground_unit_count, 2);
    g.add_military_ai((0, 2), Slot::new(3), true);
    g.move_military(0, (0, 2));
    let ai = g.ai();
    assert_eq!(list(ai, 2), [0, 2]);
    assert_eq!(list(ai, 1), [1]);
    assert_eq!(ai.region(0, 1).ground_unit_count, 1);
    assert_eq!(ai.region(0, 2).ground_unit_count, 2);
    assert_eq!(ai.military.rec[0].region, (0, 2));
    g.remove_military_ai_from_region(1);
    let ai = g.ai();
    assert_eq!(ai.military.free_list().take(2).collect::<Vec<_>>(), [1, 3]);
    assert_eq!(ai.military.rec[1].parent, b);
    assert_eq!(ai.region(0, 1).military, NONE);
}

/// A computer's building with AI that is hit stamps the request time, puts its town in battle
/// and flags its region unsafe; the same hit on a human's building changes no AI state.
#[test]
fn a_hit_building_stamps_its_town() {
    use crate::list::Slot;
    use crate::setup::player_kind;
    let mut g = ai_game();
    g.triggers.elapsed_seconds = 77;
    let (v, a) = (Slot::new(1), Slot::new(2));
    g.units[v].unit_id = broodling_rules::UnitId(0x6a);
    g.units[v].status_flags |= crate::unit::status::COMPLETED;
    g.units[a].player = 1;
    let before = g.ai().clone();
    g.ai_unit_was_hit(v, a, true, false);
    assert!(*g.ai() == before, "a human's building");
    g.players.kinds[0] = player_kind::COMPUTER;
    let ai = g.ai_mut();
    let mut towns = ai.town_lists[0];
    let t = ai.towns.alloc_front(&mut towns).unwrap();
    ai.town_lists[0] = towns;
    let mut head = NONE;
    let b = ai.buildings.alloc_front(&mut head).unwrap();
    ai.buildings.rec[usize::from(b)].town = t;
    g.units[v].held.ai = super::UnitAi::Building(b);
    g.ai_unit_was_hit(v, a, true, false);
    let ai = g.ai();
    assert_eq!(ai.players[0].request_stamp_second, 77);
    assert_eq!(ai.towns.rec[usize::from(t)].in_battle, 1);
    assert_eq!(ai.region(0, 0).flags, super::regions::rflag::UNSAFE);
}

/// `attack_clear` empties the force and the attack region and time, and returns each region in
/// state 8 (only) to 0, important ones at priority add 40.
#[test]
fn attack_clear_releases_the_staging_regions() {
    use super::regions::rflag;
    let mut g = ai_game();
    let a = &mut g.ai_mut().players[0];
    a.attack_force[0] = 0x26;
    a.attack_grouping_region = 3;
    a.last_attack_second = 500;
    for (r, s, f) in [
        (1, 8, 0),
        (2, 8, rflag::IMPORTANT | rflag::UNSAFE),
        (3, 9, 0),
    ] {
        let reg = g.ai_mut().region_mut(0, r);
        reg.state = s;
        reg.flags = f;
        reg.target_region = 2;
    }
    g.ai_attack_clear(0, false);
    let ai = g.ai();
    assert_eq!(ai.players[0].attack_force[0], 0);
    assert_eq!(ai.players[0].attack_grouping_region, 0);
    assert_eq!(ai.players[0].last_attack_second, 500);
    let got: Vec<_> = (1..4)
        .map(|r| {
            let x = ai.region(0, r);
            (x.state, x.defense_priority_add, x.flags, x.target_region)
        })
        .collect();
    assert_eq!(
        got,
        [(0, 10, 0, 2), (0, 40, rflag::IMPORTANT, 2), (9, 0, 0, 2)]
    );
    g.ai_attack_clear(0, true);
    assert_eq!(g.ai().players[0].last_attack_second, 0);
}
