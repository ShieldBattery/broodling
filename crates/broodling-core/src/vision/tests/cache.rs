//! Compare incremental sprite visibility (kernel.md Pass 8) with sampling the
//! full tile words after every frame, including after a rollback.

use super::*;
use crate::game::{Game, GameConfig};
use crate::limits::PoolLimits;
use crate::list::Slot;
use crate::terrain::{MapTiles, Terrain};
use crate::world::World;
use proptest::prelude::*;
use std::cell::RefCell;

const W: usize = 72;
const H: usize = 24;
// Top left of each 3 by 2 Supply Depot. Both straddle four 8 by 8 blocks.
// The second also crosses a tile word and a dirty-block word.
const DEPOTS: [(usize, usize); 2] = [(7, 7), (63, 15)];

fn setup() -> (Game, [Slot; 2]) {
    let mut g = Game::new(GameConfig {
        limits: PoolLimits::LEGACY,
        map_tiles: (W as u16, H as u16),
        tileset: 0,
        seed: 0,
        brood_war: true,
    });
    let terrain = Terrain::build(&MapTiles {
        width: W as u16,
        height: H as u16,
        tileset: 0,
        tiles: &[0x20; W * H],
    })
    .unwrap();
    g.world = World::new(terrain.into());
    // Neutral buildings contribute no sight of their own on refresh frames.
    g.players.kinds[11] = crate::setup::player_kind::NEUTRAL;
    let depots = DEPOTS.map(|(x, y)| {
        let u = g
            .create_unit(UnitId(0x6d), (x * 32 + 48) as i16, (y * 32 + 32) as i16, 11)
            .unwrap();
        g.complete_unit_without_placement(u);
        u
    });
    for _ in 0..20 {
        g.step_frame(&[]);
    }
    for u in depots {
        assert_eq!(g.units.mover_state[u.index()], 1, "parked");
    }
    assert!(g.inexact().is_none(), "{:?}", g.inexact());
    (g, depots)
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Reveal((i32, i32), u32, Viewer, u8),
    Refresh,
    Save,
    Restore,
    Restart,
}

// Range zero reveals the 3 by 3 ground core. Only its top left tile hits
// the depot, in the diagonally opposite block from the one it is filed in.
fn corner(i: usize, mask: u8) -> Op {
    let (x, y) = DEPOTS[i];
    Op::Reveal(
        ((x + 3) as i32, (y + 2) as i32),
        0,
        Viewer::Ground(Elevation::Low),
        mask,
    )
}

struct Trial {
    game: Game,
    snapshot: Game,
}

impl Trial {
    fn new(start: &Game) -> Self {
        Self {
            game: start.copy_buffer(),
            snapshot: start.copy_buffer(),
        }
    }

    fn run(&mut self, start: &Game, depots: [Slot; 2], ops: &[Op]) {
        let g = &mut self.game;
        g.copy_from(start);
        self.snapshot.copy_from(start);
        let mut model: Vec<_> = start.world.flags.iter().map(|f| f | VISION_BITS).collect();
        let mut saved = model.clone();
        // A copy always takes a full visibility pass. Prime it before the first reveal.
        g.step_frame(&[]);
        assert!(!g.units.pass8_full_needed && !g.units.movers_dirty);
        for &op in ops {
            match op {
                Op::Reveal((x, y), range, viewer, mask) => {
                    let before = model.clone();
                    reference_reveal(
                        &mut model,
                        (W as i32, H as i32),
                        (x * 32, y * 32),
                        range,
                        viewer,
                        mask.into(),
                    );
                    let changed = g.world.vision.reveal_tile_with(
                        &g.world.flags,
                        &mut g.sight_memo,
                        &mut g.vision_stamps,
                        (x, y),
                        range,
                        viewer,
                        mask.into(),
                    );
                    assert_eq!(changed, model != before, "{op:?}");
                }
                Op::Refresh => {
                    g.countdowns.vision.force_refresh();
                    for f in &mut model {
                        *f |= NOT_VISIBLE;
                    }
                }
                Op::Save => {
                    self.snapshot.copy_from(g);
                    saved.clone_from(&model);
                }
                Op::Restore => {
                    g.copy_from(&self.snapshot);
                    model.clone_from(&saved);
                }
                Op::Restart => g.vision_stamps.jump_near_restart(0),
            }
            g.step_frame(&[]);
            for ((x, y), u) in DEPOTS.into_iter().zip(depots) {
                let mut hidden = VISION_BITS;
                for row in y..y + 2 {
                    for col in x..x + 3 {
                        hidden &= model[row * W + col];
                    }
                }
                let s = &g.sprites[g.units[u].flingy.sprite];
                assert_eq!(s.visibility, !hidden as u8, "depot {u:?} after {op:?}");
                let rect = [x, y, x + 2, y + 1].map(|v| v as u8);
                assert_eq!(
                    g.world.vision.sample_rect(rect, Sampled::Explored),
                    !(hidden >> 8) as u8,
                    "explored after {op:?}"
                );
            }
        }
        for (i, f) in model.into_iter().enumerate() {
            assert_eq!(g.world.vision.tile_word(i), f & VISION_BITS, "tile {i}");
        }
        assert!(g.inexact().is_none(), "{:?}", g.inexact());
    }
}

#[test]
fn short_visibility_histories() {
    let (start, depots) = setup();
    let mut trial = Trial::new(&start);
    let ops = [
        corner(1, 1),
        corner(1, 3),
        corner(0, 128),
        Op::Refresh,
        Op::Save,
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
            trial.run(&start, depots, &trace);
        }
    }
}

fn histories() -> impl Strategy<Value = Vec<Op>> {
    (any::<bool>(), any::<bool>()).prop_flat_map(|(rollback, restart)| {
        let reveal = ((0..W as i32, 0..H as i32), 0..12u32, 0..4usize, any::<u8>())
            .prop_map(|(p, r, v, m)| Op::Reveal(p, r, VIEWERS[v], m));
        let repeated = (0..2usize, prop::sample::select(vec![1, 2, 3, 128, 255]))
            .prop_map(|(i, m)| corner(i, m));
        let op = prop_oneof![
            4 => repeated,
            3 => reveal,
            2 => Just(Op::Refresh),
            u32::from(rollback) => Just(Op::Save),
            u32::from(rollback) => Just(Op::Restore),
            u32::from(restart) => Just(Op::Restart),
        ];
        prop::collection::vec(op, 5..=32)
    })
}

#[test]
fn cached_visibility_matches_fresh_tile_samples() {
    let (start, depots) = setup();
    let trial = RefCell::new(Trial::new(&start));
    proptest!(|(ops in histories())| {
        trial.borrow_mut().run(&start, depots, &ops);
    });
}

/// A reveal kept across a full cycle of the memo's nonzero u16 epochs must
/// still reveal its player again. Use a different origin to advance the epoch
/// without refreshing the entry under test.
#[test]
fn a_reveal_survives_epoch_wrap() {
    let mut planes = TileBitplanes::new(8, 3);
    let mut memo = SightMemo::for_tiles(24);
    let mut stamps = VisionStamps::new();
    for epoch in 0..=u16::MAX {
        planes.reset_visibility();
        stamps.touch_all_visible();
        let x = if epoch == 0 || epoch == u16::MAX {
            1
        } else {
            6
        };
        let changed = planes.reveal_tile_with(
            &[0; 24],
            &mut memo,
            &mut stamps,
            (x, 1),
            0,
            Viewer::Ground(Elevation::Low),
            1,
        );
        assert!(changed, "epoch {epoch}");
    }
    assert_eq!(planes.visible_byte_at_xy(1, 1), 1);
    assert_eq!(planes.visible_byte_at_xy(6, 1), 0);
    assert_eq!(planes.explored_byte_at(14), 1);
}
