//! The rate a lone worker holds on a patch when it is sent straight there, the best one it can
//! hold with no command after the first, and every spot to send it from for that.
//!
//! This is for a player at the patch, where [`crate::setup`] is for a mapmaker's report. The
//! report gives one spot that is a clear gain. A player wants to see how far a worker is from
//! the best, and needs only to put it somewhere on the ground that leads there, which can be a
//! strip no taller than a step of the search. So the points tried are closer together and reach
//! further, the best is of the fastest path alone, and all of the points that lead to it are
//! given.
//!
//! Straight means from below the town hall. A melee game's first workers stand there and so do
//! the ones trained after them, and the path a worker settles into depends on the side of the
//! town hall it leaves from.
//!
//! What is found can be checked for far less than it takes to find: [`best_rate_from`] tries
//! only the spots it is given, and given a result's own spots it returns that same result.

use std::collections::BTreeMap;

use crate::boost::Legs;
use crate::field::{Action, Field};
use crate::mining::{PatchRate, timed_deposits};
use crate::setup::{Path, points, send_from, settle, spread};

/// Raised with every change that can alter a rate or a spot given here, anything
/// [`crate::timed_return`] gives, or the gas of [`crate::survey::geyser_income`], one in the engine
/// included: results of different versions are not to be compared or mixed.
pub const VERSION: u32 = 1;

/// How far from the patch's center the points tried reach, across and down, in pixels.
const REACH: (i32, i32) = (120, 80);
/// The spacing of the points tried, in pixels.
const STEP: usize = 8;
/// The tries of each path that are timed.
const SAMPLE: usize = 4;
/// How far below the town hall's center the workers sent straight start, in pixels: at its
/// footprint's edge.
const BELOW: u16 = 59;
/// How far to either side of the town hall's center they start, and their spacing, in pixels.
const BESIDE: u16 = 64;
const APART: usize = 16;
/// Rates no further apart than this, in minerals a minute, are one rate. Within one path the
/// rate moves by about as much with the frame the worker arrives on.
pub const SAME: f64 = 1.0;

/// What one worker alone on a patch brings in, in minerals a minute of game time at Fastest,
/// left alone once it is sent.
#[derive(Clone, Debug, PartialEq)]
pub struct BestRate {
    /// Sent from below the town hall.
    pub straight: f64,
    /// Sent from the best spot; `straight` itself where no spot gains more than [`SAME`].
    pub best: f64,
    /// Every point tried that gives the best rate, in pixels, row by row from the top. Empty
    /// where `best` is `straight`.
    pub spots: Vec<(u16, u16)>,
}

/// The rate typical of `rates`: their median, the faster one of the middle two.
fn typical(mut rates: Vec<PatchRate>) -> Option<f64> {
    rates.sort_by(|a, b| a.frames_per_trip.total_cmp(&b.frames_per_trip));
    rates
        .get(rates.len().saturating_sub(1) / 2)
        .map(|r| r.per_minute)
}

/// The rate typical of a worker sent to patch `patch` from each of `from`; `None` if it stops
/// on none of them or makes no two hand-ins. Played on `play`, a copy of `field`.
fn rate_from(field: &Field, play: &mut Field, patch: u16, from: &[(u16, u16)]) -> Option<f64> {
    let mut rates = Vec::new();
    for &to in from {
        play.copy_from(field);
        if send_from(play, patch, to) {
            rates.extend(timed_deposits(play, Legs::NONE).0);
        }
    }
    typical(rates)
}

/// The points below the town hall that workers sent straight start from, from left to right.
pub(crate) fn below_town_hall(field: &Field) -> Vec<(u16, u16)> {
    let hall = field.game.units[field.cast.depot].flingy.position;
    let (x, y) = (hall.x as u16, hall.y as u16);
    (x.saturating_sub(BESIDE)..=x.saturating_add(BESIDE))
        .step_by(APART)
        .map(|x| (x, y.saturating_add(BELOW)))
        .filter(|&(x, y)| is_walkable(field, (x, y)))
        .collect()
}

/// The rate of a worker sent straight to patch `patch`. Where the ground below the town hall
/// has no room for one, it is sent from where `field` has it standing.
fn straight(field: &Field, play: &mut Field, patch: u16) -> Option<f64> {
    rate_from(field, play, patch, &below_town_hall(field)).or_else(|| {
        play.copy_from(field);
        play.step(&[Action::Gather { worker: 0, patch }]);
        timed_deposits(play, Legs::NONE).0.map(|r| r.per_minute)
    })
}

/// [`BestRate::straight`] on its own.
pub(crate) fn straight_rate(field: &Field, patch: u16) -> Option<f64> {
    straight(field, &mut field.clone(), patch)
}

/// Whether `(x, y)` is on the map and on ground a worker can walk.
fn is_walkable(field: &Field, (x, y): (u16, u16)) -> bool {
    let (width, height) = field.game.map_size();
    x < width && y < height && field.game.terrain().is_none_or(|t| t.is_walkable(x, y))
}

/// The rates of a worker on patch `patch`, from `field` at its start with one worker, with the
/// best of every spot around the patch. `None` if the worker makes no two hand-ins.
pub fn best_rate(field: &Field, patch: u16) -> Option<BestRate> {
    best_rate_from(field, patch, &points(field, patch, REACH, STEP))
}

/// [`best_rate`] with the best of `spots` alone. A spot off the map, or one the worker does not
/// stop on, is left out.
///
/// Given the spots of a result of [`best_rate`], in their order, this returns that result.
pub fn best_rate_from(field: &Field, patch: u16, spots: &[(u16, u16)]) -> Option<BestRate> {
    let mut play = field.clone();
    let straight = straight(field, &mut play, patch)?;
    let mut paths: BTreeMap<Path, Vec<(u16, u16)>> = BTreeMap::new();
    for &to in spots.iter().filter(|&&to| is_walkable(field, to)) {
        play.copy_from(field);
        if send_from(&mut play, patch, to)
            && let Some(settled) = settle(&mut play)
        {
            paths.entry(settled.path).or_default().push(to);
        }
    }
    let rated: Vec<(f64, Vec<(u16, u16)>)> = paths
        .into_values()
        .filter_map(|spots| {
            let rate = rate_from(field, &mut play, patch, &spread(&spots, SAMPLE))?;
            Some((rate, spots))
        })
        .collect();
    let best = rated.iter().map(|&(rate, _)| rate).fold(straight, f64::max);
    if best - straight <= SAME {
        return Some(BestRate {
            straight,
            best: straight,
            spots: Vec::new(),
        });
    }
    let mut spots: Vec<(u16, u16)> = rated
        .into_iter()
        .filter(|&(rate, _)| best - rate <= SAME)
        .flat_map(|(_, spots)| spots)
        .collect();
    spots.sort_unstable_by_key(|&(x, y)| (y, x));
    Some(BestRate {
        straight,
        best,
        spots,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_typical_rate_is_the_median_and_the_faster_one_of_the_middle_two() {
        let rate = |frames_per_trip: f64| PatchRate {
            trips: 10,
            frames_per_trip,
            per_minute: 10_000.0 / frames_per_trip,
        };
        assert_eq!(typical(vec![]), None);
        assert_eq!(typical(vec![rate(200.0)]), Some(50.0));
        assert_eq!(typical(vec![rate(200.0), rate(100.0)]), Some(100.0));
        assert_eq!(
            typical(vec![rate(400.0), rate(100.0), rate(200.0)]),
            Some(50.0)
        );
    }
}
