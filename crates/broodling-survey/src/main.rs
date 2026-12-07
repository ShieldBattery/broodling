//! Spike driver.
use broodling_survey::boost::Legs;
use broodling_survey::mining::{income, patch_rate};
use broodling_survey::{Race, SurveyMap};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let map = SurveyMap::from_map_file(&std::fs::read(&args[1]).unwrap()).unwrap();
    let bases = map.start_bases(12 * 32);
    let t = std::time::Instant::now();
    for base in bases.iter().take(usize::from(args.get(2).is_none())) {
        println!("base {:?} ({} patches)", base.depot, base.minerals.len());
        for race in Race::ALL {
            let field = map.field(base, race, 1, 1).unwrap();
            let mut sums = [0.0f64; 3];
            let mut line = String::new();
            for p in 0..base.minerals.len() as u16 {
                let r: Vec<_> = [Legs::NONE, Legs::RETURN, Legs::BOTH]
                    .iter()
                    .map(|&l| patch_rate(&field, p, l).0.unwrap())
                    .collect();
                for (s, r) in sums.iter_mut().zip(&r) {
                    *s += r.per_minute;
                }
                line += &format!(
                    " {:.0}/{:.0}/{:.0}",
                    r[0].frames_per_trip, r[1].frames_per_trip, r[2].frames_per_trip
                );
            }
            println!(
                "  {:8} sum {:.0} / {:.0} / {:.0} per min; trips{line}",
                race.name(),
                sums[0],
                sums[1],
                sums[2]
            );
        }
    }
    println!("patch rates in {:?}", t.elapsed());
    let base = &bases[0];
    let mut line = String::new();
    for n in [4, 9, 12, 18] {
        let i = income(&map, base, Race::Terran, n, 1, (1500, 7143)).unwrap();
        line += &format!(" {n}w={:.0}", i.per_minute);
    }
    println!("{line}");
    if let Some(out) = args.get(2) {
        let field = map.field(base, Race::Terran, 1, 1).unwrap();
        let (rate, field) = patch_rate(&field, 2, Legs::BOTH);
        let replay = field.replay(&map).unwrap();
        println!(
            "{rate:?}: gathered {} with {} commands by frame {}; the replay gathers {}",
            field.gathered(),
            field.log().len(),
            field.game.frame,
            broodling_survey::field::replay_gathers(&replay).unwrap()
        );
        std::fs::write(format!("{out}-boost.rep"), replay).unwrap();
        let mut field = map.field(base, Race::Zerg, 18, 7).unwrap();
        field.send_all();
        broodling_survey::mining::play(&mut field, 5000);
        let replay = field.replay(&map).unwrap();
        println!(
            "18 drones: gathered {} by frame {}; the replay gathers {}",
            field.gathered(),
            field.game.frame,
            broodling_survey::field::replay_gathers(&replay).unwrap()
        );
        std::fs::write(format!("{out}-drones.rep"), replay).unwrap();
    }
}
