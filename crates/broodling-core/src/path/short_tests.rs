use super::*;
use crate::path::testmap::{self, TestUnits};

const SCV: Extents = Extents::new(11, 11, 11, 11);

fn query(start: (i16, i16), target: (i16, i16)) -> ShortQuery {
    ShortQuery {
        start: Point::new(start.0, start.1),
        target: Point::new(target.0, target.1),
        target_region: NO_REGION,
        endpoint: Point::new(target.0, target.1),
        extents: SCV,
        target_unit: None,
    }
}

fn run(t: &Terrain, u: &TestUnits, q: &ShortQuery) -> Result<ShortPath, ShortError> {
    ShortSearch::new(t.regions().regions().len()).search(t, u, q)
}

/// Every waypoint's box is clear of terrain and of every unit's box grown by the mover.
fn assert_clear(t: &Terrain, u: &TestUnits, p: &ShortPath) {
    for w in p.as_slice() {
        assert!(
            t.contours().box_is_clear(w.x, w.y, SCV.as_array()),
            "{w:?} in terrain"
        );
        for b in &u.boxes {
            let (x, y) = (i32::from(w.x), i32::from(w.y));
            let inside = x > b.left - 12 && x < b.right + 12 && y > b.top - 12 && y < b.bottom + 12;
            assert!(!inside, "{w:?} inside unit {b:?}");
        }
    }
}

#[test]
fn a_target_in_the_first_area_is_one_waypoint() {
    let t = testmap::open(12, 10);
    let p = run(&t, &TestUnits::default(), &query((100, 100), (140, 130))).unwrap();
    assert_eq!(p.as_slice(), &[Point::new(140, 130)]);
    assert!(p.reached && !p.stuck);
}

#[test]
fn open_ground_reaches_a_far_target() {
    let t = testmap::open(16, 12);
    let p = run(&t, &TestUnits::default(), &query((40, 40), (400, 300))).unwrap();
    assert_eq!(*p.as_slice().last().unwrap(), Point::new(400, 300));
    assert!(p.reached);
    assert_clear(&t, &TestUnits::default(), &p);
}

#[test]
fn walls_are_walked_around() {
    let t = testmap::map(&[
        "................",
        "................",
        "................",
        "....#######.....",
        "....#######.....",
        "................",
        "................",
        "................",
        "................",
        "################",
    ]);
    let u = TestUnits::default();
    let p = run(&t, &u, &query((240, 40), (240, 220))).unwrap();
    assert_eq!(*p.as_slice().last().unwrap(), Point::new(240, 220));
    assert!(p.count > 1);
    assert_clear(&t, &u, &p);
}

#[test]
fn units_are_obstacles() {
    let t = testmap::open(16, 12);
    let u = TestUnits::at(&[(Point::new(200, 150), Extents::new(40, 40, 40, 40))]);
    let p = run(&t, &u, &query((100, 150), (300, 150))).unwrap();
    assert!(p.reached);
    assert!(p.count > 1, "{:?}", p.as_slice());
    assert_clear(&t, &u, &p);
    // The same search without the unit goes straight.
    let none = run(&t, &TestUnits::default(), &query((100, 150), (300, 150))).unwrap();
    assert_ne!(none, p);
}

#[test]
fn a_passive_unit_is_ignored() {
    let t = testmap::open(16, 12);
    let mut u = TestUnits::at(&[(Point::new(200, 150), Extents::new(40, 40, 40, 40))]);
    u.passive.push(Slot::new(0));
    let p = run(&t, &u, &query((100, 150), (300, 150))).unwrap();
    let none = run(&t, &TestUnits::default(), &query((100, 150), (300, 150))).unwrap();
    assert_eq!(p, none);
}

#[test]
fn a_target_unit_box_border_is_a_goal() {
    let t = testmap::open(16, 12);
    let mut u = TestUnits::at(&[(Point::new(200, 150), Extents::new(16, 16, 16, 16))]);
    u.passive.push(Slot::new(0));
    let b = u.boxes[0];
    let grown = [b.left - 12, b.top - 12, b.right + 12, b.bottom + 12];
    let mut q = query((100, 150), (200, 150));
    q.target_unit = Some((Slot::new(0), grown));
    let p = run(&t, &u, &q).unwrap();
    let last = *p.as_slice().last().unwrap();
    assert!(p.reached);
    let (x, y) = (i32::from(last.x), i32::from(last.y));
    assert!(
        x == grown[0] || x == grown[2] || y == grown[1] || y == grown[3],
        "{last:?}"
    );
}

#[test]
fn an_enclosed_target_falls_back_stuck() {
    let t = testmap::map(&[
        "................",
        "................",
        "........###.....",
        "........#.#.....",
        "........###.....",
        "................",
        "................",
        "################",
    ]);
    let u = TestUnits::default();
    let p = run(&t, &u, &query((60, 60), (304, 112))).unwrap();
    assert!(p.reached && p.stuck);
    assert_clear(&t, &u, &p);
    assert_ne!(*p.as_slice().last().unwrap(), Point::new(304, 112));
}

#[test]
fn the_root_alone_fails() {
    // The mover's box fills a tile-sized pocket exactly and the target is elsewhere.
    let t = testmap::map(&["#####...", "#.#.....", "#####...", "########"]);
    let u = TestUnits::default();
    let mut q = query((48, 48), (200, 40));
    q.extents = Extents::new(16, 16, 15, 15);
    let r = run(&t, &u, &q);
    assert_eq!(r, Err(ShortError::NoWaypoint));
}

#[test]
fn edge_buffer_overflow_is_reported() {
    let t = testmap::open(16, 12);
    let mut pts = Vec::new();
    for gx in 0..33 {
        for gy in 0..33 {
            pts.push((
                Point::new(130 + gx * 4, 90 + gy * 4),
                Extents::new(0, 0, 0, 0),
            ));
        }
    }
    let u = TestUnits::at(&pts);
    let mut q = query((150, 150), (400, 150));
    q.extents = Extents::new(0, 0, 0, 0);
    assert_eq!(run(&t, &u, &q), Err(ShortError::WouldOverflow));
}

#[test]
fn search_scratch_is_reusable() {
    let t = testmap::open(16, 12);
    let u = TestUnits::at(&[(Point::new(200, 150), Extents::new(40, 40, 40, 40))]);
    let mut s = ShortSearch::new(t.regions().regions().len());
    let q = query((100, 150), (300, 150));
    let a = s.search(&t, &u, &q).unwrap();
    let mut q2 = q;
    q2.target_region = t.regions().region_at(300, 150);
    let _ = s.search(&t, &u, &q2).unwrap();
    assert_eq!(s.search(&t, &u, &q).unwrap(), a);
    assert!(s.marks.iter().all(|&m| m == 0));
}

#[test]
fn unit_edges_on_one_line_merge_whatever_the_finder_order() {
    // Three boxes with the same right edge, in an order where a per-side cursor would leave the
    // first two unmerged: the game scans every unit edge from the buffer start (three mineral
    // fields in a row; oracle test `real_paths`).
    let t = testmap::open(16, 12);
    let e = Extents::new(32, 16, 31, 15);
    let u = TestUnits::at(&[
        (Point::new(96, 272), e),
        (Point::new(96, 368), e),
        (Point::new(96, 304), e),
    ]);
    let mut ws = expand::Workspace::new(Extents::new(11, 11, 11, 11));
    ws.target = (0, 0);
    let mut cache = BlockCache::new();
    cache.clear();
    ws.expand(
        t.contours(),
        MapSize::of(&t),
        &u,
        &mut cache,
        156,
        323,
        0xff,
    )
    .unwrap();
    let side3: Vec<(i16, i16, i16)> = ws
        .side(3)
        .iter()
        .map(|e| {
            (
                (i32::from(e.pos) - ws.o[3]) as i16,
                (i32::from(e.from) - ws.o[usize::from(e.flags & 3)]) as i16,
                (i32::from(e.to) - ws.o[usize::from((e.flags >> 2) & 3)]) as i16,
            )
        })
        .collect();
    assert!(side3.contains(&(127, 256, 319)), "{side3:?}");
    assert!(side3.contains(&(127, 352, 383)), "{side3:?}");
}

#[test]
fn coinciding_cardinals_take_one_node() {
    // The east and west cardinals of the first expansion fall on one point; the search must
    // treat them as one candidate with both masks.
    let t = testmap::open(32, 32);
    let u = TestUnits::at(&[
        (Point::new(538, 488), Extents::new(23, 23, 23, 23)),
        (Point::new(475, 500), Extents::new(8, 8, 7, 7)),
    ]);
    let mut q = query((500, 500), (229, 521));
    q.extents = Extents::new(16, 16, 15, 15);
    let p = run(&t, &u, &q).unwrap();
    let want = [
        (499, 476),
        (451, 476),
        (387, 476),
        (323, 476),
        (259, 476),
        (229, 521),
    ];
    assert_eq!(p.as_slice(), want.map(|(x, y)| Point::new(x, y)));
    assert!(p.reached && !p.stuck);
}

#[test]
fn a_candidate_off_the_map_is_reported() {
    // A unit edge merged into the first touching edge stretches it past later ones, so a quadrant
    // emits an endpoint at the map's right border, outside the shrunk area; the goal candidate
    // does not let the search skip the map check.
    let t = testmap::open(16, 16);
    let u = TestUnits::at(&[
        (Point::new(334, 270), Extents::new(34, 10, 34, 10)),
        (Point::new(395, 270), Extents::new(5, 10, 5, 10)),
        (Point::new(443, 240), Extents::new(60, 40, 60, 40)),
    ]);
    let mut q = query((400, 300), (420, 330));
    q.extents = Extents::new(8, 9, 8, 10);
    assert_eq!(run(&t, &u, &q), Err(ShortError::WouldOverflow));
}
