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
//! the setup is the plain run; otherwise it is the fastest try found of the fastest speed.

use std::collections::BTreeMap;

use crate::boost::{Legs, carries};
use crate::field::{Action, Field, unit_box};
use crate::mining::{PatchRate, SETTLE, timed};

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
/// The tries of the fastest speed that are timed, where the plain run's path is not of it.
const REFINE: usize = 16;
/// How much slower than another, as a share of the faster one's trip, a path's median trip
/// must be to count as a different speed. Within one path the trip already moves by a few
/// percent with the frame the worker arrives on, so paths closer than this are one speed here,
/// and a move that gains less is not worth a mapmaker's notice.
pub const MARGIN: f64 = 0.04;

/// A steady path: the pixel the worker stands on when it picks its cargo up, and the one it
/// stands on when it hands it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Path {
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

/// One worker alone on one patch, first moved to a spot beside it where that puts it on a
/// faster path.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    /// The trips of the fastest try of the fastest speed; the plain run's where its path is of
    /// that speed.
    pub rate: PatchRate,
    /// The point, in pixels, the worker is moved to before it is sent; `None` where the plain
    /// run's path is already of the fastest speed.
    pub move_to: Option<(u16, u16)>,
    /// The speeds of the steady paths found, the plain run's among them, fastest first.
    pub paths: Vec<PathSpeed>,
}

/// The points tried around patch `patch`, row by row from the top: every [`STEP`] pixels within
/// [`REACH`] of its center, less those off the map, on ground a worker cannot walk, or inside
/// a unit's box, where a right click would be on the unit and not a move.
fn points(field: &Field, patch: u16) -> Vec<(u16, u16)> {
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
    for dy in (-REACH.1..=REACH.1).step_by(STEP) {
        for dx in (-REACH.0..=REACH.0).step_by(STEP) {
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

/// `field` at its start with one worker, the worker moved to `to`, given until it stops (at
/// most `STOP` frames), then sent to patch `patch`.
fn sent_from(field: &Field, patch: u16, to: (u16, u16)) -> Field {
    let mut field = field.clone();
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
    field.step(&[Action::Gather { worker: 0, patch }]);
    field
}

/// Plays `field`, its one worker sent to a patch, until two trips in a row take the same path,
/// and returns that path; `None` if that has not happened in [`SETTLE`] frames.
fn settle(mut field: Field) -> Option<Path> {
    let slot = field.cast.workers[0];
    let limit = field.game.frame + SETTLE;
    let at = |field: &Field| {
        let p = field.game.units[slot].flingy.position;
        (p.x, p.y)
    };
    let mut carrying = carries(&field.game, &field.cast, 0);
    let mut pickup = None;
    let mut last = None;
    while field.game.frame < limit {
        field.step(&[]);
        let now = carries(&field.game, &field.cast, 0);
        if now && !carrying {
            pickup = Some(at(&field));
        }
        if let (false, true, Some(pickup)) = (now, carrying, pickup) {
            let path = Path {
                pickup,
                deposit: at(&field),
            };
            if last == Some(path) {
                return Some(path);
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
    timed(sent_from(field, patch, to), Legs::NONE)
}

/// Up to `count` of `items`, spread evenly over them from the first.
fn spread<T: Copy>(items: &[T], count: usize) -> Vec<T> {
    if items.len() <= count {
        return items.to_vec();
    }
    (0..count).map(|i| items[i * items.len() / count]).collect()
}

/// Each steady path a point tried settles into, with those points in the order tried.
type Found = BTreeMap<Path, Vec<(u16, u16)>>;

/// The steady paths of a worker on patch `patch`, from `field` at its start with one worker:
/// the plain run's path, and those the points tried settle into.
fn paths(field: &Field, patch: u16) -> (Option<Path>, Found) {
    let mut plain = field.clone();
    plain.step(&[Action::Gather { worker: 0, patch }]);
    let plain = settle(plain);
    let mut found = Found::new();
    for to in points(field, patch) {
        if let Some(path) = settle(sent_from(field, patch, to)) {
            found.entry(path).or_default().push(to);
        }
    }
    (plain, found)
}

/// A try that was timed: its rate, and the point the worker was moved to first (`None` for the
/// plain run).
type Try = (PatchRate, Option<(u16, u16)>);

/// Times the tries of `points` not among `tries` and adds them, in order.
fn time(field: &Field, patch: u16, points: &[(u16, u16)], tries: &mut Vec<Try>) {
    for &to in points {
        if tries.iter().any(|t| t.1 == Some(to)) {
            continue;
        }
        if let Some(rate) = setup_run(field, patch, to).0 {
            tries.push((rate, Some(to)));
        }
    }
}

/// The trip time tries typically take: their median, the lower one of an even count.
fn typical(tries: &[Try]) -> f64 {
    let mut trips: Vec<f64> = tries.iter().map(|t| t.0.frames_per_trip).collect();
    trips.sort_by(f64::total_cmp);
    trips
        .get(trips.len().saturating_sub(1) / 2)
        .copied()
        .unwrap_or(f64::INFINITY)
}

/// Paths of one speed: the points tried that settle into them, in the order tried, and their
/// timed tries.
struct Group {
    points: Vec<(u16, u16)>,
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
/// plain run's path is not of the fastest speed, up to `REFINE` tries of that speed are timed,
/// and the setup is the fastest of them.
pub fn setup(field: &Field, patch: u16, plain: PatchRate) -> Setup {
    let (plain_path, found) = paths(field, patch);
    // Each path with its tries and their median, slowest last. A plain run whose path no point
    // settles into is a path of its own, with no points.
    let mut timed_paths: Vec<(f64, Group)> = Vec::new();
    if plain_path.is_none_or(|p| !found.contains_key(&p)) {
        let tries = vec![(plain, None)];
        timed_paths.push((
            typical(&tries),
            Group {
                points: Vec::new(),
                tries,
                plain: true,
            },
        ));
    }
    for (path, points) in &found {
        let is_plain = Some(*path) == plain_path;
        let mut tries = if is_plain {
            vec![(plain, None)]
        } else {
            Vec::new()
        };
        time(field, patch, &spread(points, SAMPLE), &mut tries);
        timed_paths.push((
            typical(&tries),
            Group {
                points: points.clone(),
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
    let mut move_to = None;
    let mut rate = plain;
    if let Some((_, fastest)) = groups.first_mut().filter(|(_, g)| !g.plain) {
        let mut points = fastest.points.clone();
        points.sort_by_key(|&(x, y)| (y, x));
        time(field, patch, &spread(&points, REFINE), &mut fastest.tries);
        let best = fastest
            .tries
            .iter()
            .min_by(|a, b| a.0.frames_per_trip.total_cmp(&b.0.frames_per_trip))
            .filter(|t| t.0.frames_per_trip < plain.frames_per_trip);
        if let Some(&(r, to)) = best {
            (rate, move_to) = (r, to);
        }
    }
    let mut paths: Vec<PathSpeed> = groups
        .iter()
        .map(|(_, g)| PathSpeed {
            frames_per_trip: typical(&g.tries),
            points: g.points.len() as u32,
        })
        .collect();
    paths.sort_by(|a, b| a.frames_per_trip.total_cmp(&b.frames_per_trip));
    Setup {
        rate,
        move_to,
        paths,
    }
}
