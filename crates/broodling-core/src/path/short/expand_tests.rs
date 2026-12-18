use super::*;

fn ws() -> Workspace {
    Workspace::new(Extents::new(8, 8, 8, 8))
}

fn insert_raw(w: &mut Workspace, s: usize, pos: i16, from: i16, to: i16) {
    let flags = 0x3du8;
    let e = Edge {
        pos: (i32::from(pos) + w.o[s]) as i16,
        from: (i32::from(from) + w.o[usize::from(flags & 3)]) as i16,
        to: (i32::from(to) + w.o[usize::from((flags >> 2) & 3)]) as i16,
        flags,
    };
    w.insert_shifted(s, e, from, to);
}

fn shifted(w: &Workspace, s: usize, pos: i16, from: i16, to: i16) -> Edge {
    let flags = 0x3du8;
    Edge {
        pos: (i32::from(pos) + w.o[s]) as i16,
        from: (i32::from(from) + w.o[usize::from(flags & 3)]) as i16,
        to: (i32::from(to) + w.o[usize::from((flags >> 2) & 3)]) as i16,
        flags,
    }
}

#[test]
fn insert_merges_overlapping_and_touching_ranges() {
    let mut w = ws();
    insert_raw(&mut w, 0, 10, 0, 20);
    w.cursor[0] = 0;
    // Inner offsets: from - 8, to + 8. [30, 40] -> [22, 48] touches [-8, 28]: merged.
    insert_raw(&mut w, 0, 10, 30, 40);
    assert_eq!(w.side(0), &[shifted(&w, 0, 10, 0, 40)]);
    insert_raw(&mut w, 0, 10, 100, 110);
    // The cursor sits at the last insertion, so a smaller pos lands right there, out of
    // order: the game's rule scans only from the cursor.
    insert_raw(&mut w, 0, 5, 0, 1);
    assert_eq!(
        w.side(0),
        &[
            shifted(&w, 0, 10, 0, 40),
            shifted(&w, 0, 5, 0, 1),
            shifted(&w, 0, 10, 100, 110),
        ]
    );
}

#[test]
fn insert_from_the_cursor_can_leave_overlaps_unmerged() {
    let mut w = ws();
    insert_raw(&mut w, 0, 10, 0, 10);
    insert_raw(&mut w, 0, 10, 200, 210);
    // Cursor at the second edge: an overlapping range of the first is inserted, not merged.
    insert_raw(&mut w, 0, 10, 5, 15);
    assert_eq!(
        w.side(0),
        &[
            shifted(&w, 0, 10, 0, 10),
            shifted(&w, 0, 10, 5, 15),
            shifted(&w, 0, 10, 200, 210),
        ]
    );
    let mut w = ws();
    insert_raw(&mut w, 0, 10, 0, 10);
    insert_raw(&mut w, 0, 10, 200, 210);
    w.cursor[0] = 0;
    insert_raw(&mut w, 0, 10, 5, 15);
    assert_eq!(
        w.side(0),
        &[shifted(&w, 0, 10, 0, 15), shifted(&w, 0, 10, 200, 210)]
    );
}

#[test]
fn insert_past_the_buffer_is_reported() {
    let mut w = ws();
    for i in 0..EDGE_CAP as i16 {
        insert_raw(&mut w, 1, i, 0, 1);
    }
    assert!(!w.overflow);
    insert_raw(&mut w, 1, 500, 0, 1);
    assert!(w.overflow);
}

#[test]
fn a_full_side_refusing_a_unit_edge_leaves_the_insert_state() {
    // A unit edge past the tail of a full side is refused as `insert_shifted` refuses it: the
    // overflow is set and the cursor is left at the buffer start, where the unit pass put it.
    use crate::finder::{FinderBox, Rect};
    use crate::geom::Point;
    use crate::path::{Axis, legal::BlockerState};
    struct One;
    impl Units for One {
        fn finder_len(&self, _: Axis) -> usize {
            0
        }
        fn finder_entry(&self, _: Axis, _: usize) -> (Slot, i32, bool) {
            unreachable!()
        }
        fn finder_across(&self, _: Axis, _: usize) -> [i32; 2] {
            unreachable!()
        }
        fn copy_unit_edges(
            &self,
            _: [i32; 4],
            _: (i32, i32),
            _: [i32; 4],
            _: impl FnMut(Slot) -> bool,
            mut emit: impl FnMut(usize, i16, i16, i16),
        ) -> bool {
            emit(0, 1000, 0, 10);
            true
        }
        fn finder_box(&self, _: Slot) -> FinderBox {
            unreachable!()
        }
        fn collision_rect(&self, _: Slot) -> FinderBox {
            unreachable!()
        }
        fn blocks_pathing(&self, _: Slot) -> bool {
            unreachable!()
        }
        fn collision_candidate(&mut self, _: Point) -> Option<Slot> {
            unreachable!()
        }
        fn is_beacon(&self, _: Slot) -> bool {
            unreachable!()
        }
        fn area_blockers(&mut self, _: Rect, _: &mut dyn FnMut(Slot, FinderBox, Extents)) {
            unreachable!()
        }
        fn pathing_overlaps(&mut self, _: Rect, _: &mut dyn FnMut(Slot, FinderBox)) {
            unreachable!()
        }
        fn blocker_state(&self, _: Slot) -> BlockerState {
            unreachable!()
        }
    }
    let mut w = ws();
    for (k, e) in w.edges[0].iter_mut().enumerate() {
        *e = Edge {
            pos: k as i16,
            from: 0,
            to: 7,
            flags: 0x30,
        };
    }
    w.counts[0] = EDGE_CAP;
    w.cursor[0] = EDGE_CAP - 1;
    let before = w.edges[0];
    w.copy_units(&One, &mut BlockCache::new());
    assert!(w.overflow);
    assert_eq!((w.counts[0], w.cursor[0]), (EDGE_CAP, 0));
    assert_eq!(w.edges[0], before);
}

#[test]
fn candidates_dedupe_and_goals_take_every_direction() {
    let mut w = ws();
    w.target = (50, 50);
    w.add(10, 10, 0x0f);
    w.add(10, 10, 0x3c);
    w.add(0, 0, 0x01); // The node's point.
    w.add(50, 50, 0x01);
    assert_eq!(w.ncand, 2);
    assert_eq!(w.cands[0].dirs, 0x0c);
    assert_eq!((w.cands[1].dirs, w.cands[1].goal), (0xff, true));
    assert_eq!(w.goal_mask, 1 << 1);
    w.target_box = Some([100, 100, 120, 130]);
    w.add(100, 115, 0x01);
    w.add(110, 115, 0x01);
    assert!(w.cands[2].goal && !w.cands[3].goal);
}

#[test]
fn find_walks_from_the_point_toward_the_limit() {
    let mut w = ws();
    // Side 1 (right): inner pos = pos - 8.
    for p in [40, 60, 80] {
        insert_raw(&mut w, 1, p, 0, 100);
    }
    assert_eq!(w.find(1, 0, 10, 10, 100), Some(0));
    assert_eq!(w.find(1, 40, 10, 10, 100), Some(1));
    assert_eq!(w.find(1, 40, 10, 10, 51), None);
    // Range miss: inner range of 0x3d edges on side 1 is from - right .. to + left.
    assert_eq!(w.find(1, 0, 200, 300, 100), None);
    // Side 0 (top): inner pos = pos + 8, walks down from v.
    for p in [10, 30] {
        insert_raw(&mut w, 0, p, 0, 100);
    }
    assert_eq!(w.find(0, 50, 5, 5, 0), Some(1));
    assert_eq!(w.find(0, 30, 5, 5, 0), Some(0));
    assert_eq!(w.find(0, 30, 5, 5, 19), None);
}

#[test]
fn obstacle_endpoint_outside_shrunken_area_still_recognizes_goal() {
    // Regression: when obstacle edges shrink `area`, a quadrant expansion can emit an edge
    // endpoint outside `area` that lands on `target_box`. `goal_near` must remain enabled on
    // non-empty expansions so that candidate is still marked as a goal.
    let terrain = crate::path::testmap::open(16, 16);
    let units = crate::path::testmap::TestUnits::at(&[
        (
            crate::geom::Point::new(123, 360),
            Extents::new(11, 16, 11, 16),
        ),
        (
            crate::geom::Point::new(150, 330),
            Extents::new(30, 10, 30, 10),
        ),
    ]);
    let mut w = Workspace::new(Extents::new(8, 8, 8, 8));
    let mut cache = super::BlockCache::new();
    w.target = (107, 388);
    w.target_box = Some([79, 360, 134, 415]);
    w.expand(
        terrain.contours(),
        crate::path::MapSize::of(&terrain),
        &units,
        &mut cache,
        166,
        360,
        0xff,
    )
    .expect("expand succeeds");
    // Every emitted candidate on `target_box` border must have `goal == true`.
    for c in &w.cands[..w.ncand] {
        let on_box = w.target_box.is_some_and(|[l, t, r, b]| {
            l <= c.x
                && c.x <= r
                && t <= c.y
                && c.y <= b
                && (c.x == l || c.x == r || c.y == t || c.y == b)
        });
        assert_eq!(c.goal, on_box || (c.x, c.y) == w.target);
    }
}

#[test]
fn coinciding_cardinals_merge_into_one_candidate() {
    // The right blocker's left column is the mover's right column and the left blocker leaves a
    // one-pixel gap, so the east and west cardinals fall on one point (`minx == maxx == x - 1`);
    // transposed, the north and south ones do. `add` keeps one candidate per non-goal point.
    use crate::geom::Point;
    let terrain = crate::path::testmap::open(32, 32);
    for transpose in [false, true] {
        let at = |x, y| {
            if transpose {
                Point::new(y, x)
            } else {
                Point::new(x, y)
            }
        };
        let units = crate::path::testmap::TestUnits::at(&[
            (at(538, 488), Extents::new(23, 23, 23, 23)),
            (at(475, 500), Extents::new(8, 8, 7, 7)),
        ]);
        let mut w = Workspace::new(Extents::new(16, 16, 15, 15));
        let mut cache = super::BlockCache::new();
        w.target = (229, 521);
        w.expand(
            terrain.contours(),
            crate::path::MapSize::of(&terrain),
            &units,
            &mut cache,
            500,
            500,
            0xff,
        )
        .expect("expand succeeds");
        let [minx, miny, maxx, maxy] = w.area;
        let pinched = if transpose {
            (miny, maxy)
        } else {
            (minx, maxx)
        };
        assert_eq!(pinched, (499, 499));
        let cands = &w.cands[..w.ncand];
        for (k, c) in cands.iter().enumerate() {
            assert!(
                c.goal || !cands[..k].iter().any(|p| (p.x, p.y) == (c.x, c.y)),
                "candidate {k} repeats a point: {cands:?}"
            );
        }
    }
}
