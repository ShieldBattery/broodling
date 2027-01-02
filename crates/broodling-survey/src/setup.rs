//! The steady paths of a lone worker's trips, and the one-time setup that puts it on the
//! fastest.
//!
//! A worker alone on a patch settles within a few trips into a steady path: it picks its cargo
//! up on one spot of the patch and hands it in on one spot of the town hall, trip after trip.
//! Which path depends on where it first comes to the patch from, and paths differ in trip
//! time: a hand-in at the town hall's corner, for one, lets the worker turn around without
//! stopping. Players choose the path once: the worker is moved to a spot beside the patch,
//! then sent to it, and needs no command after.
//!
//! The search plays that. Each point of a grid around the patch is tried as a move there, a
//! wait until the worker stops, and a right click on the patch. A try is played only until two
//! trips in a row take the same path, which names its path. Then a few tries of each path,
//! spread over the grid, are timed the way the plain run is ([`timed`]). Within one path the
//! trip time still moves by a few frames with the frame the worker arrives on (the order gate,
//! `docs/spec/gathering.md` 1.3), so paths are compared by the median of their tries, the plain
//! run counting as a try of its own path, and paths within a few percent of each other are
//! taken as one speed. Where the plain run's path is of the fastest speed, no move helps and
//! the setup is the plain run.
//!
//! Otherwise many points lead to the fastest speed, and they differ in what the move costs: a
//! spot behind the mineral line puts the worker on the same path as one in front of it, a
//! trip later. So the setup is the try of that speed that is furthest ahead once the frames
//! the plain run is timed over have passed, counted from the frame the worker could first
//! have been sent on, and it is given with its cost against the plain run ([`Cost`]).

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::boost::{Legs, carries};
use crate::field::{Action, Field, unit_box};
use crate::mining::{Deposit, PatchRate, SETTLE, TIMED, timed, timed_deposits};

/// How far from the patch's center the points tried reach, across and down, in pixels.
const REACH: (i32, i32) = (96, 64);
/// The spacing of the points tried, in pixels.
const STEP: usize = 16;
/// Frames a worker moved to a point is given to start moving.
const START: u32 = 4;
/// Frames a worker moved to a point is given to get there and stop.
const STOP: u32 = 400;
/// The tries of each path that are timed.
const SAMPLE: usize = 4;
/// The tries of the fastest speed that are timed, where the plain run's path is not of it:
/// those that settle earliest.
const REFINE: usize = 16;
/// How much slower than another, as a share of the faster one's trip, a path's median trip
/// must be to count as a different speed. Within one path the trip already moves by a few
/// percent with the frame the worker arrives on, so paths closer than this are one speed here,
/// and a move that gains less is not worth a mapmaker's notice.
pub const MARGIN: f64 = 0.04;

/// A steady path: the pixel the worker stands on when it picks its cargo up, and the one it
/// stands on when it hands it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Path {
    pickup: (i16, i16),
    deposit: (i16, i16),
}

/// One speed of a patch's steady paths: those whose median trips are within [`MARGIN`] of the
/// fastest of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathSpeed {
    /// The median trip of every timed try of these paths, the plain run's among them if its
    /// path is one.
    pub frames_per_trip: f64,
    /// The points tried that settle into these paths.
    pub points: u32,
}

/// What a setup's move costs at the start, against the plain run from where the survey's
/// worker starts, beside the town hall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    /// Frames its first hand-in comes after the plain run's first.
    pub late: i32,
    /// The hand-in, counted from 1, from which each of the setup's comes before the plain
    /// run's of the same number; `None` if it is not ahead within the frames played.
    pub ahead_from: Option<u32>,
}

/// One worker alone on one patch, first moved to a spot beside it where that puts it on a
/// faster path.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    /// The trips of the try of the fastest speed that is furthest ahead; the plain run's where
    /// its path is of that speed.
    pub rate: PatchRate,
    /// The point, in pixels, the worker is moved to before it is sent; `None` where the plain
    /// run's path is already of the fastest speed.
    pub move_to: Option<(u16, u16)>,
    /// What the move costs; `None` with no move.
    pub cost: Option<Cost>,
    /// The speeds of the steady paths found, the plain run's among them, fastest first.
    pub paths: Vec<PathSpeed>,
}

/// The points to try around patch `patch`, row by row from the top: every `step` pixels within
/// `reach` of its center, less those off the map, on ground a worker cannot walk, or inside
/// a unit's box, where a right click would be on the unit and not a move.
pub(crate) fn points(field: &Field, patch: u16, reach: (i32, i32), step: usize) -> Vec<(u16, u16)> {
    let game = &field.game;
    let units = &game.units;
    let center = units[field.cast.patches[usize::from(patch)]]
        .flingy
        .position;
    let (width, height) = game.map_size();
    let terrain = game.terrain();
    let worker = field.cast.workers[0];
    let boxes: Vec<[i32; 4]> = units
        .walk(units.active)
        .filter(|&slot| slot != worker)
        .map(|slot| {
            let p = units[slot].flingy.position;
            unit_box(units[slot].unit_id.0, i32::from(p.x), i32::from(p.y), 0)
        })
        .collect();
    let mut out = Vec::new();
    for dy in (-reach.1..=reach.1).step_by(step) {
        for dx in (-reach.0..=reach.0).step_by(step) {
            let (x, y) = (i32::from(center.x) + dx, i32::from(center.y) + dy);
            if x < 0 || y < 0 || x >= i32::from(width) || y >= i32::from(height) {
                continue;
            }
            let (x, y) = (x as u16, y as u16);
            let walkable = terrain.as_ref().is_none_or(|t| t.is_walkable(x, y));
            let (px, py) = (i32::from(x), i32::from(y));
            let covered = boxes
                .iter()
                .any(|b| b[0] <= px && px <= b[2] && b[1] <= py && py <= b[3]);
            if walkable && !covered {
                out.push((x, y));
            }
        }
    }
    out
}

/// Moves the one worker of `field`, which is at its start, to `to`, gives it until it stops (at
/// most `STOP` frames), then sends it to patch `patch`. Returns whether it stopped on `to`. A
/// worker with no room to stand there stops somewhere else, so the point does not say where it
/// was sent from.
pub(crate) fn send_from(field: &mut Field, patch: u16, to: (u16, u16)) -> bool {
    let slot = field.cast.workers[0];
    field.step(&[Action::Move { worker: 0, to }]);
    let moved = field.game.frame;
    while field.game.frame < moved + STOP {
        field.step(&[]);
        let stopped = field.game.units[slot].flingy.current_speed == 0;
        if field.game.frame >= moved + START && stopped {
            break;
        }
    }
    let p = field.game.units[slot].flingy.position;
    let reached = (i32::from(p.x), i32::from(p.y)) == (i32::from(to.0), i32::from(to.1));
    field.step(&[Action::Gather { worker: 0, patch }]);
    reached
}

/// A try whose trips have settled: its path, and the hand-in that showed it, by its frame and
/// its number among the try's hand-ins, counted from 1.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Settled {
    pub(crate) path: Path,
    frame: u32,
    hand_in: u32,
}

/// Plays `field`, its one worker sent to a patch, until two trips in a row take the same path;
/// `None` if that has not happened in [`SETTLE`] frames.
pub(crate) fn settle(field: &mut Field) -> Option<Settled> {
    let slot = field.cast.workers[0];
    let limit = field.game.frame + SETTLE;
    let at = |field: &Field| {
        let p = field.game.units[slot].flingy.position;
        (p.x, p.y)
    };
    let mut carrying = carries(&field.game, &field.cast, 0);
    let mut pickup = None;
    let mut last = None;
    let mut hand_in = 0;
    while field.game.frame < limit {
        field.step(&[]);
        let now = carries(&field.game, &field.cast, 0);
        if now && !carrying {
            pickup = Some(at(field));
        }
        if carrying && !now {
            hand_in += 1;
        }
        if let (false, true, Some(pickup)) = (now, carrying, pickup) {
            let path = Path {
                pickup,
                deposit: at(field),
            };
            if last == Some(path) {
                return Some(Settled {
                    path,
                    frame: field.game.frame,
                    hand_in,
                });
            }
            last = Some(path);
        }
        carrying = now;
    }
    None
}

/// One worker on patch `patch`, moved to `to` first: its rate, timed as the plain run's is, and
/// the field as played.
pub fn setup_run(field: &Field, patch: u16, to: (u16, u16)) -> (Option<PatchRate>, Field) {
    let mut field = field.clone();
    send_from(&mut field, patch, to);
    timed(field, Legs::NONE)
}

/// Up to `count` of `items`, spread evenly over them from the first.
pub(crate) fn spread<T: Copy>(items: &[T], count: usize) -> Vec<T> {
    if items.len() <= count {
        return items.to_vec();
    }
    (0..count).map(|i| items[i * items.len() / count]).collect()
}

/// A point tried, and the hand-in that showed its try's path ([`Settled`]).
#[derive(Clone, Copy, Debug)]
struct Spot {
    to: (u16, u16),
    frame: u32,
    hand_in: u32,
}

/// Each steady path a point tried settles into, with those points in the order tried.
type Found = BTreeMap<Path, Vec<Spot>>;

/// The steady paths of a worker on patch `patch`, from `field` at its start with one worker:
/// the plain run's path, and those the points tried settle into. A point the worker does not
/// stop on is left out.
fn paths(field: &Field, patch: u16) -> (Option<Path>, Found) {
    let mut play = field.clone();
    play.step(&[Action::Gather { worker: 0, patch }]);
    let plain = settle(&mut play).map(|s| s.path);
    let mut found = Found::new();
    for to in points(field, patch, REACH, STEP) {
        play.copy_from(field);
        if !send_from(&mut play, patch, to) {
            continue;
        }
        if let Some(s) = settle(&mut play) {
            found.entry(s.path).or_default().push(Spot {
                to,
                frame: s.frame,
                hand_in: s.hand_in,
            });
        }
    }
    (plain, found)
}

/// A try that was timed.
#[derive(Clone, Debug)]
struct Try {
    rate: PatchRate,
    /// The point the worker was moved to first; `None` for the plain run.
    to: Option<(u16, u16)>,
    /// The frames of its hand-ins up to [`horizon`]; left empty for the plain run.
    hand_ins: Vec<u32>,
}

/// The frame the plain run is timed to, sent on the first frame of `field`, which is at its
/// start. Tries are compared by their hand-ins up to it, whenever their workers were sent.
fn horizon(field: &Field) -> u32 {
    field.game.frame + 1 + SETTLE + TIMED
}

/// The frames of `deposits` up to `until`.
fn frames(deposits: &[Deposit], until: u32) -> Vec<u32> {
    deposits
        .iter()
        .map(|d| d.frame)
        .filter(|&f| f <= until)
        .collect()
}

/// Times the tries of `points` not among `tries` and adds them, in order.
fn time(field: &Field, patch: u16, points: &[(u16, u16)], tries: &mut Vec<Try>) {
    let until = horizon(field);
    let mut play = field.clone();
    for &to in points {
        if tries.iter().any(|t| t.to == Some(to)) {
            continue;
        }
        play.copy_from(field);
        send_from(&mut play, patch, to);
        let (rate, deposits) = timed_deposits(&mut play, Legs::NONE);
        if let Some(rate) = rate {
            tries.push(Try {
                rate,
                to: Some(to),
                hand_ins: frames(&deposits, until),
            });
        }
    }
}

/// The trip time tries typically take: their median, the lower one of an even count.
fn typical(tries: &[Try]) -> f64 {
    let mut trips: Vec<f64> = tries.iter().map(|t| t.rate.frames_per_trip).collect();
    trips.sort_by(f64::total_cmp);
    trips
        .get(trips.len().saturating_sub(1) / 2)
        .copied()
        .unwrap_or(f64::INFINITY)
}

/// Up to [`REFINE`] points of `spots`, those whose tries settle earliest: ordered by the frame
/// each one's hand-ins count from, were every trip the `trip` frames of their speed.
fn earliest(spots: &[Spot], trip: f64) -> Vec<(u16, u16)> {
    let mut from: Vec<(f64, (u16, u16))> = spots
        .iter()
        .map(|s| (f64::from(s.frame) - f64::from(s.hand_in) * trip, s.to))
        .collect();
    from.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    from.iter().take(REFINE).map(|&(_, to)| to).collect()
}

/// The frames of the plain run's hand-ins on patch `patch`, over the frames it is timed to.
fn plain_hand_ins(field: &Field, patch: u16) -> Vec<u32> {
    let mut field = field.clone();
    field.step(&[Action::Gather { worker: 0, patch }]);
    let (_, deposits) = timed_deposits(&mut field, Legs::NONE);
    frames(&deposits, u32::MAX)
}

/// What a setup with the hand-ins `setup` costs against a plain run with the hand-ins `plain`.
fn cost(setup: &[u32], plain: &[u32]) -> Cost {
    let late = match (setup.first(), plain.first()) {
        (Some(&s), Some(&p)) => s as i32 - p as i32,
        _ => 0,
    };
    let both = setup.len().min(plain.len());
    // The last hand-in the setup's is not before the plain run's of the same number.
    let behind = (0..both).rev().find(|&i| setup[i] >= plain[i]);
    let ahead_from = match behind {
        None => (both > 0).then_some(1),
        Some(i) => (i + 1 < both).then_some(i as u32 + 2),
    };
    Cost { late, ahead_from }
}

/// Paths of one speed: the points tried that settle into them, in the order tried, and their
/// timed tries.
struct Group {
    points: Vec<Spot>,
    tries: Vec<Try>,
    /// Whether the plain run's path is among them.
    plain: bool,
}

/// The setup for patch `patch`, from `field` at its start with one worker, whose plain run (a
/// right click and nothing more) has the rate `plain`. Its rate is never below `plain`.
///
/// `SAMPLE` tries of each path are timed, and a path is judged by their median, which the
/// frame a try happens to arrive on moves little; the plain run counts as one of its own path's
/// tries. Paths whose medians are within [`MARGIN`] of each other are one speed. Where the
/// plain run's path is not of the fastest speed, the `REFINE` tries of that speed that settle
/// earliest are timed too, and the setup is the timed try with the most hand-ins by
/// [`horizon`], the earlier last one of an equal count.
pub fn setup(field: &Field, patch: u16, plain: PatchRate) -> Setup {
    let (plain_path, found) = paths(field, patch);
    let plain_try = || Try {
        rate: plain,
        to: None,
        hand_ins: Vec::new(),
    };
    // Each path with its tries and their median, slowest last. A plain run whose path no point
    // settles into is a path of its own, with no points.
    let mut timed_paths: Vec<(f64, Group)> = Vec::new();
    if plain_path.is_none_or(|p| !found.contains_key(&p)) {
        let tries = vec![plain_try()];
        timed_paths.push((
            typical(&tries),
            Group {
                points: Vec::new(),
                tries,
                plain: true,
            },
        ));
    }
    for (path, spots) in &found {
        let is_plain = Some(*path) == plain_path;
        let mut tries = if is_plain {
            vec![plain_try()]
        } else {
            Vec::new()
        };
        let sample: Vec<(u16, u16)> = spread(spots, SAMPLE).iter().map(|s| s.to).collect();
        time(field, patch, &sample, &mut tries);
        timed_paths.push((
            typical(&tries),
            Group {
                points: spots.clone(),
                tries,
                plain: is_plain,
            },
        ));
    }
    timed_paths.sort_by(|a, b| a.0.total_cmp(&b.0));
    // A path joins the speed of the fastest path before it while within the margin of it.
    let mut groups: Vec<(f64, Group)> = Vec::new();
    for (median, path) in timed_paths {
        match groups.last_mut() {
            Some((fastest, group)) if median <= *fastest * (1.0 + MARGIN) => {
                group.points.extend(path.points);
                group.tries.extend(path.tries);
                group.plain |= path.plain;
            }
            _ => groups.push((median, path)),
        }
    }
    let mut setup = Setup {
        rate: plain,
        move_to: None,
        cost: None,
        paths: Vec::new(),
    };
    if let Some((trip, fastest)) = groups.first_mut().filter(|(_, g)| !g.plain) {
        let points = earliest(&fastest.points, *trip);
        time(field, patch, &points, &mut fastest.tries);
        let best = fastest
            .tries
            .iter()
            .filter(|t| t.rate.frames_per_trip < plain.frames_per_trip)
            .min_by_key(|t| (Reverse(t.hand_ins.len()), t.hand_ins.last().copied()));
        if let Some(best) = best {
            setup.rate = best.rate;
            setup.move_to = best.to;
            setup.cost = Some(cost(&best.hand_ins, &plain_hand_ins(field, patch)));
        }
    }
    setup.paths = groups
        .iter()
        .map(|(_, g)| PathSpeed {
            frames_per_trip: typical(&g.tries),
            points: g.points.len() as u32,
        })
        .collect();
    setup
        .paths
        .sort_by(|a, b| a.frames_per_trip.total_cmp(&b.frames_per_trip));
    setup
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_is_ahead_from_the_hand_in_after_the_last_it_is_not_before_the_plain_runs() {
        // Late at first, then ahead from the third hand-in on.
        assert_eq!(
            cost(&[196, 340, 480, 630], &[168, 334, 500, 666]),
            Cost {
                late: 28,
                ahead_from: Some(3)
            }
        );
        // Ahead from the first.
        assert_eq!(
            cost(&[150, 300], &[168, 334, 500]),
            Cost {
                late: -18,
                ahead_from: Some(1)
            }
        );
        // Still behind at the last hand-in both made.
        assert_eq!(
            cost(&[400, 560, 720], &[168, 334, 720]),
            Cost {
                late: 232,
                ahead_from: None
            }
        );
    }
}
