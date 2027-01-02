//! Where pressing Return Cargo on every trip has a lone worker bring in more, and when to press.
//!
//! On a few patches a Return Cargo early on the walk back sends the worker to another side of the
//! town hall, or has it hand in sooner. [`crate::boost`] finds the best frame of each trip, which no
//! player can hit. This finds the one moment to aim for on every trip, with each press up to
//! [`LOOSE`] frames early or late, and what that brings in.
//!
//! A command acts some frames after its key is pressed ([`LAG`]), and the key does nothing before
//! the worker has its cargo. So a moment that could only be met by pressing before that is left out.
//!
//! What is found can be checked for less than it takes to find: [`timed_return_from`] tries one
//! moment alone, and given a result's own it returns that same result.

use crate::best::below_town_hall;
use crate::boost::carries;
use crate::field::{Action, Field};
use crate::mining::{Deposit, PatchRate, SETTLE, rate};
use crate::setup::send_from;

/// A press has to gain this much over the best rate without it to be worth it, in minerals a
/// minute.
pub const GAIN: f64 = 4.0;
/// How far from the moment aimed for a press may act, in frames.
pub const LOOSE: u32 = 3;
/// How long after its key is pressed a command acts in a game between players, in frames: five to
/// seven on a connection without trouble.
pub const LAG: u32 = 6;
/// The earliest moment tried, in frames after the pickup: every press aimed for it is made with the
/// worker carrying.
const EARLIEST: u32 = LAG + LOOSE;

/// Frames a moment is given to show in the first look at all of them, and then timed for.
const LOOK: (u32, u32) = (300, 3000);
/// How far under [`GAIN`] the best moment of that look may be for it to be looked at again.
const CLOSE: f64 = 1.5;
/// How many of the best moments of that look are timed properly.
const KEPT: usize = 3;
/// Frames each of those is given to settle, and then timed for.
const LONG: (u32, u32) = (900, 6000);
/// How many times each of them is timed, with other presses each time.
const RUNS: u32 = 4;

/// What one worker alone on a patch brings in with a Return Cargo on every trip, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct TimedReturn {
    /// In minerals a minute of game time at Fastest, with each press up to [`LOOSE`] frames early or
    /// late.
    pub per_minute: f64,
    /// Where the worker is sent from first; `None` for straight from below the town hall.
    pub from: Option<(u16, u16)>,
    /// When the press best acts, in frames after the pickup.
    pub acts: u32,
    /// The first and last moment around `acts` at which the press still has at least half its gain.
    pub window: (u32, u32),
    /// Where the worker is on each frame of a walk back with the press, from the pickup to the
    /// hand-in.
    pub walk: Vec<(u16, u16)>,
    /// The same of a walk back without any press, sent from the same place.
    pub walk_alone: Vec<(u16, u16)>,
}

/// How early or late each press is: the same ones for the same seed.
struct Hand(u32);

impl Hand {
    fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b1) | 1)
    }

    /// The frame after the pickup the next press acts on, aimed for `acts`.
    fn press(&mut self, acts: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (acts + self.0 % (2 * LOOSE + 1)).saturating_sub(LOOSE)
    }
}

/// Plays `field` until its frame counter reads `until`, with a Return Cargo that acts as many frames
/// after each pickup as `press` says, if the worker still carries then. Returns every deposit made,
/// and where the worker was on each frame of the last whole walk back.
fn play_returning(
    field: &mut Field,
    until: u32,
    mut press: impl FnMut() -> Option<u32>,
) -> (Vec<Deposit>, Vec<(u16, u16)>) {
    let slot = field.cast.workers[0];
    let mut carrying = carries(&field.game, &field.cast, 0);
    let mut due = None;
    let mut deposits = Vec::new();
    let (mut walk, mut walked) = (Vec::new(), Vec::new());
    while field.game.frame < until {
        if carrying && due == Some(field.game.frame) {
            field.step(&[Action::Return { worker: 0 }]);
        } else {
            field.step(&[]);
        }
        let now = carries(&field.game, &field.cast, 0);
        if now && !carrying {
            due = press().map(|after| field.game.frame + after);
            walk.clear();
        }
        if now || carrying {
            let p = field.game.units[slot].flingy.position;
            walk.push((p.x as u16, p.y as u16));
        }
        if carrying && !now {
            deposits.push(Deposit {
                frame: field.game.frame,
                worker: 0,
                total: field.gathered(),
            });
            walked.clone_from(&walk);
        }
        carrying = now;
    }
    (deposits, walked)
}

/// A worker on its way to its patch, and how the moments to press at were found to do.
struct Trial {
    from: Option<(u16, u16)>,
    sent: Field,
    play: Field,
    walk_alone: Vec<(u16, u16)>,
    /// The rate of each moment in the first look, once it was looked at.
    looked: Vec<Option<f64>>,
}

impl Trial {
    /// The worker of `field`, which is at its start, sent to patch `patch` from `from`. `None` if it
    /// can't stop there, or hands nothing in.
    fn new(field: &Field, patch: u16, from: Option<(u16, u16)>) -> Option<Self> {
        let mut sent = field.clone();
        let straight = || {
            let below = below_town_hall(field);
            below.get(below.len() / 2).copied()
        };
        match from.or_else(straight) {
            Some(to) => {
                let stopped = send_from(&mut sent, patch, to);
                if from.is_some() && !stopped {
                    return None;
                }
            }
            None => sent.step(&[Action::Gather { worker: 0, patch }]),
        }
        let mut play = sent.clone();
        let until = play.game.frame + 2 * SETTLE;
        let (_, walk_alone) = play_returning(&mut play, until, || None);
        (!walk_alone.is_empty()).then(|| Self {
            from,
            sent,
            play,
            looked: vec![None; walk_alone.len()],
            walk_alone,
        })
    }

    /// The rate with presses aimed for `acts` with the hand of `seed`, over the second of `frames`
    /// after the first of them.
    fn timed(&mut self, acts: u32, seed: u32, frames: (u32, u32)) -> Option<PatchRate> {
        self.play.copy_from(&self.sent);
        let from = self.play.game.frame + frames.0;
        let mut hand = Hand::new(seed);
        let (deposits, _) =
            play_returning(&mut self.play, from + frames.1, || Some(hand.press(acts)));
        let first = deposits.partition_point(|d| d.frame < from);
        rate(&deposits[first..])
    }

    /// The moments there are: from that of a press made at the pickup to the end of the walk.
    fn moments(&self) -> std::ops::Range<u32> {
        LAG..self.looked.len() as u32
    }

    /// What the first look gives for `acts`: the mean of it and the moments beside it.
    fn look(&mut self, acts: u32) -> f64 {
        let moments = self.moments();
        let beside = acts.saturating_sub(1).max(moments.start)..(acts + 2).min(moments.end);
        let count = beside.len() as f64;
        let mut sum = 0.0;
        for acts in beside {
            let known = self.looked[acts as usize];
            sum += known.unwrap_or_else(|| {
                let rate = self.timed(acts, acts + 1, LOOK);
                let rate = rate.map_or(0.0, |r| r.per_minute);
                self.looked[acts as usize] = Some(rate);
                rate
            });
        }
        sum / count
    }

    /// The moments to time properly, best first: none if no moment comes near to `enough`.
    fn candidates(&mut self, enough: f64) -> Vec<u32> {
        let mut found: Vec<(f64, u32)> = (EARLIEST..self.moments().end)
            .map(|acts| (self.look(acts), acts))
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        found.truncate(KEPT);
        if found.first().is_none_or(|x| x.0 < enough - CLOSE) {
            return Vec::new();
        }
        found.into_iter().map(|(_, acts)| acts).collect()
    }

    fn per_minute(&mut self, acts: u32) -> Option<f64> {
        let rates = (1..=RUNS).map(|seed| Some(self.timed(acts, seed, LONG)?.per_minute));
        let sum: f64 = rates.sum::<Option<f64>>()?;
        Some(sum / f64::from(RUNS))
    }

    /// The result of pressing at `acts`, which brings in `per_minute` against `best` without.
    fn result(mut self, acts: u32, per_minute: f64, best: f64) -> TimedReturn {
        let half = f64::midpoint(per_minute, best);
        let moments = self.moments();
        let mut window = (acts, acts);
        while window.0 > moments.start && self.look(window.0 - 1) >= half {
            window.0 -= 1;
        }
        while window.1 + 1 < moments.end && self.look(window.1 + 1) >= half {
            window.1 += 1;
        }
        self.play.copy_from(&self.sent);
        let until = self.play.game.frame + 2 * SETTLE;
        let (_, walk) = play_returning(&mut self.play, until, || Some(acts));
        TimedReturn {
            per_minute,
            from: self.from,
            acts,
            window,
            walk,
            walk_alone: self.walk_alone,
        }
    }
}

/// What a worker on patch `patch` brings in with a Return Cargo on every trip, from `field` at its
/// start with one worker, where that gains at least [`GAIN`] over `best`. That and `spots` are the
/// patch's [`crate::best::BestRate::best`] and [`crate::best::BestRate::spots`].
pub fn timed_return(
    field: &Field,
    patch: u16,
    best: f64,
    spots: &[(u16, u16)],
) -> Option<TimedReturn> {
    let spot = spots.get(spots.len() / 2).copied();
    let mut found: Option<(Trial, u32, f64)> = None;
    for from in [None].into_iter().chain(spot.map(Some)) {
        let Some(mut trial) = Trial::new(field, patch, from) else {
            continue;
        };
        let mut fastest: Option<(u32, f64)> = None;
        for acts in trial.candidates(best + GAIN) {
            if let Some(rate) = trial.per_minute(acts)
                && fastest.is_none_or(|(_, x)| rate > x)
            {
                fastest = Some((acts, rate));
            }
        }
        if let Some((acts, rate)) = fastest
            && found.as_ref().is_none_or(|x| rate > x.2)
        {
            found = Some((trial, acts, rate));
        }
    }
    let (trial, acts, rate) = found.filter(|x| x.2 >= best + GAIN)?;
    Some(trial.result(acts, rate, best))
}

/// [`timed_return`] with the worker sent from `from` and the presses aimed for `acts` alone.
///
/// Given those of a result, with the same `best`, this returns that result.
pub fn timed_return_from(
    field: &Field,
    patch: u16,
    best: f64,
    from: Option<(u16, u16)>,
    acts: u32,
) -> Option<TimedReturn> {
    let mut trial = Trial::new(field, patch, from)?;
    if acts < EARLIEST || !trial.moments().contains(&acts) {
        return None;
    }
    let rate = trial.per_minute(acts)?;
    (rate >= best + GAIN).then(|| trial.result(acts, rate, best))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presses_are_up_to_loose_frames_early_or_late_and_even() {
        let mut hand = Hand::new(1);
        let mut counts = [0; 2 * LOOSE as usize + 1];
        for _ in 0..7000 {
            counts[(hand.press(20) - (20 - LOOSE)) as usize] += 1;
        }
        assert!(
            counts.iter().all(|&x| (850..1150).contains(&x)),
            "{counts:?}"
        );
    }
}
