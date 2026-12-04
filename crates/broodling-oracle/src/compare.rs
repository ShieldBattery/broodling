//! The whole engine state against a real dump: a structured list of differences rather than one
//! assertion, so partial progress is measurable.
//!
//! [`compare`] walks every piece of synced state the snapshot decodes and the engine keeps:
//! the RNG, the countdowns, the unit lists, every unit field by slot, each unit's sprite and
//! images, the lone sprites, pool use, the finder arrays and every tile. Each check is counted
//! under a class (the field), and each mismatch recorded with the object, the game's value and
//! the engine's. Exclusions are only where a spec says the state is not synced; each is stated
//! where it is applied.

mod ai;
mod bullets;
mod globals;
mod held;
mod sprites;
mod state;
mod tiles;
mod units;

pub use tiles::DumpTiles;

use crate::snapshot::Snapshot;
use broodling_core::Game;
use std::collections::BTreeMap;
use std::fmt::Debug;

/// One difference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diff {
    /// What kind of state differs (`unit.hp`, `tile.flags`, ...).
    pub class: String,
    /// Which object: a unit slot, a tile, a list.
    pub object: String,
    /// The real game's value.
    pub expected: String,
    /// The engine's value.
    pub actual: String,
}

/// Every check made and every difference found.
#[derive(Clone, Debug, Default)]
pub struct Comparison {
    /// Checks per class.
    pub checked: BTreeMap<String, usize>,
    pub diffs: Vec<Diff>,
}

impl Comparison {
    /// Record one check of `class` on `object`.
    pub fn check<T: PartialEq + Debug>(
        &mut self,
        class: &str,
        object: &str,
        expected: T,
        actual: T,
    ) {
        *self.checked.entry(class.to_string()).or_default() += 1;
        if expected != actual {
            self.diffs.push(Diff {
                class: class.to_string(),
                object: object.to_string(),
                expected: format!("{expected:?}"),
                actual: format!("{actual:?}"),
            });
        }
    }

    /// Differences per class.
    pub fn by_class(&self) -> BTreeMap<&str, Vec<&Diff>> {
        let mut out: BTreeMap<&str, Vec<&Diff>> = BTreeMap::new();
        for d in &self.diffs {
            out.entry(d.class.as_str()).or_default().push(d);
        }
        out
    }

    /// Classes with checks and no difference.
    pub fn passing(&self) -> Vec<&str> {
        let failing = self.by_class();
        self.checked
            .keys()
            .map(String::as_str)
            .filter(|c| !failing.contains_key(c))
            .collect()
    }

    /// A summary: every failing class with its count and first `examples` instances, then the
    /// passing classes.
    pub fn summary(&self, examples: usize) -> String {
        let mut s = String::new();
        for (class, diffs) in self.by_class() {
            let total = self.checked.get(class).copied().unwrap_or(0);
            s.push_str(&format!("FAIL {class}: {} of {total}\n", diffs.len()));
            for d in diffs.iter().take(examples) {
                s.push_str(&format!(
                    "    {}: game {}, engine {}\n",
                    d.object, d.expected, d.actual
                ));
            }
        }
        let passing: Vec<String> = self
            .passing()
            .into_iter()
            .map(|c| format!("{c} ({})", self.checked[c]))
            .collect();
        s.push_str(&format!("pass: {}\n", passing.join(", ")));
        s
    }
}

/// How many draws take the generator from `from` to `to`, if at most `limit`.
pub fn draws_between(from: u32, to: u32, limit: u32) -> Option<u32> {
    let mut rng = broodling_core::rng::Rng::new(from);
    for n in 0..=limit {
        if rng.seed() == to {
            return Some(n);
        }
        rng.draw();
    }
    None
}

/// Compare a game with a dump's snapshot and tiles.
pub fn compare(game: &Game, snap: &Snapshot, tiles: &DumpTiles) -> Comparison {
    let mut c = Comparison::default();
    c.check("rng seed", "game", snap.rng_seed, game.rng.seed());
    let w = snap.rng_words;
    c.check(
        "rng draws",
        "game",
        (w[2], [w[4], w[5]]),
        (game.rng.draws(), game.rng.source_draws()),
    );
    c.check("game seed", "game", w[1], game.game_seed);
    c.check("frame", "game", snap.frame, game.frame);
    // The viewer's mask is no simulation state, but a cloaked image's draw functions follow it
    // (`sprites.md` 8.3), so where the dump records it a replay's engine must hold the same. A
    // live game's mask is each client's own, which no dump of a replay shows.
    if let Some(v) = snap.local_visions.filter(|_| game.replay()) {
        c.check("viewer.local visions", "game", v, game.local_visions);
    }
    let cd = &game.countdowns;
    c.check(
        "countdown",
        "vision",
        snap.vision_update_counter,
        cd.vision.raw(),
    );
    c.check(
        "countdown",
        "main order",
        snap.order_timer_reset,
        cd.main_order.raw(),
    );
    c.check(
        "countdown",
        "secondary order",
        snap.secondary_order_timer_reset,
        cd.secondary_order.raw(),
    );
    c.check(
        "orders allocated",
        "game",
        snap.allocated_order_count,
        game.orders_used(),
    );
    // A shared control game's main players and starting races: commands, triggers and the
    // shared control start and departure read them, and only in a shared control game. The
    // main players are zero in any other game. The races are the game's
    // `cache_initial_player_types_and_races` of every game, but nothing reads
    // them outside shared control, so they are compared only there.
    c.check(
        "game.main players",
        "game",
        snap.game.team_game_main_player,
        game.shared_control.main_players,
    );
    if game.shared_control() {
        c.check(
            "game.starting races",
            "game",
            snap.game.starting_races,
            game.shared_control.starting_races,
        );
    }
    units::compare(&mut c, game, snap);
    sprites::compare(&mut c, game, snap);
    tiles::compare(&mut c, game, snap, tiles);
    bullets::compare(&mut c, game, snap);
    globals::compare(&mut c, game, snap);
    state::compare(&mut c, game, snap);
    ai::compare(&mut c, game, snap);
    c
}

/// Everything: [`compare`] with the dump's own tiles, plus the fields of `broodling_core::held`,
/// the computer AI's unit fields and the live game's pause and net state. For imported games: a
/// game started from frame 0 does not hold most of those.
pub fn compare_all(game: &Game, snap: &Snapshot) -> Comparison {
    let d = &snap.tiles.dcreep;
    let tiles = DumpTiles {
        flags: snap.tiles.flags.clone(),
        tile_ids: snap.tiles.tile_ids.clone(),
        creep_originals: snap.tiles.creep_originals.clone(),
        receding: Some(tiles::DumpReceding {
            lists: d
                .lists
                .iter()
                .map(|l| l.iter().map(|e| (e.x, e.y)).collect())
                .collect(),
            sizes: d.sizes,
            free_count: d.free_count,
            recede_timer: d.next_update,
            retry_timer: d.unit_next_update,
        }),
    };
    let mut c = compare(game, snap, &tiles);
    held::compare(&mut c, game, snap);
    c
}
