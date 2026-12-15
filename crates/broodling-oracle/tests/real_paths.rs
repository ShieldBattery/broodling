//! The pathfinding spec against the dumps under `assets/oracle` (runA and runB, a TvP
//! replay on Pole Star, init and frames 96 to 104): the path pool's layout and free list, the
//! stale bytes freeing leaves, every live path recomputed from its record and the map, and each
//! unit's clearance-rect cache. Built with the `captures` feature only; fails when a run's dumps
//! or replay are not on disk. Run with `--nocapture` for the per-claim counts and every mismatch.

#[path = "real_paths/units.rs"]
mod units;

use broodling_core::geom::Point;
use broodling_core::path::make::trim;
use broodling_core::path::record::{POOL_SIZE, PathRecord};
use broodling_core::path::step::{clearance_rect, type_fits};
use broodling_core::path::waypoints::Mover;
use broodling_core::path::{Extents, PathPool, RegionSearch, Searcher, Units};
use broodling_core::terrain::Terrain;
use broodling_oracle::Dump;
use broodling_oracle::dump::Arch;
use broodling_oracle::pool::Pool;
use broodling_oracle::snapshot::Snapshot;
use broodling_oracle::terrain::MapInput;
use broodling_oracle::witness::load_state_dumps;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use units::{DumpUnits, extents_of};

// The unit offsets below are the 32-bit client's, found independently of the oracle's layout, so
// runA and runB (32-bit captures) are all this test reads.

/// Unit +0x100 (32-bit): the path pointer, the only unit offset that holds a pointer into
/// `path_array` (64-bit +0x188).
const UNIT_PATH: u32 = 0x100;
/// Unit +0x108: the clearance rect, four i16 (64-bit +0x194).
const UNIT_CLEARANCE: u32 = 0x108;
const UNIT_SIZE: u32 = 0x150;
const RECORD: u32 = 0x80;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Pass/fail counts per claim, with the failures' texts.
#[derive(Default)]
struct Tally {
    claims: BTreeMap<String, (usize, Vec<String>)>,
}

impl Tally {
    fn check(&mut self, claim: &str, ok: bool, what: impl FnOnce() -> String) {
        let e = self.claims.entry(claim.to_string()).or_default();
        if ok {
            e.0 += 1;
        } else {
            e.1.push(what());
        }
    }

    fn report(&self) -> Vec<String> {
        let mut fails = Vec::new();
        for (name, (pass, fail)) in &self.claims {
            println!("{name}: {pass} pass, {} fail", fail.len());
            for f in fail {
                println!("    {f}");
            }
            if !fail.is_empty() && !name.starts_with("info:") {
                fails.push(format!("{name}: {} failed", fail.len()));
            }
        }
        fails
    }
}

/// The 1024 records of a dump's `path_array` and the free-list head.
fn records(dump: &Dump) -> (Box<[PathRecord; POOL_SIZE]>, u64, Option<usize>) {
    let r = dump.only("path_array").expect("path_array range");
    assert_eq!(
        r.len(),
        POOL_SIZE as u32 * RECORD,
        "path_array is 1024 records of 0x80"
    );
    let bytes = dump.read(r, 0, r.len()).unwrap();
    let mut out = Box::new([PathRecord::ZERO; POOL_SIZE]);
    for (i, rec) in out.iter_mut().enumerate() {
        let b: &[u8; 0x80] = bytes[i * 0x80..(i + 1) * 0x80].try_into().unwrap();
        *rec = PathRecord::from_bytes(b);
    }
    let head = dump.word_of("first_free_path").unwrap();
    let slot = (head != 0).then(|| ((head - r.start()) / u64::from(RECORD)) as usize);
    (out, r.start(), slot)
}

fn link(r: &PathRecord) -> u32 {
    u32::from(r.source.x as u16) | u32::from(r.source.y as u16) << 16
}

fn own(r: &PathRecord) -> u32 {
    u32::from(r.next.x as u16) | u32::from(r.next.y as u16) << 16
}

#[test]
fn paths_witness_over_checked_in_dumps() {
    let replay = repo().join("testdata/games/TvP-1v1-Pole_Star_1.1-1775940490.rep");
    let mut tally = Tally::default();
    let mut ran = 0;
    for run in ["runA", "runB"] {
        let dir = repo().join("assets/oracle").join(run);
        assert!(dir.is_dir(), "{}: the dumps are not on disk", dir.display());
        assert!(
            replay.exists(),
            "{}: the replay is not on disk",
            replay.display()
        );
        let map = MapInput::from_replay(&replay).expect("map loads");
        let terrain = Terrain::build(&map.tiles()).expect("terrain builds");
        let loaded = load_state_dumps(&dir).expect("dumps load");
        assert!(loaded.failed.is_empty(), "{:?}", loaded.failed);
        let mut prev: Option<PoolState> = None;
        for l in &loaded.loaded {
            assert_eq!(l.dump.arch(), Arch::X86, "{run}: a 32-bit capture");
            ran += 1;
            let now = witness_dump(run, &l.label, &l.dump, &terrain, &mut tally);
            // Dumps sort by frame then step; only those at most a frame apart are compared.
            if let Some(p) = prev.as_ref().filter(|p| now.frame - p.frame <= 1) {
                across(&format!("{run}/{}", l.label), p, &now, &mut tally);
            }
            prev = Some(now);
        }
    }
    println!("{ran} dumps");
    let fails = tally.report();
    assert!(fails.is_empty(), "claims failed:\n{}", fails.join("\n"));
}

/// A dump's pool: the records and which unit owns each.
struct PoolState {
    frame: u32,
    recs: Box<[PathRecord; POOL_SIZE]>,
    owner: BTreeMap<usize, usize>,
}

/// Spec 1.2's staleness between two consecutive dumps: a record freed in between keeps bytes 8
/// on, and one allocated in between keeps the dodge unit, saved speed and slide direction.
fn across(at: &str, a: &PoolState, b: &PoolState, t: &mut Tally) {
    for slot in 1..POOL_SIZE {
        let (was, is) = (a.owner.contains_key(&slot), b.owner.contains_key(&slot));
        let (ra, rb) = (a.recs[slot].to_bytes(), b.recs[slot].to_bytes());
        if was && !is {
            t.check(
                "1.2 freeing rewrites only the first 8 bytes",
                ra[8..] == rb[8..],
                || format!("{at}: record {slot}"),
            );
        }
        if !was && is {
            let (x, y) = (&a.recs[slot], &b.recs[slot]);
            t.check(
                "1.2 allocation keeps the dodge unit, saved speed and slide direction",
                (x.dodge_unit, x.saved_speed, x.slide_direction)
                    == (y.dodge_unit, y.saved_speed, y.slide_direction),
                || format!("{at}: record {slot}: {x:?} -> {y:?}"),
            );
        }
        if !was && !is {
            t.check(
                "info: records free in both dumps are unchanged",
                ra == rb,
                || format!("{at}: record {slot}"),
            );
        }
    }
}

fn witness_dump(
    run: &str,
    label: &str,
    dump: &Dump,
    terrain: &Terrain,
    t: &mut Tally,
) -> PoolState {
    let at = format!("{run}/{label}");
    let (recs, base, head) = records(dump);
    let snap = Snapshot::read(dump).expect("snapshot");
    let units = Pool::locate(dump, "units", UNIT_SIZE).expect("units pool");

    // Spec 1.2: the pool at game start, read from `initialize_path_pool`.
    if label.contains("init") {
        let fresh = PathPool::new();
        t.check(
            "1.2 init pool equals initialize_path_pool",
            *fresh.records() == *recs,
            || at.clone(),
        );
        t.check("1.2 init head is record 1", head == Some(1), || {
            format!("{at}: head {head:?}")
        });
    }

    // Owners: every unit's path pointer.
    let mut owner: BTreeMap<usize, usize> = BTreeMap::new();
    for u in &snap.units {
        let rec = units.record(u.slot).unwrap();
        let p = rec.word(UNIT_PATH);
        if p == 0 {
            continue;
        }
        let size = u64::from(RECORD);
        let ok = p >= base && p < base + POOL_SIZE as u64 * size && (p - base).is_multiple_of(size);
        t.check("1.2 a unit's path pointer is a record", ok, || {
            format!("{at}: unit {} pointer {p:#x}", u.slot)
        });
        if ok {
            let slot = ((p - base) / size) as usize;
            let dup = owner.insert(slot, u.slot);
            t.check("1.2 no record has two owners", dup.is_none(), || {
                format!("{at}: record {slot}")
            });
        }
    }

    // The free list: links are next index + 1 (0 at the tail), +4 is the own index + 1, and it
    // holds exactly the records no unit owns, record 0 excepted.
    let mut free = Vec::new();
    let mut cur = head;
    while let Some(s) = cur {
        if free.len() > POOL_SIZE {
            break;
        }
        free.push(s);
        let l = link(&recs[s]);
        cur = (l != 0).then(|| l as usize - 1);
    }
    let own_ok = free.iter().all(|&s| own(&recs[s]) == s as u32 + 1);
    t.check(
        "1.2 a free record's +4 is its own index + 1",
        own_ok,
        || at.clone(),
    );
    let mut covered: Vec<usize> = free.iter().copied().chain(owner.keys().copied()).collect();
    covered.sort_unstable();
    t.check(
        "1.2 free list and owned records partition records 1..1023",
        covered == (1..POOL_SIZE).collect::<Vec<_>>(),
        || format!("{at}: {} free, {} owned", free.len(), owner.len()),
    );
    t.check(
        "1.2 record 0 is never handed out",
        own(&recs[0]) == 1 && link(&recs[0]) == 2,
        || format!("{at}: record 0 {:?}", recs[0]),
    );
    let w = i32::from(terrain.width()) * 32;
    let h = i32::from(terrain.height()) * 32;
    let regions = terrain.regions();
    let mut region_search = RegionSearch::new(regions.regions().len());
    let mut searcher = Searcher::new(terrain);
    for (&slot, &unit) in &owner {
        let r = recs[slot];
        let u = snap.unit(unit).unwrap();
        let tag = format!("{at} unit {unit} record {slot}");
        let on_map = |p: Point| {
            i32::from(p.x) >= 0 && i32::from(p.x) < w && i32::from(p.y) >= 0 && i32::from(p.y) < h
        };
        t.check(
            "1.2 source and destination are on the map",
            on_map(r.source) && on_map(r.destination),
            || format!("{tag}: {:?} -> {:?}", r.source, r.destination),
        );
        let wc = usize::from(r.waypoint_count);
        let rc = usize::from(r.region_count);
        t.check(
            "1.2 waypoint cursor below the count",
            r.waypoint_cursor < r.waypoint_count,
            || format!("{tag}: {}/{}", r.waypoint_cursor, r.waypoint_count),
        );
        t.check(
            "1.3 counts fit the trim",
            trim(wc, rc) == (wc, rc) && wc >= 1 && rc >= 1,
            || format!("{tag}: w {wc} r {rc}"),
        );
        t.check(
            "1.3 next waypoint is the waypoint at the cursor and the unit's",
            r.next == r.waypoint(usize::from(r.waypoint_cursor))
                && r.next.x == u.flingy.next_waypoint.x
                && r.next.y == u.flingy.next_waypoint.y,
            || {
                format!(
                    "{tag}: next {:?}, unit {:?}",
                    r.next, u.flingy.next_waypoint
                )
            },
        );
        let src_region = regions.region_at(r.source.x as u16, r.source.y as u16);
        let cur = usize::try_from(r.region_cursor).unwrap_or(0);
        t.check(
            "1.5 the region at the cursor is the source's",
            r.region(cur) == src_region,
            || {
                format!(
                    "{tag}: regions {:?} cursor {} source region {src_region}",
                    (0..rc).map(|i| r.region(i)).collect::<Vec<_>>(),
                    r.region_cursor
                )
            },
        );
        t.check(
            "1.3 start frame is not in the future",
            r.start_frame <= snap.frame,
            || format!("{tag}: {} > {}", r.start_frame, snap.frame),
        );
        let pos = Point::new(u.flingy.position.x, u.flingy.position.y);
        let pts: Vec<Point> = std::iter::once(r.source)
            .chain((0..wc).map(|i| r.waypoint(i)))
            .collect();
        let near = |a: i16, lo: i16, hi: i16| a >= lo - 32 && a <= hi + 32;
        let (minx, maxx) = (
            pts.iter().map(|p| p.x).min().unwrap(),
            pts.iter().map(|p| p.x).max().unwrap(),
        );
        let (miny, maxy) = (
            pts.iter().map(|p| p.y).min().unwrap(),
            pts.iter().map(|p| p.y).max().unwrap(),
        );
        t.check(
            "1.2 the unit is near its path",
            near(pos.x, minx, maxx) && near(pos.y, miny, maxy),
            || format!("{tag}: unit at {pos:?}, path {pts:?}"),
        );

        // The region route, a pure function of (source, destination).
        let route = region_search.search(regions, r.source, r.destination);
        let recorded: Vec<u16> = (0..rc).map(|i| r.region(i)).collect();
        match route {
            Some(route) => {
                let ours = &route.as_slice()[..rc.min(route.as_slice().len())];
                t.check(
                    "1.4 region route recomputed from source and destination",
                    ours == recorded.as_slice() && route.total == r.total_regions,
                    || {
                        format!(
                            "{tag}: ours {:?} (total {}), game {recorded:?} (total {})",
                            route.as_slice(),
                            route.total,
                            r.total_regions
                        )
                    },
                );
            }
            None => t.check(
                "1.4 region route recomputed from source and destination",
                false,
                || format!("{tag}: no route"),
            ),
        }

        // The waypoints, against the units in this dump.
        let target_unit = u.flingy.move_target.unit;
        let move_target = Point::new(u.flingy.move_target.pos.x, u.flingy.move_target.pos.y);
        let mut du = DumpUnits::new(&snap, unit);
        let mover = Mover {
            extents: extents_of(u.unit_id),
            move_target_unit: target_unit.map(broodling_core::list::Slot::new),
        };
        // The point searched toward is not in the dump. A unit moving to a unit (a worker to its
        // mineral) searches toward that unit's position; the search ends on the unit's grown box
        // border, and 1.3 step 5 then makes that border point the move target (1.7.3). So when the
        // move target is the path's destination and lies on that border, the search target was
        // the unit's position.
        let target = match target_unit {
            Some(tu) if move_target == r.destination => {
                let b = du.finder_box(broodling_core::list::Slot::new(tu));
                let e = mover.extents;
                let (l, tp) = (
                    b.left - i32::from(e.right) - 1,
                    b.top - i32::from(e.bottom) - 1,
                );
                let (rt, bt) = (
                    b.right + i32::from(e.left) + 1,
                    b.bottom + i32::from(e.top) + 1,
                );
                let (x, y) = (i32::from(move_target.x), i32::from(move_target.y));
                let on_border = ((x == l || x == rt) && (tp..=bt).contains(&y))
                    || ((y == tp || y == bt) && (l..=rt).contains(&x));
                let p = snap.unit(tu).unwrap().flingy.position;
                if on_border {
                    Point::new(p.x, p.y)
                } else {
                    r.destination
                }
            }
            _ => r.destination,
        };
        let s = searcher.calculate(terrain, &mut du, &mover, r.source, target);
        let Some(s) = s else {
            t.check("1.5 waypoints recomputed from the record", false, || {
                format!("{tag}: search failed")
            });
            continue;
        };
        let (tw, tr) = trim(s.waypoint_count, usize::from(s.route.count));
        let ours: Vec<Point> = s.waypoints()[..tw].to_vec();
        let game: Vec<Point> = (0..wc).map(|i| r.waypoint(i)).collect();
        let same = ours == game && tr == rc && s.endpoint == r.destination;
        let class = if same {
            String::new()
        } else if move_target != r.destination {
            "the move target is not the destination (an older target)".into()
        } else {
            "unexplained".into()
        };
        t.check("1.5 waypoints recomputed from the record", same, || {
            format!(
                "{tag} [{class}]: ours {ours:?} end {:?}, game {game:?} end {:?}",
                s.endpoint, r.destination
            )
        });
    }

    // Spec 1.8.3: each ground unit's clearance rect is what the game computes at some point p
    // with the rect's p ± 128 sides (the sides no edge moved).
    for u in &snap.units {
        let rec = units.record(u.slot).unwrap();
        let c = [0, 2, 4, 6].map(|o| rec.i16(UNIT_CLEARANCE + o));
        if c == [0; 4] {
            continue;
        }
        let e: Extents = extents_of(u.unit_id);
        let xs = [c[0] + 128, c[2] - 128];
        let ys = [c[1] + 128, c[3] - 128];
        let mut found = None;
        'outer: for &x in &xs {
            for &y in &ys {
                let p = Point::new(x, y);
                let r = clearance_rect(terrain.contours(), e, p);
                if [r.left, r.top, r.right, r.bottom] == c {
                    found = Some(p);
                    break 'outer;
                }
            }
        }
        if found.is_none() {
            // A rect shrunk on both sides of an axis: search every point inside it.
            'brute: for y in c[1]..=c[3] {
                for x in c[0]..=c[2] {
                    let p = Point::new(x, y);
                    if !type_fits(terrain, e, p) {
                        continue;
                    }
                    let r = clearance_rect(terrain.contours(), e, p);
                    if [r.left, r.top, r.right, r.bottom] == c {
                        found = Some(p);
                        break 'brute;
                    }
                }
            }
        }
        t.check(
            "1.8.3 a unit's clearance rect is a recomputation at some point",
            found.is_some(),
            || {
                format!(
                    "{at} unit {} type {} at {:?}: rect {c:?}",
                    u.slot, u.unit_id, u.flingy.position
                )
            },
        );
        let shrunk = c[2] - c[0] != 256 || c[3] - c[1] != 256;
        if shrunk {
            t.check(
                "info: clearance rects shrunk by an edge",
                found.is_some(),
                String::new,
            );
        }
    }
    PoolState {
        frame: snap.frame,
        recs,
        owner,
    }
}
