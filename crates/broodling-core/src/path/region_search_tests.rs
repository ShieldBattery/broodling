use super::*;
use crate::path::testmap;
use proptest::prelude::*;

fn route(t: &crate::terrain::Terrain, a: (i16, i16), b: (i16, i16)) -> Option<RegionRoute> {
    let r = t.regions();
    RegionSearch::new(r.regions().len()).search(r, Point::new(a.0, a.1), Point::new(b.0, b.1))
}

/// Each region of the route borders the next.
fn assert_connected(t: &crate::terrain::Terrain, rt: &RegionRoute) {
    let r = t.regions();
    for w in rt.as_slice().windows(2) {
        assert!(
            r.neighbors(w[0]).contains(&w[1]),
            "{} -> {} not neighbors in {:?}",
            w[0],
            w[1],
            rt.as_slice()
        );
    }
}

#[test]
fn same_region_skips_the_search() {
    let t = testmap::open(8, 8);
    let rt = route(&t, (40, 40), (50, 40)).unwrap();
    assert_eq!(rt.as_slice().len(), 1);
    assert_eq!((rt.total, rt.cursor, rt.incomplete), (1, -1, false));
}

#[test]
fn open_ground_routes_start_to_end() {
    let t = testmap::open(48, 40);
    let r = t.regions();
    let (a, b) = ((20, 20), (1500, 1100));
    let rt = route(&t, a, b).unwrap();
    assert_eq!(rt.as_slice()[0], r.region_at(20, 20));
    assert_eq!(*rt.as_slice().last().unwrap(), r.region_at(1500, 1100));
    assert_eq!(u16::from(rt.total), rt.count);
    assert!(!rt.incomplete);
    assert_connected(&t, &rt);
}

#[test]
fn unreachable_goal_retries_forward_to_the_substitute() {
    // A wall splits the map; the end is on the far side.
    let mut rows = vec![".................#..............".to_string(); 20];
    rows.push("################################".into());
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let t = testmap::map(&rows);
    let r = t.regions();
    let (s, e) = ((40, 300), (900, 300));
    let gs = r.group_at(40, 300);
    assert_ne!(gs, r.group_at(900, 300));
    let rt = route(&t, s, e).unwrap();
    assert_eq!(rt.as_slice()[0], r.region_at(40, 300));
    assert_connected(&t, &rt);
    // The forward retry ends in the start's group, at the region nearest the wall.
    let last = *rt.as_slice().last().unwrap();
    assert_eq!(r.regions()[usize::from(last)].group, gs);
    assert!(r.regions()[usize::from(last)].area.right >= 17 * 32 - 32);
}

#[test]
fn forward_output_keeps_the_fifty_nearest_the_root_and_wraps_the_total() {
    let mut s = RegionSearch::new(400);
    for i in 0..300u16 {
        s.nodes[usize::from(i)] = Node {
            region: i,
            parent: if i == 0 { NO_NODE } else { i - 1 },
            ..Node::default()
        };
    }
    s.node_count = 300;
    let mut rt = RegionRoute::default();
    s.write_forward(299, &mut rt);
    assert_eq!(rt.count, 50);
    assert_eq!(rt.total, (300u16 & 0xff) as u8);
    assert_eq!(rt.as_slice(), (0..50).collect::<Vec<u16>>().as_slice());
}

#[test]
fn reversed_output_stops_at_the_first_foreign_group() {
    let t = testmap::open(48, 12);
    let r = t.regions();
    let walkable: Vec<u16> = (0..r.regions().len() as u16)
        .filter(|&i| r.regions()[usize::from(i)].is_walkable())
        .collect();
    let mut s = RegionSearch::new(r.regions().len());
    // Chain: walkable[0] (result) -> walkable[1] -> region 0 (other group) -> walkable[2].
    for (i, region) in [walkable[2], 0, walkable[1], walkable[0]]
        .into_iter()
        .enumerate()
    {
        s.nodes[i] = Node {
            region,
            parent: if i == 0 { NO_NODE } else { i as u16 - 1 },
            ..Node::default()
        };
    }
    s.node_count = 4;
    let mut rt = RegionRoute::default();
    s.write_reversed(r, 3, r.regions()[usize::from(walkable[0])].group, &mut rt);
    assert_eq!(rt.as_slice(), &[walkable[0], walkable[1]]);
    assert_eq!(rt.total, 2);
}

#[test]
fn fallback_prefers_the_earliest_smallest_h_with_the_root_from_its_center() {
    let t = testmap::open(16, 12);
    let r = t.regions();
    let mut s = RegionSearch::new(r.regions().len());
    let c = r.regions()[1].center;
    let target = (c[0] as i32, c[1] as i32);
    for (i, h) in [0, 7, 3, 3].into_iter().enumerate() {
        s.nodes[i] = Node {
            region: 1,
            h,
            ..Node::default()
        };
    }
    s.node_count = 4;
    let mut inc = false;
    // The root's h becomes 0 (its center is the target): strict < keeps it.
    assert_eq!(s.fallback(r, target, &mut inc), 0);
    assert!(inc);
    s.nodes[0].region = 2;
    let c2 = r.regions()[2].center;
    assert!(distance_fp8((c2[0] as i32, c2[1] as i32), target) > 3);
    assert_eq!(
        s.fallback(r, target, &mut inc),
        2,
        "ties go to the earliest"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn routes_are_connected_and_start_at_the_start(
        ax in 0i16..1500, ay in 0i16..1000, bx in 0i16..1500, by in 0i16..1000,
        wall in 2usize..40,
    ) {
        let mut rows = vec![".".repeat(48); 34];
        for (y, row) in rows.iter_mut().enumerate() {
            if y % 7 == 3 {
                let mut b = row.clone().into_bytes();
                for x in (wall % 5)..(wall % 5 + wall) { b[x.min(47)] = b'#'; }
                *row = String::from_utf8(b).unwrap();
            }
        }
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        let t = testmap::map(&rows);
        let r = t.regions();
        if let Some(rt) = route(&t, (ax, ay), (bx, by)) {
            prop_assert_eq!(rt.as_slice()[0], r.region_at(ax as u16, ay as u16));
            for w in rt.as_slice().windows(2) {
                prop_assert!(r.neighbors(w[0]).contains(&w[1]));
            }
            let gs = r.group_at(ax as u16, ay as u16);
            if gs == r.group_at(bx as u16, by as u16) && !rt.incomplete && rt.count < 50 {
                prop_assert_eq!(*rt.as_slice().last().unwrap(), r.region_at(bx as u16, by as u16));
            }
        }
    }
}
