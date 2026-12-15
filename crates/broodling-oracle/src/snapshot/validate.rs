//! The evidence behind the layout's "verified" claims, re-checked on the real captures under
//! `assets/oracle` (built with the `captures` feature only, and failing when a capture it names is
//! absent). Each capture is sampled (every dump with `BROODLING_VALIDATE_ALL` set); every sampled
//! dump must decode, every hard claim must hold, and the value tallies behind the "plausible"
//! claims are printed (`--nocapture`).

use super::unsynced::synced_tile_flags;
use super::{Snapshot, UnitSnap, tag_slot};
use crate::dump::Dump;
use broodling_rules::generated::{orders, units, weapons};
use broodling_rules::special_ability;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const CAPTURES: &[&str] = &[
    "runA",
    "runB",
    "polestar-long/dumps",
    "polestar-f250/dumps",
    "polestar-windows/dumps",
    "anthem-windows/dumps",
    "fs2v2-windows/dumps",
    "anthem-zvp/dumps",
    "dragons-lair-zvp/dumps",
    "fighting-spirit-2v2/dumps",
];

const PYLON: u16 = 0x9c;
const LARVA: u16 = 0x23;
const HATCHERIES: [u16; 3] = [0x83, 0x84, 0x85];

#[derive(Default)]
struct Checks {
    failures: Vec<String>,
    tallies: BTreeMap<&'static str, BTreeMap<String, u64>>,
}

impl Checks {
    fn claim(&mut self, ok: bool, what: impl FnOnce() -> String) {
        if !ok && self.failures.len() < 200 {
            self.failures.push(what());
        }
    }

    fn tally(&mut self, what: &'static str, value: impl ToString) {
        *self
            .tallies
            .entry(what)
            .or_default()
            .entry(value.to_string())
            .or_default() += 1;
    }
}

fn stems(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "csv"))
        .filter(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("state-"))
        })
        .map(|p| p.with_extension(""))
        .collect();
    out.sort();
    out
}

fn special(u: &UnitSnap) -> u32 {
    units::SPECIAL_ABILITY_FLAGS
        .get(usize::from(u.unit_id))
        .copied()
        .unwrap_or(0)
}

/// Check a walked unit list's `prev` links against its order.
fn mirrored(
    c: &mut Checks,
    s: &Snapshot,
    list: &[usize],
    prev: impl Fn(&UnitSnap) -> Option<usize>,
    what: &'static str,
) {
    for (i, &slot) in list.iter().enumerate() {
        let want = i.checked_sub(1).map(|j| list[j]);
        let got = s.unit(slot).and_then(&prev);
        c.claim(got == want, || {
            format!("{what}: unit {slot} prev {got:?}, want {want:?}")
        });
    }
}

fn check_units(c: &mut Checks, s: &Snapshot, label: &str) {
    let live = |slot: Option<usize>| slot.and_then(|x| s.unit(x));
    for u in &s.units {
        let at = || format!("{label} unit {} type {}", u.slot, u.unit_id);
        c.claim(u.order_queue_end == u.order_queue.last().copied(), || {
            format!("{}: queue end {:?}", at(), u.order_queue_end)
        });
        let highlighted = u
            .order_queue
            .iter()
            .filter_map(|&o| s.orders.iter().find(|x| x.slot == o))
            .filter(|o| orders::HIGHLIGHT[usize::from(o.order_id)] != 0xffff)
            .count();
        c.claim(usize::from(u.highlight_order_count) == highlighted, || {
            format!(
                "{}: highlight {} vs {highlighted}",
                at(),
                u.highlight_order_count
            )
        });
        if let Some(a) = live(u.previous_attacker) {
            c.tally(
                "previous attacker is another player's",
                a.player != u.player,
            );
        }
        c.tally("last attacking player", u.last_attacking_player);
        c.claim(
            u.last_attacking_player == 8 || u.last_attacking_player != u.player,
            || format!("{}: attacked by its own player", at()),
        );
        c.claim(u.buttons == u.unit_id || u.buttons >= 228, || {
            format!("{}: buttons {}", at(), u.buttons)
        });
        c.claim(
            u.carried_powerup_flags == 0 || special(u) & special_ability::WORKER != 0,
            || format!("{}: carries {}", at(), u.carried_powerup_flags),
        );
        c.tally("detection status (not all) by invisibility flags", {
            format!("{:#x}", u.flags & 0x300)
        });
        if u.detection_status != u32::MAX {
            c.tally("detection status (not all) by type", u.unit_id);
        }
        c.claim(u.status.cycle < 8, || {
            format!("{}: cycle {}", at(), u.status.cycle)
        });
        for &tag in u.loaded_units.iter().filter(|&&t| t != 0) {
            c.tally("exercised", "loaded unit tag");
            let inside = tag_slot(tag).and_then(|x| s.unit(x));
            c.claim(
                inside.is_some_and(|i| i.use_counter == (tag >> 13) as u8 && i.flags & 0x60 != 0),
                || {
                    format!(
                        "{}: loaded tag {tag:#x} names {:?}",
                        at(),
                        inside.map(|i| i.slot)
                    )
                },
            );
        }
        if let Some(b) = &u.building
            && let Some(addon) = live(b.addon)
        {
            c.tally("exercised", "addon related");
            c.claim(addon.related == Some(u.slot), || {
                format!("{}: addon {} related {:?}", at(), addon.slot, addon.related)
            });
        }
        if u.unit_id == LARVA && u.related.is_some() {
            c.tally("exercised", "larva related");
        }
        if u.unit_id == LARVA {
            c.claim(
                live(u.related).is_none_or(|h| HATCHERIES.contains(&h.unit_id)),
                || format!("{}: larva related {:?}", at(), u.related),
            );
        }
        if let Some(p) = u.pylon
            && let Some(aura) = p.aura.and_then(|a| s.sprite(a))
        {
            c.tally("exercised", "pylon aura");
            c.claim(
                aura.sprite_id == 0x141 && aura.position == u.flingy.position,
                || {
                    format!(
                        "{}: aura sprite {} at {:?}",
                        at(),
                        aura.sprite_id,
                        aura.position
                    )
                },
            );
        }
        if let Some(r) = u.rally {
            c.claim(r.unit.is_none_or(|x| s.unit(x).is_some()), || {
                format!("{}: rally unit {:?} not live", at(), r.unit)
            });
            if r.pos != Default::default() || r.unit.is_some() {
                c.tally("rally set by type", u.unit_id);
            }
        }
        if let Some(m) = u.vulture_mines {
            c.claim(m <= 3, || format!("{}: {m} mines", at()));
            c.tally("vulture mines", m);
        }
        if let Some(w) = u.larva_weights {
            c.tally(
                "larva weight",
                w.iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            );
        }
        if u.kills != 0 {
            c.tally("kills by type", u.unit_id);
        }
        c.tally(
            "pathing flags by air",
            format!("{} air={}", u.pathing_flags, u.flags & 4 != 0),
        );
        c.tally("order flags", u.order_flags);
        c.tally(
            "invisibility effects by type",
            format!("{}:{}", u.unit_id, u.invisibility_effects),
        );
        c.tally("unused/zero fields", {
            let z = [
                u.unused.iter().any(|&v| v != 0),
                u.unk86 != 0,
                u.unk106 != 0,
                u.status.unk125 != 0,
                u.flingy.unk26 != 0,
                u.ai != broodling_core::ai::UnitAi::None,
            ];
            format!("{z:?}")
        });
        if u.building_overlay_state != 0 {
            c.tally(
                "overlay state on a building",
                special(u) & special_ability::BUILDING != 0,
            );
        }
        if u.buttons != u.unit_id {
            c.tally("other button set (buttons, type, completed)", {
                format!("{} {} {}", u.buttons, u.unit_id, u.flags & 1)
            });
        }
        // previous_hp: 1 unless the unit changed type, else at most the old type's hit points.
        let prev = usize::from(u.previous_unit_id);
        if u.previous_unit_id == 0 {
            c.tally("previous hp without a previous type", u.previous_hp);
        } else if let Some(&max) = units::HIT_POINTS.get(prev) {
            let max = (max as u32).div_ceil(256);
            c.tally(
                "previous hp <= old type's hit points (mod 2^16)",
                u32::from(u.previous_hp) <= max || u32::from(u.previous_hp) == max & 0xffff,
            );
        }
        if let Some(r) = live(u.related) {
            c.tally(
                "related (type -> type)",
                format!("{} -> {}", u.unit_id, r.unit_id),
            );
        }
        c.tally("strength (type: air, ground)", {
            format!("{}: {} {}", u.unit_id, u.air_strength, u.ground_strength)
        });
    }
    // The invisible and pylon lists.
    mirrored(
        c,
        s,
        &s.misc.invisible,
        |u| u.invisible_links.0,
        "invisible list",
    );
    let flagged: BTreeSet<usize> = s
        .units
        .iter()
        .filter(|u| u.invisible_links != (None, None))
        .map(|u| u.slot)
        .collect();
    let walked: BTreeSet<usize> = s.misc.invisible.iter().copied().collect();
    c.claim(flagged.is_subset(&walked), || {
        format!("{label}: linked units off the invisible list: {flagged:?} vs {walked:?}")
    });
    mirrored(
        c,
        s,
        &s.misc.pylons,
        |u| u.pylon.and_then(|p| p.prev),
        "pylon list",
    );
    for &slot in &s.misc.pylons {
        c.claim(s.unit(slot).is_some_and(|u| u.unit_id == PYLON), || {
            format!("{label}: non-pylon {slot} on the pylon list")
        });
    }
    let pylons = s.units.iter().filter(|u| u.unit_id == PYLON).count();
    c.tally("pylons off the pylon list", pylons - s.misc.pylons.len());
    // Paths: no two units share one, none is free.
    let free: BTreeSet<usize> = s.paths.free.iter().copied().collect();
    let mut used = BTreeSet::new();
    for u in &s.units {
        if let Some(p) = u.path {
            c.claim(used.insert(p) && !free.contains(&p), || {
                format!("{label}: path {p} shared or free (unit {})", u.slot)
            });
        }
    }
    // Slot 0 is never handed out: the free list starts at 1 at game start.
    c.claim(
        !used.contains(&0) && !free.contains(&0) && free.len() + used.len() == 1023,
        || format!("{label}: {} free and {} used paths", free.len(), used.len()),
    );
}

fn check_objects(c: &mut Checks, s: &Snapshot, label: &str) {
    for b in s.bullets.iter() {
        let at = || format!("{label} bullet {} weapon {}", b.slot, b.weapon_id);
        let remove = weapons::REMOVE_AFTER[usize::from(b.weapon_id)];
        c.claim(b.death_timer <= remove, || {
            format!("{}: death timer {}", at(), b.death_timer)
        });
        c.tally(
            "bullet (weapon, state, death timer, flags, bounces)",
            format!(
                "{} {} {} {} {}",
                b.weapon_id, b.state, b.death_timer, b.flags, b.bounces_remaining
            ),
        );
        if b.previous_bounce_target.is_some() {
            c.tally("previous bounce target by weapon", b.weapon_id);
        }
        c.tally("bullet head (ostate, osig, fow, otimer, cd, unused)", {
            format!(
                "{} {} {} {} {:?} {:?}",
                b.order_state,
                b.order_signal,
                b.order_fow_unit,
                b.order_timer,
                b.cooldowns,
                b.unused
            )
        });
    }
    for sp in &s.sprites {
        c.claim(sp.last_image == sp.images.last().copied(), || {
            format!("{label} sprite {}: last image {:?}", sp.slot, sp.last_image)
        });
        c.tally("sprite local (selection, flash, flags & 0xf)", {
            format!(
                "{} {} {}",
                sp.selection_index,
                sp.local.0.flash_timer,
                sp.flags & 0xf
            )
        });
        if sp.fog {
            c.tally("fog sprites", sp.sprite_id);
        }
    }
    for im in &s.images {
        c.claim(im.has_grp, || format!("{label} image {}: no grp", im.slot));
        if im.drawfunc == 0x11 {
            c.tally("exercised", "warp flash param");
            let (level, timer) = (im.drawfunc_param & 0xff, im.drawfunc_param >> 8);
            c.claim((0x30..=0x3f).contains(&level) && timer <= 2, || {
                format!(
                    "{label} image {}: warp param {:#x}",
                    im.slot, im.drawfunc_param
                )
            });
        }
        if im.drawfunc_param != 0 {
            c.tally("drawfunc param by draw function", im.drawfunc);
        }
        c.tally(
            "image draw/step_frame nonzero",
            im.draw != 0 || im.step_frame != 0,
        );
    }
    for o in &s.orders {
        if let Some(t) = o.target.unit.and_then(|x| s.unit(x)) {
            c.tally(
                "order target pos == unit pos",
                o.target.pos == t.flingy.position,
            );
        }
    }
}

fn check_game(c: &mut Checks, s: &Snapshot, label: &str) {
    let g = &s.game;
    let mut researching = [0u64; 12];
    let mut upgrading = [0u64; 12];
    for u in &s.units {
        if let Some(b) = &u.building {
            let p = usize::from(u.player).min(11);
            if b.tech < 44 {
                researching[p] |= 1 << b.tech;
            }
            if b.upgrade < 61 {
                upgrading[p] |= 1 << b.upgrade;
            }
        }
    }
    if upgrading.iter().chain(&researching).any(|&b| b != 0) {
        c.tally("exercised", "research or upgrade in progress");
    }
    c.claim(g.upgrade_in_progress == upgrading, || {
        format!(
            "{label}: upgrades {:x?} vs buildings {upgrading:x?}",
            g.upgrade_in_progress
        )
    });
    c.claim(g.tech_in_progress == researching, || {
        format!(
            "{label}: techs {:x?} vs buildings {researching:x?}",
            g.tech_in_progress
        )
    });
    c.tally(
        "legacy tech bits set",
        g.tech_in_progress_legacy.iter().flatten().any(|&b| b != 0),
    );
    let kills: u32 = g.unit_kills.iter().flatten().sum();
    let deaths: u32 = g.deaths.iter().flatten().sum();
    c.tally("kills <= deaths", kills <= deaths);
    for t in 0..g.unit_kills.len() {
        let k: u32 = g.unit_kills[t].iter().sum();
        let d: u32 = g.deaths[t].iter().sum();
        if k != d {
            c.tally(
                "type with kills != deaths (type kills deaths)",
                format!("{t} {k} {d}"),
            );
        }
    }
    for p in 0..12 {
        let k: u32 = g.unit_kills.iter().map(|row| row[p]).sum();
        c.tally(
            "scores[4] + scores[11] == player's unit kills",
            g.scores[4][p] + g.scores[11][p] == k,
        );
    }
    c.claim(g.frame_count == s.frame, || {
        format!("{label}: frame count {}", g.frame_count)
    });
    c.claim(g.is_bw == 1, || format!("{label}: is_bw {}", g.is_bw));
    let areas = &s.misc.resource_areas;
    for (i, a) in areas.areas.iter().enumerate() {
        if a.is_start_location != 0 {
            c.claim(g.start_positions.contains(&a.position), || {
                format!("{label}: start area {i} at {:?}", a.position)
            });
        }
        c.claim(a.rest == [0; 32], || {
            format!("{label}: area {i} rest {:?}", a.rest)
        });
    }
    for u in &s.units {
        if let Some(r) = &u.resource {
            c.claim(u32::from(r.resource_area) <= areas.used_count, || {
                format!("{label}: unit {} area {}", u.slot, r.resource_area)
            });
        }
    }
    c.tally(
        "locations all zero",
        g.locations
            .iter()
            .chain(&g.locations_legacy)
            .all(|l| *l == Default::default()),
    );
    if let Some(gl) = &s.globals {
        c.tally(
            "trigger all-units cache == counts",
            s.triggers.all_units_cache == gl.all_by_type,
        );
    }
    c.tally("turn timer accumulator", s.misc.turn_timer_accumulator.0);
    c.tally(
        "is_paused/vision_updated/cursor",
        format!(
            "{} {} {}",
            s.misc.is_paused, s.misc.vision_updated, s.misc.draw_cursor_marker
        ),
    );
    c.claim(s.misc.lurker_row < 32 && s.misc.lurker_fill <= 16, || {
        format!(
            "{label}: lurker row {} fill {}",
            s.misc.lurker_row, s.misc.lurker_fill
        )
    });
    for (i, nodes) in s.triggers.lists.iter().enumerate() {
        c.tally("exercised", "trigger list");
        c.claim(nodes.len() as u32 == s.triggers.list_counts[i], || {
            format!(
                "{label}: trigger list {i} has {} nodes, count {}",
                nodes.len(),
                s.triggers.list_counts[i]
            )
        });
        for n in nodes {
            c.tally(
                "trigger (condition, comparison, unit; first action)",
                format!(
                    "{} {} {}; {}",
                    n.conditions[0].condition,
                    n.conditions[0].comparison,
                    n.conditions[0].unit_id,
                    n.actions[0].action
                ),
            );
        }
    }
    // Receding creep.
    let d = &s.tiles.dcreep;
    let listed: usize = d.lists.iter().map(Vec::len).sum();
    c.claim(
        usize::from(d.free_count) == d.free_walked && listed + d.free_walked == 1024,
        || {
            format!(
                "{label}: dcreep {listed} listed, free {} / {}",
                d.free_count, d.free_walked
            )
        },
    );
    for (n, list) in d.lists.iter().enumerate() {
        c.claim(usize::from(d.sizes[n]) == list.len(), || {
            format!(
                "{label}: dcreep list {n} size {} vs {}",
                d.sizes[n],
                list.len()
            )
        });
        for e in list {
            let tile = usize::from(e.y) * usize::from(s.tiles.width) + usize::from(e.x);
            let flags = s.tiles.flags.get(tile).copied().unwrap_or(0);
            c.claim(
                usize::from(e.neighbors) == n && flags & 0x1000_0000 != 0,
                || format!("{label}: dcreep entry {e:?} on list {n}, flags {flags:#x}"),
            );
        }
    }
    if listed > 0 {
        c.tally("dcreep entries listed", listed);
    }
    let local_flag = s
        .tiles
        .flags
        .iter()
        .filter(|&&f| synced_tile_flags(f) != f)
        .count();
    c.tally("tiles with the local creep flag", local_flag > 0);
}

fn check(c: &mut Checks, dump: &Dump, label: &str) {
    let s = match Snapshot::read(dump) {
        Ok(s) => s,
        Err(e) => {
            c.claim(false, || format!("{label}: {e}"));
            return;
        }
    };
    check_units(c, &s, label);
    check_objects(c, &s, label);
    check_game(c, &s, label);
    c.tally("free units decoded", !s.free_units.is_empty());
    c.claim(s.free_bullets.len() == s.free.bullets, || {
        format!("{label}: free bullets")
    });
}

#[test]
fn real_dumps_bear_out_the_layout() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/oracle");
    let every = std::env::var_os("BROODLING_VALIDATE_ALL").is_some();
    let mut c = Checks::default();
    let mut seen = 0;
    for capture in CAPTURES {
        let stems = stems(&root.join(capture));
        assert!(
            !stems.is_empty(),
            "no state dumps in {}: this test needs the capture",
            root.join(capture).display()
        );
        let step = if every { 1 } else { (stems.len() / 12).max(1) };
        for stem in stems.iter().step_by(step) {
            let label = format!("{capture}/{}", stem.file_name().unwrap().to_string_lossy());
            match Dump::load(stem) {
                Ok(dump) => check(&mut c, &dump, &label),
                Err(e) => c.claim(false, || format!("{label}: {e}")),
            }
            seen += 1;
        }
    }
    for (what, values) in &c.tallies {
        let mut v: Vec<_> = values.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1));
        v.truncate(24);
        eprintln!("{what}: {v:?}");
    }
    assert!(
        c.failures.is_empty(),
        "{seen} dumps:\n{}",
        c.failures.join("\n")
    );
}
