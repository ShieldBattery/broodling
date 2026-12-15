//! Which state differs between two captures of the same replay taken in different playback modes
//! (`docs/spec/live-vs-replay.md`): each dump of the second is imported and compared with the
//! first's dump of the same frame and boundary, and every differing class is printed with the
//! first frame it differs at. A tool, not a check: it runs only when
//! `MODE_PAIRS=<stock capture>:<other capture>[,...]` is set, and otherwise says in a notice that
//! it did nothing. Built with the `captures` feature only.

mod common;

use broodling_core::Game;
use broodling_oracle::compare::compare_all;
use broodling_oracle::import::state_image;
use broodling_oracle::{Dump, Snapshot};
use std::collections::BTreeMap;

#[test]
fn mode_differences() {
    let Ok(pairs) = std::env::var("MODE_PAIRS") else {
        common::notice("mode_differences: MODE_PAIRS is not set, so nothing compared");
        return;
    };
    let caps = common::captures();
    for pair in pairs.split(',') {
        let (stock, sb) = pair.split_once(':').expect("stock:sb");
        let a = caps
            .iter()
            .find(|c| c.name == stock)
            .expect("stock capture");
        let b = caps.iter().find(|c| c.name == sb).expect("other capture");
        let (setup, _) = a.load();
        let terrain = common::terrain(&setup);
        let fa = a.dump_files();
        let fb = b.dump_files();
        let mut classes: BTreeMap<String, (u32, usize, String)> = BTreeMap::new();
        let mut compared = 0;
        let mut first_diff = None;
        for f in &fb {
            let Some(g) = fa
                .iter()
                .find(|x| x.frame == f.frame && x.boundary == f.boundary && x.step == f.step)
            else {
                continue;
            };
            let sb_snap = Snapshot::read(&Dump::load(&f.stem).unwrap()).unwrap();
            let st_snap = Snapshot::read(&Dump::load(&g.stem).unwrap()).unwrap();
            let mut game = Game::import(
                &setup,
                Some(terrain.clone()),
                &state_image(&sb_snap).unwrap(),
            )
            .unwrap();
            // The viewer's mask is no mode difference: the compared dump's is taken.
            if let Some(v) = st_snap.local_visions {
                game.local_visions = v;
            }
            let c = compare_all(&game, &st_snap);
            compared += 1;
            for (class, diffs) in c.by_class() {
                first_diff.get_or_insert(f.frame);
                let e = classes.entry(class.to_string()).or_insert_with(|| {
                    let d = diffs[0];
                    (
                        f.frame,
                        0,
                        format!("{}: stock {}, sb {}", d.object, d.expected, d.actual)
                            .chars()
                            .take(300)
                            .collect(),
                    )
                });
                e.1 += 1;
            }
        }
        println!("== {stock} vs {sb}: {compared} dumps compared, first difference {first_diff:?}");
        for (class, (frame, n, ex)) in &classes {
            println!("  {class}: from f{frame}, in {n} dumps; e.g. {ex}");
        }
    }
}
