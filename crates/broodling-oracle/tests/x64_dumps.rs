//! The 64-bit captures under `assets/oracle/x64` against the 32-bit captures of the same replays:
//! each 64-bit dump is decoded with [`X64`] and its snapshot compared, field by field, with the
//! 32-bit dump of the same frame and step, both directly and through the engine (the 64-bit
//! snapshot imported, then compared with the 32-bit one as a replay run compares). Pointer values
//! are not state and are never compared. The one difference between the builds these captures
//! show is checked exactly, then set aside ([`build_differences`]). Built with the `captures`
//! feature only; fails when no 64-bit capture with a 32-bit twin is on disk.
//!
//! [`X64`]: broodling_oracle::snapshot::layout::X64

mod common;

use broodling_core::Game;
use broodling_oracle::compare::compare_all;
use broodling_oracle::dump::Arch;
use broodling_oracle::import::state_image;
use broodling_oracle::pool::Pool;
use broodling_oracle::snapshot::layout::Layout;
use broodling_oracle::terrain::GameTerrain;
use broodling_oracle::{Dump, Snapshot};
use std::fmt::Debug;
use std::path::{Path, PathBuf};

/// Where the two builds really differ, checked exactly, then set aside so the rest compares:
/// in `aud-22-f18440` from frame 18443, computer player 3's available gas, which the 32-bit
/// client lowers by 360 for an empty build slot and the 64-bit client does not. The difference
/// must be there at every such dump, in that one value and by exactly 360; everything else,
/// including that value at any other dump, is left to the comparison. Returns how many values
/// were set aside.
fn build_differences(name: &str, s32: &Snapshot, s64: &mut Snapshot) -> usize {
    if name != "aud-22-f18440" || s32.frame < 18443 {
        return 0;
    }
    let (Some(a), Some(b)) = (&s32.ai.state, &mut s64.ai.state) else {
        panic!(
            "aud-22-f18440 f{}: no AI state to hold the gas difference",
            s32.frame
        );
    };
    let (x, y) = (&a.players[3], &mut b.players[3]);
    assert_eq!(
        y.gas_available,
        x.gas_available.wrapping_add(360),
        "aud-22-f18440 f{}: player 3's available gas, 64-bit against 32-bit",
        s32.frame
    );
    y.gas_available = x.gas_available;
    1
}

fn oracle() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/oracle")
}

/// Each 64-bit capture with its 32-bit twin of the same name: `(name, x64 dumps, x86 dumps)`. The
/// 64-bit captures are those under `assets/oracle/x64` and their twins those under
/// `assets/oracle`, unless `BROODLING_X64_CAPTURES` and `BROODLING_X86_TWINS` name other folders
/// (new captures checked before they join the enrolled ones).
fn pairs() -> Vec<(String, PathBuf, PathBuf)> {
    let root = std::env::var_os("BROODLING_X64_CAPTURES")
        .map_or_else(|| oracle().join("x64"), PathBuf::from);
    let twins = std::env::var_os("BROODLING_X86_TWINS").map_or_else(oracle, PathBuf::from);
    let mut out: Vec<_> = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let wide = e.path().join("dumps");
            let narrow = twins.join(&name).join("dumps");
            (wide.is_dir() && narrow.is_dir()).then_some((name, wide, narrow))
        })
        .collect();
    out.sort();
    assert!(
        !out.is_empty(),
        "no 64-bit capture in {} with a 32-bit twin in {}",
        root.display(),
        twins.display()
    );
    out
}

/// The state dumps of a folder, by file stem.
fn stems(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.strip_suffix(".csv")
                .filter(|s| s.starts_with("state-"))
                .map(str::to_string)
        })
        .collect();
    out.sort();
    out
}

/// `v` printed, cut to 400 characters.
fn show(v: &impl Debug) -> String {
    let s = format!("{v:?}");
    s.chars().take(400).collect()
}

/// Every element of `a` and `b` that differs.
fn diff_vec<T: PartialEq + Debug>(what: &str, a: &[T], b: &[T], out: &mut Vec<String>) {
    if a.len() != b.len() {
        out.push(format!("{what}: {} entries vs {}", a.len(), b.len()));
    }
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if x != y {
            out.push(format!(
                "{what}[{i}]:\n  x86 {}\n  x64 {}",
                show(x),
                show(y)
            ));
        }
    }
}

fn diff<T: PartialEq + Debug>(what: &str, a: &T, b: &T, out: &mut Vec<String>) {
    if a != b {
        out.push(format!("{what}:\n  x86 {}\n  x64 {}", show(a), show(b)));
    }
}

/// The differences between two snapshots of the same state, by part.
fn differences(a: &Snapshot, b: &Snapshot) -> Vec<String> {
    let mut out = Vec::new();
    diff("frame", &a.frame, &b.frame, &mut out);
    diff("rng", &a.rng_words, &b.rng_words, &mut out);
    diff("unit_count", &a.unit_count, &b.unit_count, &mut out);
    diff(
        "unit_capacity",
        &a.unit_capacity,
        &b.unit_capacity,
        &mut out,
    );
    diff("unit_limit", &a.unit_limit, &b.unit_limit, &mut out);
    diff(
        "timers",
        &(
            a.order_timer_reset,
            a.secondary_order_timer_reset,
            a.vision_update_counter,
        ),
        &(
            b.order_timer_reset,
            b.secondary_order_timer_reset,
            b.vision_update_counter,
        ),
        &mut out,
    );
    diff(
        "counts",
        &(a.allocated_order_count, a.active_bullet_count, a.map_tiles),
        &(b.allocated_order_count, b.active_bullet_count, b.map_tiles),
        &mut out,
    );
    diff("unit_lists", &a.unit_lists, &b.unit_lists, &mut out);
    diff("finder", &a.finder, &b.finder, &mut out);
    diff_vec("units", &a.units, &b.units, &mut out);
    diff_vec("sprite_lines", &a.sprite_lines, &b.sprite_lines, &mut out);
    diff_vec("sprites", &a.sprites, &b.sprites, &mut out);
    diff_vec("images", &a.images, &b.images, &mut out);
    diff_vec("lone_sprites", &a.lone_sprites, &b.lone_sprites, &mut out);
    diff_vec("fow_sprites", &a.fow_sprites, &b.fow_sprites, &mut out);
    diff_vec("bullets", &a.bullets, &b.bullets, &mut out);
    diff_vec("orders", &a.orders, &b.orders, &mut out);
    diff("free", &a.free, &b.free, &mut out);
    diff_vec(
        "bullet_free_list",
        &a.bullet_free_list,
        &b.bullet_free_list,
        &mut out,
    );
    diff("globals", &a.globals, &b.globals, &mut out);
    diff_vec("free_units", &a.free_units, &b.free_units, &mut out);
    diff_vec("free_bullets", &a.free_bullets, &b.free_bullets, &mut out);
    // A free main image's draw parameter is a pointer for a remap image.
    let main = |s: &Snapshot| -> Vec<_> {
        s.free_main_images
            .iter()
            .map(|f| {
                (
                    f.slot,
                    f.position,
                    f.drawfunc,
                    (f.drawfunc != 9).then_some(f.drawfunc_param),
                )
            })
            .collect()
    };
    diff_vec("free_main_images", &main(a), &main(b), &mut out);
    diff("paths", &a.paths, &b.paths, &mut out);
    diff("tiles", &a.tiles, &b.tiles, &mut out);
    diff("game", &a.game, &b.game, &mut out);
    diff("triggers", &a.triggers, &b.triggers, &mut out);
    diff("misc", &a.misc, &b.misc, &mut out);
    diff("ai.scripts", &a.ai.scripts, &b.ai.scripts, &mut out);
    diff("ai.state", &a.ai.state, &b.ai.state, &mut out);
    out
}

#[test]
fn sixty_four_bit_dumps_equal_the_32_bit_dumps_of_the_same_frame() {
    let pairs = pairs();
    let mut unexpected = Vec::new();
    for (name, wide, narrow) in pairs {
        // The setup from the 64-bit capture's own replay and playback mode (its twin's replay).
        let dir = wide.parent().expect("a capture folder").to_path_buf();
        let cap = common::Capture {
            name: name.clone(),
            replay: std::fs::read_dir(&dir)
                .expect("capture folder")
                .filter_map(Result::ok)
                .map(|f| f.path())
                .find(|p| p.extension().is_some_and(|x| x == "rep"))
                .expect("the capture's replay"),
            mode: broodling_oracle::captures::PlaybackMode::of(&dir),
            speed: broodling_oracle::captures::speed_of(&dir),
            dumps: wide.clone(),
        };
        let (mut setup, _) = cap.load();
        setup.client = broodling_core::ruleset::ClientBuild::Bits64;
        let terrain = common::terrain(&setup);
        let (mut compared, mut set_aside) = (0, 0);
        for stem in stems(&wide) {
            let narrow_stem = narrow.join(&stem);
            if !narrow_stem.with_extension("csv").exists() {
                continue;
            }
            let d64 = Dump::load(&wide.join(&stem)).expect("64-bit dump loads");
            let d32 = Dump::load(&narrow_stem).expect("32-bit dump loads");
            assert_eq!((d64.arch(), d32.arch()), (Arch::X64, Arch::X86));
            // Every pool's header agrees with its storage at the layout's record sizes.
            let l = Layout::of(Arch::X64);
            for (pool, size) in [
                ("units", l.unit_size),
                ("sprites", l.sprite_size),
                ("images", l.image_size),
                ("orders", l.order_size),
                ("bullets", l.bullet_size),
                ("lone_sprites", l.lone_size),
                ("fow_sprites", l.lone_size),
            ] {
                Pool::locate(&d64, pool, size).unwrap_or_else(|e| panic!("{stem}: {pool}: {e}"));
            }
            let mut s64 = Snapshot::read(&d64).unwrap_or_else(|e| panic!("{name}/{stem} x64: {e}"));
            let s32 = Snapshot::read(&d32).unwrap_or_else(|e| panic!("{name}/{stem} x86: {e}"));
            compared += 1;
            set_aside += build_differences(&name, &s32, &mut s64);
            for d in differences(&s32, &s64) {
                println!("{name}/{stem}: {d}");
                unexpected.push(format!("{name}/{stem}: {}", d.lines().next().unwrap_or("")));
            }
            // Through the engine: the 64-bit state imported, compared with the 32-bit dump.
            let mut game = match state_image(&s64)
                .map_err(|e| format!("{e:?}"))
                .and_then(|i| {
                    Game::import(&setup, Some(terrain.clone()), &i).map_err(|e| format!("{e:?}"))
                }) {
                Ok(g) => g,
                Err(e) => {
                    println!("{name}/{stem}: the 64-bit snapshot does not import: {e}");
                    unexpected.push(format!("{name}/{stem}: import"));
                    continue;
                }
            };
            // A 64-bit dump records no viewer mask: the 32-bit dump's is the same game's.
            if let Some(v) = s32.local_visions {
                game.local_visions = v;
            }
            for (class, diffs) in compare_all(&game, &s32).by_class() {
                let d = diffs[0];
                println!(
                    "{name}/{stem}: engine {class} ({}): {}: x86 {}, x64 {}",
                    diffs.len(),
                    d.object,
                    d.expected,
                    d.actual
                );
                unexpected.push(format!("{name}/{stem}: engine {class}"));
            }
        }
        println!("{name}: {compared} dump pairs compared, {set_aside} build differences set aside");
        // The region graph of the static dumps, decoded with each width's pathing layout.
        let init = "state-f000000-s000000-b0-init";
        let terrain_of = |dir: &Path| {
            let state = Dump::load(&dir.join(init)).ok()?;
            let stat = Dump::load(&dir.join("static-f000000-s000000-b0-init")).ok()?;
            let (w, h) = Snapshot::read(&state).ok()?.map_tiles;
            let t = GameTerrain::decode(&state, &stat, w.into(), h.into()).expect("decodes");
            Some(format!("{t:?}"))
        };
        match (terrain_of(&narrow), terrain_of(&wide)) {
            (Some(a), Some(b)) => {
                println!("{name}: the region graphs compared");
                if a != b {
                    unexpected.push(format!("{name}: the region graphs differ"));
                }
            }
            _ => println!("{name}: no static dump pair"),
        }
        assert!(
            compared > 0,
            "{name}: no dump of the same frame in both captures"
        );
    }
    assert!(
        unexpected.is_empty(),
        "{} differences:\n{}",
        unexpected.len(),
        unexpected.join("\n")
    );
}
