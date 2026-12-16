//! A whole map's survey: every base, for each race, measured on as many threads as asked for.
//! The result holds plain data only, so it can be printed in any form ([`crate::report`]).

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::field::{Field, Race};
use crate::map::{Base, SurveyError, SurveyMap};
use crate::mining::{Boost, Income, PatchRates, gas_income, income, patch_rates};

/// Frames a base is left alone before its income is counted.
pub const SETTLE: u32 = 1500;
/// Frames its income is counted over: five minutes of game time at Fastest.
pub const WINDOW: u32 = 7143;

/// What to measure.
#[derive(Clone, Debug)]
pub struct Options {
    /// The races to play, in report order.
    pub races: Vec<Race>,
    /// How far the search for faster trips goes.
    pub boost: Boost,
    /// Whether each patch is also timed with the setup: the worker first moved beside the
    /// patch where that puts it on a faster path ([`crate::setup`]).
    pub setup: bool,
    /// The worker counts of the income curve; `None` for one to three workers a patch in
    /// half steps, which depends on the base ([`worker_counts`]).
    pub workers: Option<Vec<usize>>,
    /// The game seeds the income is averaged over.
    pub seeds: Vec<u32>,
    /// The worker counts of the gas curve.
    pub gas_workers: Vec<usize>,
    /// Only the bases at these indices of the map's list (from 0); `None` for all.
    pub bases: Option<Vec<usize>>,
    /// Threads to measure on, at least one.
    pub threads: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            races: Race::ALL.to_vec(),
            boost: Boost::ReturnCargo,
            setup: true,
            workers: None,
            seeds: vec![1, 2, 3],
            gas_workers: vec![2, 3, 4],
            bases: None,
            threads: std::thread::available_parallelism().map_or(1, usize::from),
        }
    }
}

/// The worker counts to measure income at for a base of `patches` patches: one, one and a half,
/// two, two and a half and three workers a patch, rounded up, each count once. An explicit list
/// is used as given, less repeats and zeros.
pub fn worker_counts(patches: usize, explicit: Option<&[usize]>) -> Vec<usize> {
    let mut counts: Vec<usize> = match explicit {
        Some(list) => list.to_vec(),
        // Half-patches a worker count steps by: 2, 3, 4, 5 and 6 halves.
        None => (2..=6)
            .map(|halves| (patches * halves).div_ceil(2))
            .collect(),
    };
    let mut kept: Vec<usize> = Vec::with_capacity(counts.len());
    for c in counts.drain(..) {
        if c > 0 && !kept.contains(&c) {
            kept.push(c);
        }
    }
    kept
}

/// One race at one base.
#[derive(Clone, Debug, PartialEq)]
pub struct RaceSurvey {
    pub race: Race,
    /// Each mineral patch's rates, in the base's patch order; `None` where it was not measured.
    pub patches: Vec<Option<PatchRates>>,
    /// Minerals a minute by worker count, averaged over the seeds.
    pub income: Vec<Income>,
    /// For each geyser, the gas a minute by worker count.
    pub gas: Vec<Vec<Income>>,
    /// What could not be measured, and why.
    pub problems: Vec<String>,
}

/// One base, as measured for each race.
#[derive(Clone, Debug, PartialEq)]
pub struct BaseSurvey {
    /// The base's place in the map's list, counting from 1.
    pub number: usize,
    pub base: Base,
    pub name: String,
    pub races: Vec<RaceSurvey>,
}

/// A whole map.
#[derive(Clone, Debug, PartialEq)]
pub struct Survey {
    /// The map's size in pixels.
    pub width: u32,
    pub height: u32,
    pub bases: Vec<BaseSurvey>,
}

/// Where `depot` lies seen from the center of a map `width` by `height` pixels, as players say
/// it: `(1 o'clock)` with 12 up, or `(center)` when within an eighth of the smaller dimension.
pub fn clock_position(depot: (u16, u16), width: u32, height: u32) -> String {
    let dx = f64::from(depot.0) - f64::from(width) / 2.0;
    let dy = f64::from(depot.1) - f64::from(height) / 2.0;
    if dx.hypot(dy) < f64::from(width.min(height)) / 8.0 {
        return "(center)".to_owned();
    }
    // Clockwise from up; y grows downward.
    let degrees = dx.atan2(-dy).to_degrees();
    let hour = (degrees / 30.0).round().rem_euclid(12.0) as u32;
    format!("({} o'clock)", if hour == 0 { 12 } else { hour })
}

/// A base's name: `Start N` for a start location, else `Base N` with N its place in the map's
/// list (`index` from 0), then its clock position.
pub fn base_name(base: &Base, index: usize, width: u32, height: u32) -> String {
    let clock = clock_position(base.depot, width, height);
    match base.start {
        Some(start) => format!("Start {} {clock}", u32::from(start) + 1),
        None => format!("Base {} {clock}", index + 1),
    }
}

/// The seed the one-worker field of the patch measurements and the gas curve are played with:
/// the first of `seeds`, or 1 when there is none.
pub fn first_seed(seeds: &[u32]) -> u32 {
    seeds.first().copied().unwrap_or(1)
}

/// The field patches are timed on: `base` for `race` with one worker, played with the first of
/// `seeds` ([`first_seed`]). One field serves every patch of the base, since
/// [`patch_rates`] leaves it unchanged.
pub fn patch_field(
    map: &SurveyMap,
    base: &Base,
    race: Race,
    seeds: &[u32],
) -> Result<Field, SurveyError> {
    map.field(base, race, 1, first_seed(seeds))
}

/// The income of `workers` workers at `base`, averaged over `seeds` and counted over the
/// survey's window. `None` when there are no seeds.
pub fn mean_income(
    map: &SurveyMap,
    base: &Base,
    race: Race,
    workers: usize,
    seeds: &[u32],
) -> Result<Option<Income>, SurveyError> {
    let runs: Vec<Income> = seeds
        .iter()
        .map(|&s| income(map, base, race, workers, s, (SETTLE, WINDOW)))
        .collect::<Result<_, _>>()?;
    if runs.is_empty() {
        return Ok(None);
    }
    let sum: f64 = runs.iter().map(|r| r.per_minute).sum();
    Ok(Some(Income {
        workers,
        per_minute: sum / runs.len() as f64,
    }))
}

/// The gas `workers` workers bring in from the base's geyser `geyser` (from 0), counted over
/// the survey's window and played with the first of `seeds` ([`first_seed`]).
pub fn geyser_income(
    map: &SurveyMap,
    base: &Base,
    race: Race,
    geyser: u16,
    workers: usize,
    seeds: &[u32],
) -> Result<Income, SurveyError> {
    gas_income(
        map,
        base,
        race,
        geyser,
        workers,
        first_seed(seeds),
        (SETTLE, WINDOW),
    )
}

/// Measures one race at one base. A measurement that fails becomes a problem.
pub fn measure(map: &SurveyMap, base: &Base, race: Race, options: &Options) -> RaceSurvey {
    let mut out = RaceSurvey {
        race,
        patches: Vec::new(),
        income: Vec::new(),
        gas: Vec::new(),
        problems: Vec::new(),
    };

    match patch_field(map, base, race, &options.seeds) {
        Ok(field) => {
            for patch in 0..base.minerals.len() {
                let rates = patch_rates(&field, patch as u16, options.boost, options.setup);
                if rates.is_none() {
                    out.problems.push(format!(
                        "patch {}: the worker made no two deposits",
                        patch + 1
                    ));
                }
                out.patches.push(rates);
            }
        }
        Err(e) => {
            out.patches = vec![None; base.minerals.len()];
            out.problems.push(format!("patches: {e}"));
        }
    }

    for workers in worker_counts(base.minerals.len(), options.workers.as_deref()) {
        match mean_income(map, base, race, workers, &options.seeds) {
            Ok(Some(point)) => out.income.push(point),
            Ok(None) => {}
            Err(e) => out
                .problems
                .push(format!("income of {workers} workers: {e}")),
        }
    }

    for geyser in 0..base.geysers.len() {
        let mut curve = Vec::new();
        for &workers in &options.gas_workers {
            match geyser_income(map, base, race, geyser as u16, workers, &options.seeds) {
                Ok(i) => curve.push(i),
                Err(e) => out.problems.push(format!(
                    "gas of {workers} workers at geyser {}: {e}",
                    geyser + 1
                )),
            }
        }
        out.gas.push(curve);
    }
    out
}

/// Surveys `map`: each base the options keep, for each race. `progress` is called with the
/// jobs done and the jobs in all, from any thread. The result does not depend on the thread
/// count: each job's result is kept at its place.
pub fn survey(
    map: &SurveyMap,
    options: &Options,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Survey {
    let (width, height) = (
        u32::from(map.setup.width) * 32,
        u32::from(map.setup.height) * 32,
    );
    let bases: Vec<(usize, Base)> = map
        .bases()
        .into_iter()
        .enumerate()
        .filter(|(i, _)| options.bases.as_ref().is_none_or(|keep| keep.contains(i)))
        .collect();
    let races = options.races.len();
    let total = bases.len() * races;
    let results: Mutex<Vec<Option<RaceSurvey>>> = Mutex::new(vec![None; total]);
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    progress(0, total);
    std::thread::scope(|scope| {
        for _ in 0..options.threads.clamp(1, total.max(1)) {
            scope.spawn(|| {
                loop {
                    let job = next.fetch_add(1, Ordering::Relaxed);
                    if job >= total {
                        break;
                    }
                    let base = &bases[job / races].1;
                    let race = options.races[job % races];
                    let measured = measure(map, base, race, options);
                    results.lock().expect("a survey thread panicked")[job] = Some(measured);
                    progress(done.fetch_add(1, Ordering::Relaxed) + 1, total);
                }
            });
        }
    });
    let mut results = results.into_inner().expect("a survey thread panicked");
    let bases = bases
        .into_iter()
        .enumerate()
        .map(|(n, (index, base))| BaseSurvey {
            number: index + 1,
            name: base_name(&base, index, width, height),
            races: results[n * races..(n + 1) * races]
                .iter_mut()
                .filter_map(Option::take)
                .collect(),
            base,
        })
        .collect();
    Survey {
        width,
        height,
        bases,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(x: u16, y: u16) -> String {
        clock_position((x, y), 4096, 4096)
    }

    #[test]
    fn clock_positions_follow_the_dial() {
        assert_eq!(clock(2048, 100), "(12 o'clock)");
        assert_eq!(clock(4000, 2048), "(3 o'clock)");
        assert_eq!(clock(2048, 4000), "(6 o'clock)");
        assert_eq!(clock(100, 2048), "(9 o'clock)");
        assert_eq!(clock(3000, 100), "(1 o'clock)");
        assert_eq!(clock(3996, 3000), "(4 o'clock)");
        assert_eq!(clock(348, 3030), "(8 o'clock)");
        assert_eq!(clock(1068, 348), "(11 o'clock)");
    }

    #[test]
    fn near_the_center_is_the_center() {
        assert_eq!(clock(2048, 2048), "(center)");
        assert_eq!(clock(2048 + 400, 2048), "(center)");
        assert_eq!(clock(2048 + 600, 2048), "(3 o'clock)");
        // The smaller dimension sets the radius.
        assert_eq!(clock_position((2048, 600), 4096, 1024), "(center)");
    }

    #[test]
    fn base_names_count_starts_and_the_list() {
        let mut base = Base {
            depot: (2048, 100),
            start: Some(1),
            minerals: vec![],
            geysers: vec![],
        };
        assert_eq!(base_name(&base, 1, 4096, 4096), "Start 2 (12 o'clock)");
        base.start = None;
        assert_eq!(base_name(&base, 5, 4096, 4096), "Base 6 (12 o'clock)");
    }

    #[test]
    fn default_worker_counts_step_by_half_patches() {
        assert_eq!(worker_counts(8, None), vec![8, 12, 16, 20, 24]);
        assert_eq!(worker_counts(7, None), vec![7, 11, 14, 18, 21]);
        // Small bases repeat a count.
        assert_eq!(worker_counts(1, None), vec![1, 2, 3]);
        assert_eq!(worker_counts(0, None), Vec::<usize>::new());
    }

    #[test]
    fn explicit_worker_counts_are_kept_less_repeats() {
        assert_eq!(worker_counts(8, Some(&[9, 4, 9, 0, 18])), vec![9, 4, 18]);
    }

    /// A bundled map, or `None` (after saying so) when the install's maps folder is absent and
    /// the environment does not insist on it. A folder without the map fails the test.
    fn bundled_map(file: &str) -> Option<SurveyMap> {
        use std::io::Write as _;
        let folder: std::path::PathBuf = std::env::var_os("BROODLING_MAPS")
            .map_or_else(|| broodling_scenario::DEFAULT_MAPS.into(), Into::into);
        if !folder.is_dir() {
            let notice = format!(
                "survey test skipped: no maps folder {}; set BROODLING_MAPS to the install's \
                 Maps folder",
                folder.display()
            );
            assert!(
                std::env::var_os("BROODLING_REQUIRE_MAPS").is_none_or(|v| v != "1"),
                "{notice}"
            );
            // Straight to standard error: the harness captures `eprintln!` of a passing test.
            let _ = writeln!(std::io::stderr(), "{notice}");
            return None;
        }
        let bytes = std::fs::read(folder.join(file)).unwrap_or_else(|e| {
            panic!(
                "the map {file} cannot be read from {} ({e})",
                folder.display()
            )
        });
        Some(SurveyMap::from_map_file(&bytes).expect("the map reads"))
    }

    #[test]
    fn the_result_does_not_depend_on_the_thread_count() {
        let Some(map) = bundled_map("(2)Space Madness.scm") else {
            return;
        };
        let options = |threads| Options {
            races: vec![Race::Terran],
            boost: Boost::None,
            setup: false,
            workers: Some(vec![4]),
            seeds: vec![1],
            gas_workers: vec![],
            bases: None,
            threads,
        };
        let one = survey(&map, &options(1), &|_, _| {});
        let four = survey(&map, &options(4), &|_, _| {});
        let starts = one.bases.iter().filter(|b| b.base.start.is_some());
        assert_eq!(starts.count(), 2);
        assert!(one.bases[0].name.starts_with("Start 1 ("));
        assert!(
            one.bases
                .iter()
                .all(|b| b.races.iter().all(|r| r.problems.is_empty()))
        );
        assert_eq!(one, four);
    }
}
