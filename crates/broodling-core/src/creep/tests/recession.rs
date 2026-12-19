//! Disappearing creep (creep.md 3.1, 3.4, 3.5). Keep one newest-first sequence and
//! recompute every neighbor count from the tiles whenever the lists are observed.

use super::*;
use proptest::prelude::{Just, Strategy, any, prop, prop_oneof, proptest};

const SIDE: usize = 4;
const TILES: usize = SIDE * SIDE;

fn xy(i: usize) -> (u8, u8) {
    ((i % SIDE) as u8, (i / SIDE) as u8)
}

fn adjacent(i: usize, j: usize) -> bool {
    let (x, y) = xy(i);
    let (a, b) = xy(j);
    x.abs_diff(a).max(y.abs_diff(b)) == 1
}

#[derive(Default)]
struct Model {
    creep: [bool; TILES],
    pending: Vec<usize>,
    wait: i32,
}

impl Model {
    fn lists(&self) -> [Vec<usize>; 9] {
        let mut lists = std::array::from_fn(|_| Vec::new());
        for &i in &self.pending {
            let n = (0..TILES)
                .filter(|&j| self.creep[j] && adjacent(i, j))
                .count();
            lists[n].push(i);
        }
        lists
    }

    fn set(&mut self, i: usize, creep: bool) {
        self.creep[i] = creep;
        // All and only the adjacent entries change count. Each goes to the front in
        // row order, so the last one visited precedes the others. Preserve all other ties.
        self.pending
            .sort_by_key(|&j| if adjacent(i, j) { TILES - j } else { TILES + 1 });
    }

    fn tick(&mut self, rng: &mut Rng) {
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        self.wait = 9; // At most 16 entries in use.
        if let Some(list) = self.lists().iter().find(|l| !l.is_empty()) {
            let i = list[usize::from(rng.draw()) * list.len() / 32768];
            self.pending.retain(|&j| j != i);
            // Tile zero had creep on the map, so it has no original to restore.
            if i != 0 {
                self.set(i, false);
            }
        }
    }

    fn check(&self, map: &Map) {
        let r = &map.receding;
        assert_eq!(r.recede_timer, self.wait);
        assert_eq!(r.retry_timer, 3);
        assert_eq!(r.free_count() as usize + self.pending.len(), 1024);
        for (n, list) in self.lists().into_iter().enumerate() {
            assert_eq!(r.sizes()[n] as usize, list.len());
            assert_eq!(
                r.list(n).collect::<Vec<_>>(),
                list.into_iter().map(xy).collect::<Vec<_>>(),
                "list {n}"
            );
        }
        for (i, &on) in self.creep.iter().enumerate() {
            assert_eq!(map.ids[i], if on { CREEP_TILE_ID } else { GROUND });
            assert_eq!(map.originals[i], if on && i != 0 { GROUND } else { 0 });
            assert_eq!(map.flags[i] & bit::CREEP != 0, on);
            assert_eq!(
                map.flags[i] & bit::CREEP_RECEDING != 0,
                self.pending.contains(&i)
            );
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Place(usize),
    Register(usize),
    Stop(usize),
    Tick(u8),
    Restore,
}

fn run(empty: &RecedingCreep, seed: u32, ops: &[Op]) {
    let mut map = Map {
        w: SIDE as u16,
        h: SIDE as u16,
        flags: vec![bit::WALKABLE; TILES],
        ids: vec![GROUND; TILES],
        originals: vec![0; TILES],
        receding: empty.clone(),
    };
    map.receding.retry_timer = 3;
    map.ids[0] = CREEP_TILE_ID;
    map.flags[0] |= bit::CREEP;
    let mut model = Model::default();
    model.creep[0] = true;
    let mut rng = Rng::new(seed);
    let mut expected = rng;
    // Three neighbors around a hole. Filling it refiles several tiles at once.
    let start = [
        Op::Place(1),
        Op::Place(4),
        Op::Register(0),
        Op::Register(0),
        Op::Register(0),
    ];
    for &op in start.iter().chain(ops) {
        match op {
            Op::Place(i) => {
                if !model.creep[i] {
                    map.view().place(i);
                    model.set(i, true);
                }
            }
            Op::Register(k) => {
                let available: Vec<_> = (0..TILES)
                    .filter(|&i| model.creep[i] && !model.pending.contains(&i))
                    .collect();
                if !available.is_empty() {
                    let i = available[k % available.len()];
                    let (x, y) = xy(i);
                    assert!(map.view().register_receding(x.into(), y.into()));
                    model.pending.insert(0, i);
                }
            }
            Op::Stop(i) => {
                // An unfinished Creep Colony protects its 2 by 2 footprint.
                let (x, y) = (i % 3 + 1, i / 3 + 1);
                map.view()
                    .stop_receding(CREEP_COLONY, x as i32 * 32, y as i32 * 32, false);
                model.pending.retain(|&j| {
                    !(x - 1..=x).contains(&(j % SIDE)) || !(y - 1..=y).contains(&(j / SIDE))
                });
            }
            Op::Tick(n) => {
                for _ in 0..n {
                    map.view().recede_step(&mut rng);
                    model.tick(&mut expected);
                }
            }
            Op::Restore => {
                let r = &map.receding;
                let lists = std::array::from_fn(|n| r.list(n).collect());
                map.receding =
                    RecedingCreep::from_lists(&lists, r.recede_timer, r.retry_timer).unwrap();
            }
        }
        assert_eq!(rng, expected);
        model.check(&map);
    }
}

#[test]
fn short_recession_histories() {
    let empty = RecedingCreep::default();
    let ops = [
        Op::Place(5),
        Op::Register(0),
        Op::Stop(1),
        Op::Tick(1),
        Op::Tick(10),
        Op::Restore,
    ];
    for len in 0..=3 {
        for mut code in 0..ops.len().pow(len) {
            let trace: Vec<_> = (0..len)
                .map(|_| {
                    let op = ops[code % ops.len()];
                    code /= ops.len();
                    op
                })
                .collect();
            run(&empty, 0, &trace);
        }
    }
}

fn history() -> impl Strategy<Value = Vec<Op>> {
    // Some histories only add and recede tiles. Others also interrupt recession
    // with a new building or rebuild the lists from a saved game.
    (any::<bool>(), any::<bool>()).prop_flat_map(|(stop, restore)| {
        let op = prop_oneof![
            6 => (0..TILES).prop_map(Op::Place),
            6 => (0..TILES).prop_map(Op::Register),
            4 => (1..=11u8).prop_map(Op::Tick),
            3 * u32::from(stop) => (0..9usize).prop_map(Op::Stop),
            u32::from(restore) => Just(Op::Restore),
        ];
        prop::collection::vec(op, 5..=40)
    })
}

#[test]
fn recession_matches_fresh_neighbor_counts() {
    let empty = RecedingCreep::default();
    proptest!(|(ops in history(), seed in any::<u32>())| {
        run(&empty, seed, &ops);
    });
}

/// At each threshold the delay is set from the number of slots free *before* removal.
#[test]
fn full_pool_refuses_then_reuses_the_next_release() {
    let mut map = Map {
        w: 256,
        h: 5,
        flags: vec![bit::WALKABLE | bit::CREEP; 1280],
        ids: vec![CREEP_TILE_ID; 1280],
        originals: vec![GROUND; 1280],
        receding: RecedingCreep::default(),
    };
    for i in 0..1024 {
        assert!(map.view().register_receding(i % 256, i / 256));
    }
    let full = map.receding.clone();
    assert!(!map.view().register_receding(255, 4));
    assert!(map.receding == full);
    assert_eq!(map.flags[1279] & bit::CREEP_RECEDING, 0);

    let mut lists = std::array::from_fn(|n| full.list(n).collect::<Vec<_>>());
    map.receding = RecedingCreep::from_lists(&lists, 0, 0).unwrap();
    lists[3].push((255, 4));
    assert!(RecedingCreep::from_lists(&lists, 0, 0).is_none());

    let mut rng = Rng::new(0);
    map.view().recede_step(&mut rng);
    assert!(map.view().register_receding(255, 4));
    assert_eq!(map.receding.free_count(), 0);

    let mut wait = 1;
    for free in 0..1024 {
        for _ in 0..wait {
            map.view().recede_step(&mut rng);
        }
        assert_eq!(map.receding.free_count(), free);
        map.view().recede_step(&mut rng);
        wait = [1, 3, 5, 6, 7, 8, 9, 9][usize::from(free / 128)];
        assert_eq!(map.receding.recede_timer, wait);
        assert_eq!(map.receding.free_count(), free + 1);
    }
    assert_eq!(rng.draws(), 1025);
    assert!(map.flags.iter().all(|f| f & bit::CREEP_RECEDING == 0));
    assert_eq!(map.ids[1279], GROUND);
}
