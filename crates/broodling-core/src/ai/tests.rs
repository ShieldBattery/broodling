use super::NONE;
use super::scripts::{Scripts, flag};
use proptest::prelude::*;

/// A new script heads the active list, its center at the area's midpoints, and a slot freed by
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

/// Freeing a script moves the head when the head is that script, whatever its `prev`.
#[test]
fn freeing_the_head_script_moves_the_head_by_identity() {
    let mut s = Scripts::default();
    let a = s.create(1, 0x10, None, false).unwrap();
    let b = s.create(1, 0x10, None, false).unwrap();
    assert_eq!(s.active().collect::<Vec<_>>(), [b, a]);
    s.pool.prev[usize::from(b)] = a;
    s.free(b);
    assert_eq!(s.head, a);
    assert_eq!(s.pool.free, b);
}

/// A walk that goes on past the pool's size is marked and stops.
#[test]
fn a_script_walk_longer_than_the_pool_stops() {
    let mut g = crate::testkit::game();
    let a = g.scripts.create(1, 0x10, None, false).unwrap();
    let b = g.scripts.create(1, 0x10, None, false).unwrap();
    for i in [a, b] {
        g.scripts.pool.rec[usize::from(i)].wait = 1000;
    }
    g.scripts.pool.next[usize::from(a)] = b;
    g.step_ai_scripts();
    assert!(g.inexact().is_some());
    let waits = [a, b].map(|i| g.scripts.pool.rec[usize::from(i)].wait);
    assert_eq!(
        waits.iter().map(|w| 1000 - w).sum::<u32>(),
        super::scripts::POOL as u32 + 1
    );
}

/// A game with AI state for regions 0 to 3 and no terrain.
fn ai_game() -> crate::game::Game {
    let mut g = crate::testkit::game();
    g.ai = Some(Box::new(super::AiState::new(4)));
    g
}

/// Both needs short: gas takes its share of the sum, as a byte. Needs whose sum wraps to 0 are
/// marked and spend no gas.
#[test]
fn spending_percentages_divide_by_the_needs() {
    let mut g = ai_game();
    let a = &mut g.ai_mut().players[0];
    (a.mineral_need, a.gas_need) = (150, 50);
    assert_eq!(g.ai_spending_percentages(0), (25, 75));
    let a = &mut g.ai_mut().players[0];
    (a.mineral_need, a.gas_need) = (0x8000_0000, 0x8000_0000);
    assert!(g.inexact().is_none());
    assert_eq!(g.ai_spending_percentages(0), (0, 100));
    assert!(g.inexact().is_some());
}

/// The budget test charges a Lurker its supply less its Hydralisk's, as the supply check does:
/// 2 half supply, not 4.
#[test]
fn a_lurker_request_budgets_the_supply_it_adds() {
    use broodling_rules::UnitId;
    let mut g = ai_game();
    (g.players.minerals[0], g.players.gas[0]) = (50, 100);
    g.players.supply_max[0][0] = 400;
    g.players.completed.supply[0][0] = 2;
    let a = &mut g.ai_mut().players[0];
    (a.minerals_available, a.gas_available, a.supply_available) = (50, 100, 2);
    assert!(g.ai_can_afford(0, UnitId(0x67)));
    g.ai_mut().players[0].supply_available = 1;
    assert!(!g.ai_can_afford(0, UnitId(0x67)));
}

/// A unit of player 11 holding building AI (a stale record's) is marked where the AI would
/// read its player's data; a new unit in its slot holds no AI.
#[test]
fn ai_of_a_player_past_7_is_marked() {
    use broodling_rules::UnitId;
    let mut g = ai_game();
    let u = g.create_unit(UnitId(0x6d), 320, 320, 11).expect("created");
    g.units[u].ai = super::UnitAi::Building(0);
    assert!(g.ai_progress_request(u));
    assert!(g.inexact().is_some());
    let mut g = ai_game();
    let u = g.create_unit(UnitId(0x00), 320, 320, 11).expect("created");
    g.units[u].ai = super::UnitAi::Military(0);
    assert_eq!(g.choose_ai_patrol_target(u), g.units[u].flingy.position);
    assert!(g.inexact().is_some());
    let free = g.units.pool.peek_free().expect("a free slot");
    g.units[free].ai = super::UnitAi::Military(0);
    let v = g.create_unit(UnitId(0x00), 320, 320, 0).expect("created");
    assert_eq!(v, free);
    assert_eq!(g.units[v].ai, super::UnitAi::None);
}

/// A defense request clears flag 0x1 and sets 0x40; an Archon brings two High Templar one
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
    g.units[v].ai = super::UnitAi::Building(b);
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

/// An unassigned guard is requested at once from a fresh slot: the unit at 0x32 for the
/// guard, its prerequisite at 0x31 for its home's region. It is not due again until its build
/// time has passed, and an attempt a recent hit suppresses still restarts the wait.
#[test]
fn a_guard_is_requested_when_due() {
    use super::{Context, Request};
    use crate::geom::Point;
    let mut g = ai_game();
    g.triggers.elapsed_seconds = 100;
    g.add_guard_ai_request(0, 0x67, Point { x: 10, y: 20 });
    g.step_guard_ai(0);
    let a = &g.ai().players[0];
    let mut got: Vec<Request> = a.requests[..usize::from(a.request_count)].to_vec();
    got.sort_by_key(|r| r.priority);
    let want = [
        Request {
            priority: 0x31,
            kind: 1,
            id: 0x26,
            context: Context::Region(0, 0),
        },
        Request {
            priority: 0x32,
            kind: 2,
            id: 0x67,
            context: Context::Guard(0),
        },
    ];
    assert_eq!(got, want);
    assert_eq!(g.ai().guards.rec[0].previous_update, 100);
    let bt = u32::from(g.unit_build_time(0x67)) + u32::from(g.unit_build_time(0x26));
    let due = 100 + 5 + bt / 15;
    g.ai_mut().players[0].request_count = 0;
    g.triggers.elapsed_seconds = due;
    g.step_guard_ai(0);
    assert_eq!(g.ai().players[0].request_count, 0);
    g.triggers.elapsed_seconds = due + 1;
    g.ai_mut().players[0].request_stamp_second = due - 5;
    g.step_guard_ai(0);
    assert_eq!(g.ai().players[0].request_count, 0);
    assert_eq!(g.ai().guards.rec[0].previous_update, due + 1);
}

/// Before a first town every unassigned guard is freed in list order, the last freed heading
/// the free list; a record freed while a queue slot still names it is written all the same.
#[test]
fn unassigned_guards_go_and_a_freed_one_is_still_filled() {
    use crate::geom::Point;
    use crate::list::Slot;
    let mut g = ai_game();
    let at = Point { x: 1, y: 1 };
    for id in [0x00, 0x22, 0x20] {
        g.add_guard_ai_request(0, id, at);
    }
    g.ai_mut().guards.rec[0].parent = Slot::new(5);
    g.remove_unassigned_guard_ai(0);
    let ai = g.ai();
    assert_eq!(ai.guards.iter(ai.guard_lists[0]).collect::<Vec<_>>(), [0]);
    assert_eq!(ai.guards.free_list().take(3).collect::<Vec<_>>(), [1, 2, 3]);
    g.attach_guard_ai_to_unit(1, Slot::new(7));
    assert_eq!(g.ai().guards.rec[1].parent, Slot::new(7));
    assert_eq!(g.units[Slot::new(7)].ai, super::UnitAi::Guard(1));
}

/// A pending unit matching an unassigned guard exactly brings forward every unassigned guard
/// of its type that was ever requested, a sieged tank's counting as the tank's: so a pending
/// Siege Tank (siege mode) finds its guard yet expedites nothing.
#[test]
fn a_pending_unit_expedites_its_guards() {
    use crate::geom::Point;
    let mut g = ai_game();
    let at = Point { x: 1, y: 1 };
    g.add_guard_ai_request(0, 0x1e, at);
    g.add_guard_ai_request(0, 0x05, at);
    g.ai_mut().guards.rec[0].previous_update = 50;
    assert!(g.expedite_unassigned_guards(0, 0x1e));
    assert_eq!(g.ai().guards.rec[0].previous_update, 50);
    assert!(g.expedite_unassigned_guards(0, 0x05));
    let ai = g.ai();
    assert_eq!(ai.guards.rec[0].previous_update, 1);
    assert_eq!(ai.guards.rec[1].previous_update, 0);
}

/// `ai_attack_prepare`'s shortcuts: the throttle answers 1 and writes nothing; a staging region
/// still gathering (state 8) answers 0, so `attack_do` blocks, and one that left it answers 1.
#[test]
fn an_attack_preparation_waits_on_its_staging_region() {
    let mut g = ai_game();
    g.ai_mut().players[0].cooldowns[2] = 1;
    assert!(g.ai_attack_prepare(0, (0, 0), true, false));
    assert_eq!(g.ai().players[0].flags, 0);
    let a = &mut g.ai_mut().players[0];
    a.cooldowns[2] = 0;
    a.attack_grouping_region = 3;
    g.ai_mut().region_mut(0, 2).state = 8;
    assert!(!g.ai_attack_prepare(0, (0, 0), true, false));
    g.ai_mut().region_mut(0, 2).state = 1;
    assert!(g.ai_attack_prepare(0, (0, 0), true, false));
    assert_eq!(g.ai().players[0].flags, 0);
}

/// A unit leaving a gathering region fulfills the first force entry of its type, a sieged tank
/// counting as one in tank mode; the entry reads as id 0xE4 from then on.
#[test]
fn a_staging_unit_fulfills_its_force_entry() {
    let mut g = ai_game();
    g.ai_mut().players[0].attack_force[..3].copy_from_slice(&[0x26, 6, 6]);
    g.mark_ai_attack_force_unit_fulfilled(0, 0x1e);
    g.mark_ai_attack_force_unit_fulfilled(0, 0x2a);
    assert_eq!(g.ai().players[0].attack_force[..4], [0x26, 0xe5, 6, 0]);
}

/// A region flagged for a Turret holds `wait_turrets`, not `wait_bunkers`, and has the oldest
/// town ask for one at 0x50 as a town building.
#[test]
fn a_flagged_region_asks_its_town_for_a_turret() {
    use super::regions::rflag;
    let mut g = ai_game();
    assert!(g.ai_no_region_flagged(0, rflag::TURRET));
    g.ai_mut().region_mut(0, 2).flags |= rflag::TURRET;
    assert!(g.ai_no_region_flagged(0, rflag::BUNKER));
    assert!(!g.ai_no_region_flagged(0, rflag::TURRET));
    g.ai_town_defenses(0, 0);
    let a = &g.ai().players[0];
    assert_eq!(a.request_count, 1);
    let r = a.requests[0];
    assert_eq!((r.kind, r.id, r.priority), (3, 0x7c, 0x50));
}

/// The game's reachability flood: rescans regions `1..count` in order until a pass marks
/// nothing (`ai_regions_are_reachable`).
fn rescan_flood(neighbors: &[Vec<u16>], targets: &[bool], state: &mut [u8], s: u16) {
    state.fill(0);
    state[usize::from(s)] = 1;
    loop {
        let mut found = false;
        for r in 1..neighbors.len() {
            if state[r] != 1 {
                continue;
            }
            state[r] = 2;
            for &n in &neighbors[r] {
                let k = usize::from(n);
                if state[k] == 0 {
                    state[k] = if targets[k] { 2 } else { 1 };
                    found = true;
                }
            }
        }
        if !found {
            return;
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]
    /// The worklist flood leaves every slot as the game's rescans do, whatever the graph, the
    /// targets, the source (region 0 included) and the slots' old values.
    #[test]
    fn the_reachability_flood_matches_the_rescans(
        graph in (1usize..48).prop_flat_map(|n| (
            prop::collection::vec(prop::collection::vec(0..n as u16, 0..6), n),
            prop::collection::vec(prop::bool::weighted(0.2), n),
            0..n as u16,
        )),
        junk in prop::collection::vec(0u8..3, 64),
    ) {
        let (neighbors, targets, s) = graph;
        let regions: Vec<_> = (0..neighbors.len() as u16)
            .map(|r| {
                let mut x = super::AiRegion::new(0, r);
                if targets[usize::from(r)] {
                    x.ground_target = crate::list::Slot::new(1);
                }
                x
            })
            .collect();
        let mut want = junk.clone();
        rescan_flood(&neighbors, &targets, &mut want, s);
        let mut got = junk;
        super::expand::reachability_flood(|r| &neighbors[usize::from(r)], &regions, &mut got, s);
        prop_assert_eq!(got, want);
    }
}

/// A point off the map within 0 to 8191 in both axes is in region 0; any other has no region,
/// and the AI's lookup marks it and takes region 0.
#[test]
fn an_off_map_point_is_region_0_or_marked() {
    use super::regions::table_region;
    use crate::terrain::{MapTiles, Terrain};
    let tiles = vec![0x20u16; 64 * 64];
    let map = MapTiles {
        width: 64,
        height: 64,
        tileset: 0,
        tiles: &tiles,
    };
    let t = Terrain::build(&map).expect("builds");
    let on = t.regions().region_at(100, 100);
    assert_ne!(on, 0);
    assert_eq!(table_region(&t, 100, 100), Some(on));
    for (x, y) in [(3000, 500), (100, 2048), (8191, 8191), (2047, 2048)] {
        assert_eq!(table_region(&t, x, y), Some(0), "({x}, {y})");
    }
    for (x, y) in [(-1, 100), (100, -32), (8192, 0), (0, 8192), (-32768, 32767)] {
        assert_eq!(table_region(&t, x, y), None, "({x}, {y})");
    }
    let mut g = crate::testkit::game();
    g.world = crate::world::World::new(std::sync::Arc::new(t));
    assert_eq!(g.ai_region_at(3000, 500), 0);
    assert!(g.inexact().is_none());
    assert_eq!(g.ai_region_at(-5, 500), 0);
    assert!(g.inexact().is_some());
}

/// An empty Bunker is judged by its own order target: one at a flying unit of the caster's side
/// makes it a Disruption Web target, as a loaded Bunker is by its first passenger's.
#[test]
fn an_empty_bunker_aiming_at_a_friendly_flyer_draws_a_web() {
    use broodling_rules::UnitId;
    const CORSAIR: u16 = 0x3c;
    const SCOUT: u16 = 0x46;
    const BUNKER: u16 = 0x7d;
    let mut g = crate::testkit::game();
    g.ai = Some(Box::new(super::AiState::new(0)));
    let mut unit = |id: u16, x: i16, player: u8| {
        let u = g.create_unit(UnitId(id), x, 500, player).expect("created");
        g.complete_unit_without_placement(u);
        u
    };
    let corsair = unit(CORSAIR, 500, 0);
    let scout = unit(SCOUT, 600, 0);
    let bunker = unit(BUNKER, 700, 1);
    let s = g.units[bunker].flingy.sprite;
    g.sprites[s].visibility |= 1;
    assert_eq!(g.ai_web_target(corsair, false), crate::list::Slot::NONE);
    g.units[bunker].order_target.unit = scout;
    assert_eq!(g.ai_web_target(corsair, false), bunker);
}
