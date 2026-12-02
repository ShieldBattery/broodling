//! The engine's lone sprites against the real game's at the `init` boundary, before any object
//! step: every lone sprite in a real dump is created in a fresh `Game` and its sprite and image
//! list compared field by field. For a dump directory with its replay next to it, the doodads
//! are also created in the map's order from the replay's seed, which pins the list order and the
//! RNG-dependent waits too.
//!
//! Skipped when `assets/oracle` is absent.

use broodling_core::game::{Game, GameConfig};
use broodling_core::limits::PoolLimits;
use broodling_core::list::Slot;
use broodling_core::sprite::NO_RETURN;
use broodling_oracle::Dump;
use broodling_oracle::snapshot::{ImageSnap, Snapshot, SpriteSnap};
use broodling_rules::SpriteId;
use broodling_rules::generated::iscript::{INSTR_OFFSETS, SCRIPTS};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Matches and mismatches, the latter grouped by class (the field that differs).
#[derive(Default)]
struct Report {
    sprites: usize,
    matched: usize,
    mismatches: BTreeMap<String, Vec<String>>,
}

impl Report {
    fn miss(&mut self, class: &str, what: String) {
        self.mismatches
            .entry(class.to_string())
            .or_default()
            .push(what);
    }

    fn print(&self, name: &str) {
        eprintln!(
            "{name}: {} lone sprites, {} matched exactly",
            self.sprites, self.matched
        );
        for (class, cases) in &self.mismatches {
            eprintln!("  {class}: {} (first: {})", cases.len(), cases[0]);
        }
    }
}

/// The snapshot of a directory's `init` dump, if there is one.
fn init_snapshot(dir: &Path) -> Option<Snapshot> {
    let mut stems: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "csv")
                && p.file_stem()
                    .is_some_and(|s| s.to_string_lossy().ends_with("-init"))
        })
        .map(|p| p.with_extension(""))
        .collect();
    stems.sort();
    let dump = Dump::load(stems.first()?).expect("init dump loads");
    Some(Snapshot::read(&dump).expect("init dump decodes"))
}

fn fresh_game(snap: &Snapshot, tileset: u8, seed: u32) -> Game {
    Game::new(GameConfig {
        limits: PoolLimits::EXTENDED,
        map_tiles: snap.map_tiles,
        tileset,
        seed,
        brood_war: true,
    })
}

/// A script position as the game stores it: a byte offset into `iscript.bin`, 0 for none.
fn offset(index: u16) -> u16 {
    if index == NO_RETURN {
        0
    } else {
        INSTR_OFFSETS[usize::from(index)]
    }
}

/// Compare one engine sprite with the real one; true if everything matched.
fn compare(
    g: &Game,
    ours: Slot,
    snap: &Snapshot,
    real: &SpriteSnap,
    note: &str,
    r: &mut Report,
) -> bool {
    let at = format!("sprite id {} at {:?}{note}", real.sprite_id, real.position);
    let mut ok = true;
    let mut check = |r: &mut Report, class: &str, mine: String, theirs: String| {
        if mine != theirs {
            r.miss(class, format!("{at}: engine {mine}, game {theirs}"));
            ok = false;
        }
    };
    let s = g.sprite(ours);
    check(
        r,
        "sprite player",
        s.player.to_string(),
        real.player.to_string(),
    );
    check(
        r,
        "sprite flags",
        s.flags.to_string(),
        real.flags.to_string(),
    );
    check(
        r,
        "sprite visibility",
        s.visibility.to_string(),
        real.visibility_mask.to_string(),
    );
    check(
        r,
        "sprite elevation",
        s.elevation.to_string(),
        real.elevation.to_string(),
    );
    let mine: Vec<Slot> = g.sprite_images(ours).collect();
    let theirs: Vec<&ImageSnap> = real.images.iter().filter_map(|&i| snap.image(i)).collect();
    let ids = |v: Vec<u16>| format!("{v:?}");
    check(
        r,
        "image ids",
        ids(mine.iter().map(|&i| g.image(i).id.0).collect()),
        ids(theirs.iter().map(|i| i.image_id).collect()),
    );
    let main_index = |s: Slot| mine.iter().position(|&i| i == s);
    let real_main = real
        .main_image
        .and_then(|m| real.images.iter().position(|&i| i == m));
    check(
        r,
        "main image",
        format!("{:?}", main_index(s.main_image)),
        format!("{real_main:?}"),
    );
    for (&i, t) in mine.iter().zip(&theirs) {
        let m = g.image(i);
        let st = m.iscript;
        let fields = [
            ("image flags", m.flags.to_string(), t.flags.to_string()),
            (
                "draw function",
                m.draw_function.to_string(),
                t.drawfunc.to_string(),
            ),
            (
                "direction",
                m.direction.to_string(),
                t.direction.to_string(),
            ),
            (
                "offset",
                format!("{:?}", m.offset),
                format!("{:?}", t.offset),
            ),
            ("frameset", m.frameset.to_string(), t.frameset.to_string()),
            ("frame", m.frame.to_string(), t.frame.to_string()),
            (
                "iscript header",
                SCRIPTS[usize::from(st.script)].header.to_string(),
                t.iscript.header.to_string(),
            ),
            (
                "iscript pos",
                offset(st.pos).to_string(),
                t.iscript.pos.to_string(),
            ),
            (
                "iscript return",
                offset(st.return_pos).to_string(),
                t.iscript.return_pos.to_string(),
            ),
            (
                "iscript animation",
                st.animation.to_string(),
                t.iscript.animation.to_string(),
            ),
            (
                "iscript wait",
                st.wait.to_string(),
                t.iscript.wait.to_string(),
            ),
        ];
        for (class, mine, theirs) in fields {
            check(r, class, mine, theirs);
        }
    }
    ok
}

/// The real lone sprites of a snapshot, in list order.
fn real_lone_sprites(snap: &Snapshot) -> Vec<&SpriteSnap> {
    snap.lone_sprites
        .iter()
        .filter_map(|l| l.sprite.and_then(|s| snap.sprite(s)))
        .collect()
}

/// Each lone sprite alone in a fresh game. Waits drawn from the RNG are flagged, since the
/// seed at its creation is not known here.
fn compare_independently(snap: &Snapshot, tileset: u8) -> Report {
    let mut r = Report::default();
    for real in real_lone_sprites(snap) {
        r.sprites += 1;
        let mut g = fresh_game(snap, tileset, 0);
        let seed = g.rng.seed();
        let pos = real.position;
        let Some(ours) = g.create_lone_sprite(
            SpriteId(real.sprite_id),
            i32::from(pos.x),
            i32::from(pos.y),
            real.player,
        ) else {
            r.miss("creation failed", format!("sprite id {}", real.sprite_id));
            continue;
        };
        let note = if g.rng.seed() == seed { "" } else { " (drew)" };
        if compare(&g, ours, snap, real, note, &mut r) {
            r.matched += 1;
        }
        if let Some(e) = g.inexact() {
            r.miss("inexact", format!("sprite id {}: {e:?}", real.sprite_id));
        }
    }
    r
}

/// The cursor marker then the doodad lone sprites, created in map order from the replay's seed
/// and compared in list order. The marker comes first: the real list holds it at the head, and
/// second-position insertion leaves the first-created lone sprite there. Whatever creates it
/// at game start also hides it.
fn compare_in_map_order(snap: &Snapshot, replay: &Path) -> Report {
    let bytes = std::fs::read(replay).expect("replay reads");
    let loaded = broodling_load::game_setup_from_replay_with(
        &bytes,
        broodling_load::LoadOptions::ACCEPT_MALFORMED,
    )
    .expect("replay loads");
    // Every capture these read is of stock playback.
    let setup = loaded.setup.into_stock_playback();
    let mut g = fresh_game(snap, setup.map.tileset, setup.seed);
    let marker = g
        .create_lone_sprite(SpriteId(CURSOR_MARKER), 0, 0, 0)
        .expect("cursor marker");
    g.hide_sprite(marker);
    for d in setup.map.doodads.iter().filter(|d| d.flags & 0x1000 != 0) {
        g.create_lone_sprite(SpriteId(d.id), i32::from(d.x), i32::from(d.y), d.owner);
    }
    let mut r = Report::default();
    let real = real_lone_sprites(snap);
    let ours: Vec<Slot> = g.lone_sprites().collect();
    if ours.len() != real.len() {
        r.miss(
            "lone sprite count",
            format!("engine {}, game {}", ours.len(), real.len()),
        );
    }
    for (&o, t) in ours.iter().zip(&real) {
        r.sprites += 1;
        if compare(&g, o, snap, t, "", &mut r) {
            r.matched += 1;
        }
    }
    if let Some(e) = g.inexact() {
        r.miss("inexact", format!("{e:?}"));
    }
    r
}

/// The move-order cursor marker's sprite.
const CURSOR_MARKER: u16 = 318;

fn oracle_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/oracle")
}

#[test]
fn lone_sprites_match_the_real_game_at_init() {
    let root = oracle_root();
    let dirs = [root.join("runA"), root.join("anthem-zvp/dumps")];
    if !dirs.iter().any(|d| d.is_dir()) {
        eprintln!("assets/oracle is not present; skipping");
        return;
    }
    let mut unexpected = Vec::new();
    for dir in dirs.iter().filter(|d| d.is_dir()) {
        let Some(snap) = init_snapshot(dir) else {
            continue;
        };
        let replay = dir
            .parent()
            .and_then(|p| std::fs::read_dir(p).ok())
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "rep"));
        let tileset = replay.as_deref().map_or(0, |p| {
            let bytes = std::fs::read(p).expect("replay reads");
            broodling_load::game_setup_from_replay_with(
                &bytes,
                broodling_load::LoadOptions::ACCEPT_MALFORMED,
            )
            .expect("replay loads")
            .setup
            .map
            .tileset
        });
        let name = dir.display().to_string();
        let r = compare_independently(&snap, tileset);
        r.print(&format!("{name} (each alone)"));
        unexpected.extend(
            r.mismatches
                .iter()
                .flat_map(|(class, cases)| cases.iter().map(move |c| (class, c)))
                .filter(|(class, case)| !explained(class, case))
                .map(|(_, case)| case.clone()),
        );
        if let Some(replay) = replay {
            let r = compare_in_map_order(&snap, &replay);
            r.print(&format!("{name} (map order)"));
            unexpected.extend(r.mismatches.values().flatten().cloned());
        }
    }
    assert!(
        unexpected.is_empty(),
        "unexplained mismatches:\n{}",
        unexpected.join("\n")
    );
}

/// Mismatches with a known cause outside the containers: the cursor marker is hidden by its
/// creator after creation. A wait or position after an RNG draw cannot be checked alone, since
/// the seed at the sprite's creation is unknown there.
fn explained(class: &str, case: &str) -> bool {
    let marker = format!("sprite id {CURSOR_MARKER} ");
    let hidden = matches!(class, "sprite flags" | "sprite visibility") && case.starts_with(&marker);
    let drew = matches!(class, "iscript wait" | "iscript pos") && case.contains("(drew)");
    hidden || drew
}
