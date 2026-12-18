//! Checks the snapshot decoder against real dumps: every decoded field that the layout calls
//! verified is checked here against the rules tables, against other fields or against list
//! structure. Built with the `captures` feature only. Runs over `BROODLING_DUMP_DIR` when set
//! (saying in a notice that it checks nothing when it is not), compares runA with runB in
//! `assets/oracle`, and decodes a dump of `polestar-long`; a missing capture fails.

use broodling_core::setup::player_kind;
use broodling_oracle::pool::Pool;
use broodling_oracle::snapshot::layout::{Layout, X86};
use broodling_oracle::snapshot::{Snapshot, UnitSnap};
use broodling_oracle::witness::load_state_dumps;
use broodling_oracle::{Dump, DumpError};
use broodling_rules::generated::{flingy, sprites, units};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

type Problems = Vec<String>;

/// Writes `text` straight to standard error: the test harness captures `println!` and
/// `eprintln!` of a passing test, and a notice must show in a plain `cargo test`.
fn notice(text: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "{text}");
}

/// Index a rules column with a raw id, `None` past its end.
fn col<T: Copy>(column: &[T], id: impl Into<usize>) -> Option<T> {
    column.get(id.into()).copied()
}

/// Whether the game can give a unit's sprite this player. Usually a sprite has its unit's
/// player, with two exceptions. A unit given to a player past the eight playing ones may keep
/// its old owner's sprite (`death.md` 1.8 step 7): above all one that became neutral (player
/// 11), such as an add-on its building left or a defeated player's unit. A rescued unit keeps
/// the rescuable player's sprite (`map-settings.md`, the rescue).
fn sprite_player_fits(unit_player: u8, sprite_player: u8, player_types: &[u8]) -> bool {
    unit_player == sprite_player
        || unit_player >= 8
        || player_types.get(usize::from(sprite_player)) == Some(&player_kind::RESCUE_PASSIVE)
}

fn check_units(s: &Snapshot, out: &mut Problems) {
    let (w, h) = (i32::from(s.map_tiles.0) * 32, i32::from(s.map_tiles.1) * 32);
    for u in &s.units {
        let f = &u.flingy;
        let at = format!("unit {} (type {})", u.slot, u.unit_id);
        let (x, y) = (i32::from(f.position.x), i32::from(f.position.y));
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            out.push(format!("{at} at {x},{y} is off the map"));
        }
        if (f.exact_position.0 >> 8, f.exact_position.1 >> 8) != (x, y) {
            out.push(format!(
                "{at}: exact position {:?} is not position",
                f.exact_position
            ));
        }
        // A live unit can have counter 0: the counter is 5 bits and a slot's 32nd unit wraps it
        // (`UnitSnap::held_a_unit`). Its record still shows it was initialized.
        // A Barracks with only Marines (id 0) queued has an all-zero queue.
        if !u.held_a_unit() && u.unit_id != 111 {
            out.push(format!(
                "{at}: in use, but its record was never initialized"
            ));
        }
        let Some(sprite) = u.sprite.and_then(|sl| s.sprite(sl)) else {
            out.push(format!("{at}: no sprite"));
            continue;
        };
        if sprite.position != f.position {
            out.push(format!(
                "{at}: sprite {} at {}",
                sprite.slot, sprite.position
            ));
        }
        if !sprite_player_fits(u.player, sprite.player, &s.game.starting_player_types) {
            out.push(format!(
                "{at}: sprite {} player {}",
                sprite.slot, sprite.player
            ));
        }
        // Map doodad units (205 and 206) have sprite elevation 1 though units.dat says 4; only
        // ordinary units are held to the table.
        let elevation = if u.unit_id < 200 {
            col(&units::ELEVATION_LEVEL, u.unit_id).map(u32::from)
        } else {
            Some(u32::from(sprite.elevation))
        };
        let expect = [
            (
                "flingy",
                col(&units::FLINGY, u.unit_id).map(u32::from),
                u32::from(f.flingy_id),
            ),
            ("top speed", col(&flingy::SPEED, f.flingy_id), f.top_speed),
            (
                "acceleration",
                col(&flingy::ACCELERATION, f.flingy_id).map(u32::from),
                u32::from(f.acceleration),
            ),
            (
                "turn rate",
                col(&flingy::TURN_RADIUS, f.flingy_id).map(u32::from),
                u32::from(f.turn_rate),
            ),
            (
                "movement type",
                col(&flingy::MOVEMENT_CONTROL, f.flingy_id).map(u32::from),
                u32::from(f.movement_type),
            ),
            (
                "sprite id",
                col(&flingy::SPRITE, f.flingy_id).map(u32::from),
                u32::from(sprite.sprite_id),
            ),
            ("elevation", elevation, u32::from(sprite.elevation)),
        ];
        for (what, want, got) in expect {
            if want != Some(got) {
                out.push(format!("{at}: {what} {got}, rules say {want:?}"));
            }
        }
        let main_id = sprite
            .main_image
            .and_then(|i| s.image(i))
            .map(|i| i.image_id);
        if main_id != col(&sprites::IMAGE, sprite.sprite_id) {
            out.push(format!("{at}: main image id {main_id:?}"));
        }
        if let Some(wk) = u.worker
            && let Some(m) = wk.current_harvest_target.and_then(|m| s.unit(m))
            && (m.flingy.position != wk.harvest_target_pos || m.resource.is_none())
        {
            out.push(format!(
                "{at}: harvest target {} is not the resource at its position",
                m.slot
            ));
        }
        // Repulse chunks are 48-pixel squares; only air units have them.
        if u.repulse != (0, 0) && u.repulse_chunk != ((x / 48) as u8, (y / 48) as u8) {
            out.push(format!(
                "{at}: repulse chunk {:?} at {x},{y}",
                u.repulse_chunk
            ));
        }
    }
}

/// Stats fixed at creation, true of every unit in a freshly initialized game.
fn check_init_units(s: &Snapshot, out: &mut Problems) {
    for u in &s.units {
        let at = format!("unit {} (type {})", u.slot, u.unit_id);
        let hp = col(&units::HIT_POINTS, u.unit_id);
        let shields = col(&units::SHIELD_AMOUNT, u.unit_id).map(|v| i32::from(v) * 256);
        let build_time = col(&units::BUILD_TIME, u.unit_id).map_or(1, |t| i32::from(t.max(1)));
        // OpenBW `hp_construction_rate`, computed even for units placed complete; the field is
        // a u16, so a resource's 100000-point rate wraps.
        let gain = hp.map(|hp| ((hp - hp / 10 + build_time - 1) / build_time).max(1) as u16);
        if hp != Some(u.hp) || shields != Some(u.shields) || u.energy != 50 * 256 {
            out.push(format!(
                "{at}: hp {} shields {} energy {}",
                u.hp, u.shields, u.energy
            ));
        }
        if gain != Some(u.build_gain.0) {
            out.push(format!(
                "{at}: build hp gain {} not {gain:?}",
                u.build_gain.0
            ));
        }
        let f = &u.flingy;
        let idle = Some(f.position);
        if [
            Some(f.move_target.pos),
            Some(f.next_waypoint),
            Some(f.final_waypoint),
        ] != [idle; 3]
            || f.current_speed != 0
            || u.flags & 1 == 0
        {
            out.push(format!("{at}: not idle and complete"));
        }
        let hallucination = u.flags & 0x4000_0000 != 0;
        if hallucination != (u.secondary_order == 149) || hallucination != (u.death_timer == 1350) {
            out.push(format!(
                "{at}: hallucination flag, order and timer disagree"
            ));
        }
    }
    // Each player with units has one main building and four workers; neutral resources are full.
    let mut by_player: BTreeMap<u8, Vec<&UnitSnap>> = BTreeMap::new();
    for u in &s.units {
        by_player.entry(u.player).or_default().push(u);
    }
    for (&player, list) in &by_player {
        let count = |ids: &[u16]| list.iter().filter(|u| ids.contains(&u.unit_id)).count();
        if player < 8 && (count(&[106, 131, 154]) != 1 || count(&[7, 41, 64]) != 4) {
            out.push(format!(
                "player {player} does not start with a main and 4 workers"
            ));
        }
    }
    let resources: Vec<_> = s
        .units
        .iter()
        .filter_map(|u| u.resource.map(|r| (u, r)))
        .collect();
    if resources.is_empty() {
        out.push("no resources".into());
    }
    for (u, r) in resources {
        // OpenBW `set_unit_resources`: a mineral field's animation follows its amount.
        let anim = match r.amount {
            _ if !(176..=178).contains(&u.unit_id) => 0,
            0..250 => 13,
            250..500 => 14,
            500..750 => 15,
            _ => 20,
        };
        let anim_ok = r.iscript_anim == anim;
        if u.player != 11
            || r.amount == 0
            || !anim_ok
            || u.building.is_none_or(|b| (b.tech, b.upgrade) != (44, 61))
        {
            out.push(format!("resource unit {}: {r:?} {:?}", u.slot, u.building));
        }
    }
}

fn check_sprites(s: &Snapshot, dump: &Dump, out: &mut Problems) -> Result<(), DumpError> {
    let l = Layout::of(dump.arch());
    let sprites = Pool::locate(dump, "sprites", l.sprite_size)?;
    let images = Pool::locate(dump, "images", l.image_size)?;
    let ends = dump.only("sprite_hlines_end")?;
    let mut on_lines = BTreeSet::new();
    for line in &s.sprite_lines {
        let end = sprites.slot_of(
            dump.word_at(ends, u32::from(line.row) * l.word)?,
            "line end",
        )?;
        if end != line.sprites.last().copied() {
            out.push(format!("line {} ends at {end:?}", line.row));
        }
        for &sl in &line.sprites {
            on_lines.insert(sl);
            let y = s.sprite(sl).map_or(-1, |sp| i32::from(sp.position.y));
            if y.div_euclid(32) != i32::from(line.row) {
                out.push(format!("sprite {sl} at y {y} is on line {}", line.row));
            }
        }
    }
    if on_lines.len() + s.free.sprites != sprites.capacity() || on_lines.len() != s.sprites.len() {
        out.push(format!(
            "{} sprites on lines, {} free",
            on_lines.len(),
            s.free.sprites
        ));
    }
    let mut header_of = BTreeMap::new();
    for sp in &s.sprites {
        let last = images.slot_of(sprites.record(sp.slot)?.word(l.sprite_last_image), "last")?;
        if usize::from(sp.index) != sp.slot
            || last != sp.images.last().copied()
            || !sp.main_image.is_some_and(|m| sp.images.contains(&m))
        {
            out.push(format!(
                "sprite {}: index, last image or main image wrong",
                sp.slot
            ));
        }
        let mut prev = None;
        for &i in &sp.images {
            let image = s.image(i).expect("listed images are in the snapshot");
            let back = images.link(i, l.image_prev, "prev")?;
            if image.parent != Some(sp.slot)
                || back != prev
                || image.frame != image.frameset + u16::from(image.direction)
            {
                out.push(format!("image {i}: parent, prev link or frame wrong"));
            }
            prev = Some(i);
            // An image's script is fixed by its images.dat entry, so equal ids share a header.
            if *header_of
                .entry(image.image_id)
                .or_insert(image.iscript.header)
                != image.iscript.header
            {
                out.push(format!(
                    "image {i}: iscript header differs from another image {}",
                    image.image_id
                ));
            }
        }
    }
    if s.images.len() + s.free.images != images.capacity() {
        out.push(format!("{} images, {} free", s.images.len(), s.free.images));
    }
    Ok(())
}

fn check_rest(s: &Snapshot, dump: &Dump, out: &mut Problems) -> Result<(), DumpError> {
    let l = Layout::of(dump.arch());
    let units = Pool::locate(dump, "units", l.unit_size)?;
    let orders = Pool::locate(dump, "orders", l.order_size)?;
    let queued: usize = s.units.iter().map(|u| u.order_queue.len()).sum();
    if queued != s.orders.len()
        || s.orders.len() != s.allocated_order_count as usize
        || s.orders.len() + s.free.orders != orders.capacity()
    {
        out.push(format!(
            "{queued} queued, {} allocated, {} free",
            s.allocated_order_count, s.free.orders
        ));
    }
    for u in &s.units {
        let end = orders.slot_of(units.record(u.slot)?.word(l.order_queue_end), "queue end")?;
        if end != u.order_queue.last().copied() {
            out.push(format!("unit {}: queue ends at {end:?}", u.slot));
        }
    }
    if s.bullets.len() != s.active_bullet_count as usize || s.bullets.len() + s.free.bullets != 400
    {
        out.push(format!(
            "{} bullets, {} free",
            s.bullets.len(),
            s.free.bullets
        ));
    }
    for b in &s.bullets {
        let parent = b.parent.and_then(|p| s.unit(p));
        if parent.is_none_or(|p| p.player != b.player)
            || s.sprite(b.sprite.unwrap_or(usize::MAX))
                .is_none_or(|sp| sp.position != b.flingy.position)
        {
            out.push(format!("bullet {}: parent or sprite wrong", b.slot));
        }
    }
    if s.lone_sprites.len() + s.free.lone_sprites != 1000
        || s.fow_sprites.len() + s.free.fow_sprites != 1000
    {
        out.push("lone or fog sprite counts do not add up".into());
    }
    // Position search entries are `(slot + 1, coordinate)`, sorted by coordinate. brooddump's
    // `unit_position_search_y` range holds the x entries (indices 0 and 1) and `_x` the y ones.
    let xs = Pool::locate(dump, "unit_position_search_y", 8)?;
    let ys = Pool::locate(dump, "unit_position_search_x", 8)?;
    for u in &s.units {
        let Some(ps) = u.position_search else {
            if u.flags & 1 != 0 {
                out.push(format!(
                    "unit {}: complete but not in the position search",
                    u.slot
                ));
            }
            continue;
        };
        let entry = |pool: &Pool<'_>, i: u32| pool.record(i as usize).map(|r| (r.u32(0), r.i32(4)));
        let (l, r, t, b) = (
            entry(&xs, ps[0])?,
            entry(&xs, ps[1])?,
            entry(&ys, ps[2])?,
            entry(&ys, ps[3])?,
        );
        let id = u.slot as u32 + 1;
        let (x, y) = (
            i32::from(u.flingy.position.x),
            i32::from(u.flingy.position.y),
        );
        if [l.0, r.0, t.0, b.0] != [id; 4] || !(l.1 <= x && x <= r.1 && t.1 <= y && y <= b.1) {
            out.push(format!(
                "unit {}: position search entries {l:?} {r:?} {t:?} {b:?}",
                u.slot
            ));
        }
    }
    Ok(())
}

fn check(label: &str, dump: &Dump) -> Problems {
    let mut out = Problems::new();
    let s = match Snapshot::read(dump) {
        Ok(s) => s,
        Err(e) => return vec![format!("{label}: {e}")],
    };
    check_units(&s, &mut out);
    if dump.meta().boundary == "init" {
        check_init_units(&s, &mut out);
    }
    if let Err(e) = check_sprites(&s, dump, &mut out).and_then(|()| check_rest(&s, dump, &mut out))
    {
        out.push(e.to_string());
    }
    out.into_iter().map(|p| format!("{label}: {p}")).collect()
}

#[test]
fn a_units_sprite_player_may_differ_only_where_the_game_makes_it_differ() {
    // Players 0 and 1 are human, player 2 is rescuable.
    let mut types = [0u8; 12];
    types[0] = player_kind::HUMAN;
    types[1] = player_kind::HUMAN;
    types[2] = player_kind::RESCUE_PASSIVE;
    // A unit with its own player's sprite.
    assert!(sprite_player_fits(0, 0, &types));
    // A neutral unit that was player 1's (a left add-on, a defeated player's unit) keeps
    // player 1's sprite.
    assert!(sprite_player_fits(11, 1, &types));
    // So does a unit a trigger gave to another player past the eight playing ones.
    assert!(sprite_player_fits(9, 1, &types));
    // A unit player 0 rescued keeps the rescuable player's sprite.
    assert!(sprite_player_fits(0, 2, &types));
    // Any other difference is a misread.
    assert!(!sprite_player_fits(0, 1, &types));
}

#[test]
fn snapshots_of_real_dumps_are_consistent() {
    let Some(dir) = std::env::var_os("BROODLING_DUMP_DIR") else {
        notice(
            "snapshots_of_real_dumps_are_consistent: BROODLING_DUMP_DIR is not set, so nothing \
             checked",
        );
        return;
    };
    let loaded = load_state_dumps(&PathBuf::from(dir)).expect("dump directory is readable");
    assert!(!loaded.loaded.is_empty(), "no state dumps");
    let problems: Problems = loaded
        .loaded
        .iter()
        .flat_map(|l| check(&l.label, &l.dump))
        .collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The two runs' process keys differ, so their stored sprite positions differ; decoded, every
/// object must come out the same.
#[test]
fn two_runs_of_one_replay_decode_identically() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/oracle");
    let (a, b) = (root.join("runA"), root.join("runB"));
    for dir in [&a, &b] {
        assert!(
            dir.is_dir(),
            "{}: the capture is not on disk",
            dir.display()
        );
    }
    let a = load_state_dumps(&a).expect("runA");
    let b = load_state_dumps(&b).expect("runB");
    assert!(!a.loaded.is_empty());
    for da in &a.loaded {
        let db = b
            .loaded
            .iter()
            .find(|d| d.label == da.label)
            .expect("same dumps in both runs");
        assert_ne!(da.dump.meta_value("fs_30"), None);
        let (sa, sb) = (
            Snapshot::read(&da.dump).unwrap(),
            Snapshot::read(&db.dump).unwrap(),
        );
        assert!(
            sa == sb,
            "{} decodes differently in runA and runB",
            da.label
        );
    }
}

/// The bin offset of the unit pool in a dump's csv: ranges are stored back to back in csv order.
fn unit_pool_offset(csv: &str) -> Option<usize> {
    let mut offset = 0usize;
    let mut rows = false;
    for line in csv.lines() {
        if line == "name,start,len" {
            rows = true;
            continue;
        }
        if !rows {
            continue;
        }
        let mut f = line.rsplitn(3, ',');
        let len = usize::from_str_radix(f.next()?, 16).ok()?;
        let _start = f.next()?;
        if f.next()? == "units" && len > 0x10000 {
            return Some(offset);
        }
        offset += len;
    }
    None
}

/// A slot whose use counter wrapped: the counter is 5 bits, so a slot's 32nd unit stores 0
/// (`UnitSnap::held_a_unit`). This takes a real dump and writes 0 over the counter of one freed
/// slot and one live unit, as a 32nd unit would leave them: both still decode as used, the freed
/// one with its stale fields.
#[test]
fn a_wrapped_use_counter_still_decodes_as_a_used_slot() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/oracle/polestar-long/dumps");
    let stem = std::fs::read_dir(&dir)
        .ok()
        .and_then(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("state-") && n.ends_with("-objects.csv"))
                .max()
        })
        .unwrap_or_else(|| panic!("{}: the capture's dumps are not on disk", dir.display()));
    let stem = dir.join(stem.trim_end_matches(".csv"));
    let csv = std::fs::read_to_string(stem.with_extension("csv")).expect("csv");
    let bin = std::fs::read(stem.with_extension("bin")).expect("bin");
    let before = Snapshot::read(&Dump::parse(&csv, bin.clone()).expect("dump")).expect("decodes");
    let freed = before
        .free_units
        .iter()
        .find(|u| u.use_counter != 0)
        .expect("a freed slot that has held a unit")
        .clone();
    let live = before
        .units
        .iter()
        .find(|u| u.use_counter != 0 && u.build_queue != [0; 5])
        .expect("a live unit")
        .clone();
    let pool = unit_pool_offset(&csv).expect("the unit pool");
    let mut wrapped = bin;
    for slot in [freed.slot, live.slot] {
        wrapped[pool + slot * X86.unit_size as usize + X86.unit_use_counter as usize] = 0;
    }
    let after = Snapshot::read(&Dump::parse(&csv, wrapped).expect("dump")).expect("decodes");
    let f = after
        .free_units
        .iter()
        .find(|u| u.slot == freed.slot)
        .expect("the wrapped freed slot is decoded");
    assert_eq!(
        UnitSnap {
            use_counter: freed.use_counter,
            ..f.clone()
        },
        freed
    );
    let l = after
        .units
        .iter()
        .find(|u| u.slot == live.slot)
        .expect("the wrapped live unit is decoded");
    assert!(l.use_counter == 0 && l.held_a_unit());
}
