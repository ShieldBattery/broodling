//! The measurements: how long a worker's trip to each patch takes, and what a base brings in
//! with a given number of workers.

use crate::boost::{BEAM, Legs, carries, search};
use crate::field::{ACTIONS_PER_FRAME, Action, Field, Race};
use crate::map::{Base, SurveyError, SurveyMap};
use crate::setup::{Setup, setup};

/// Frames in a minute of game time at the Fastest speed, 42 ms a frame.
pub const FRAMES_PER_MINUTE: f64 = 60_000.0 / 42.0;

/// Frames a worker is given to settle into its trips before they are timed.
pub const SETTLE: u32 = 600;
/// Frames the trips are timed over: twenty of the periods on which the game restarts every
/// unit's order gate (`kernel.md` 3.7), which shift a trip by a few frames.
pub(crate) const TIMED: u32 = 3000;

/// A worker handing in its cargo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deposit {
    /// The frame counter after the step that made the deposit.
    pub frame: u32,
    pub worker: u16,
    /// The minerals gathered since the start, this deposit included.
    pub total: u32,
}

/// Plays `field` until its frame counter reads `until`, giving its planned commands, and
/// returns every deposit made.
pub fn play(field: &mut Field, until: u32) -> Vec<Deposit> {
    let workers = field.cast.workers.len() as u16;
    let mut carrying: Vec<bool> = (0..workers)
        .map(|w| carries(&field.game, &field.cast, w))
        .collect();
    let mut deposits = Vec::new();
    while field.game.frame < until {
        field.advance();
        for worker in 0..workers {
            let c = carries(&field.game, &field.cast, worker);
            if !c && carrying[usize::from(worker)] {
                deposits.push(Deposit {
                    frame: field.game.frame,
                    worker,
                    total: field.gathered(),
                });
            }
            carrying[usize::from(worker)] = c;
        }
    }
    deposits
}

/// One worker alone on one patch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PatchRate {
    /// The trips timed.
    pub trips: u32,
    /// Frames from one deposit to the next, on average.
    pub frames_per_trip: f64,
    /// Minerals a minute of game time at Fastest.
    pub per_minute: f64,
}

/// The rate of the trips between the first and last of `deposits`.
pub(crate) fn rate(deposits: &[Deposit]) -> Option<PatchRate> {
    let (first, last) = (deposits.first()?, deposits.last()?);
    let trips = deposits.len() as u32 - 1;
    if trips == 0 {
        return None;
    }
    let frames = f64::from(last.frame - first.frame);
    Some(PatchRate {
        trips,
        frames_per_trip: frames / f64::from(trips),
        per_minute: f64::from(last.total - first.total) * FRAMES_PER_MINUTE / frames,
    })
}

/// Times one worker alone on patch `patch`, from `field` at its start with one worker, given
/// the commands the search finds for `legs`. Returns the rate and the field as played.
pub fn patch_rate(field: &Field, patch: u16, legs: Legs) -> (Option<PatchRate>, Field) {
    let mut field = field.clone();
    field.step(&[Action::Gather { worker: 0, patch }]);
    timed(field, legs)
}

/// Times the field's one worker from the frame after it was sent to its patch: its trips over
/// `TIMED` frames after [`SETTLE`], given the commands the search finds for `legs`. Returns
/// the rate and the field as played.
pub fn timed(mut field: Field, legs: Legs) -> (Option<PatchRate>, Field) {
    let (rate, _) = timed_deposits(&mut field, legs);
    (rate, field)
}

/// [`timed`], playing `field` itself, with every deposit made from the frame the worker was sent
/// on, those before the timed frames among them.
pub(crate) fn timed_deposits(field: &mut Field, legs: Legs) -> (Option<PatchRate>, Vec<Deposit>) {
    let from = field.game.frame + SETTLE;
    let until = from + TIMED;
    if legs != Legs::NONE {
        let commands = search(field, 0, until, legs, BEAM);
        field.plan(commands);
    }
    let deposits = play(field, until);
    let first = deposits.partition_point(|d| d.frame < from);
    (rate(&deposits[first..]), deposits)
}

/// One patch's rates: the worker left alone, first moved beside the patch, and given the
/// commands the search finds.
#[derive(Clone, Debug, PartialEq)]
pub struct PatchRates {
    /// No commands after the first right click.
    pub plain: PatchRate,
    /// A Return Cargo on the way back where it helps.
    pub return_cargo: Option<PatchRate>,
    /// That, and a right click on the patch on the way out where it helps.
    pub both: Option<PatchRate>,
    /// The worker first moved to a spot beside the patch where that puts it on a faster path,
    /// and no command after the right click.
    pub setup: Option<Setup>,
}

/// How far the search goes for a patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boost {
    /// The worker left alone only.
    None,
    /// And with Return Cargo.
    ReturnCargo,
    /// And with commands on both legs, which takes several times longer.
    Both,
}

/// Times one worker alone on patch `patch` each way `boost` asks, and with the setup
/// ([`crate::setup`]) if `with_setup`, from `field` at its start with one worker; `None` if
/// the worker makes no two deposits in the timed frames.
///
/// The search is a floor on what commands can gain, so a searched rate is never given below
/// the rate with fewer commands: where the search finds nothing better, the rate is that one.
/// The setup's rate is likewise never below the plain one.
pub fn patch_rates(
    field: &Field,
    patch: u16,
    boost: Boost,
    with_setup: bool,
) -> Option<PatchRates> {
    let faster = |a: PatchRate, b: Option<PatchRate>| match b {
        Some(b) if b.frames_per_trip < a.frames_per_trip => b,
        _ => a,
    };
    let plain = patch_rate(field, patch, Legs::NONE).0?;
    let return_cargo =
        (boost != Boost::None).then(|| faster(plain, patch_rate(field, patch, Legs::RETURN).0));
    let both = match (boost, return_cargo) {
        (Boost::Both, Some(r)) => Some(faster(r, patch_rate(field, patch, Legs::BOTH).0)),
        _ => None,
    };
    Some(PatchRates {
        plain,
        return_cargo,
        both,
        setup: with_setup.then(|| setup(field, patch, plain)),
    })
}

/// What a number of workers bring in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Income {
    pub workers: usize,
    /// Minerals (or gas) a minute of game time at Fastest, over the measured window.
    pub per_minute: f64,
}

/// The income of `workers` workers at `base`, each sent to a patch in turn and then left
/// alone: the minerals of `window` frames after `settle` frames.
pub fn income(
    map: &SurveyMap,
    base: &Base,
    race: Race,
    workers: usize,
    seed: u32,
    (settle, window): (u32, u32),
) -> Result<Income, SurveyError> {
    let mut field = map.field(base, race, workers, seed)?;
    field.send_all();
    let from = field.game.frame + settle;
    play(&mut field, from);
    let before = field.gathered();
    play(&mut field, from + window);
    let gathered = field.gathered() - before;
    Ok(Income {
        workers,
        per_minute: f64::from(gathered) * FRAMES_PER_MINUTE / f64::from(window),
    })
}

/// The gas `workers` workers bring in from the base's geyser `geyser` (an index into
/// [`Base::geysers`]) with the race's gas building on it, all sent there and left alone: the
/// gas of `window` frames after `settle` frames.
pub fn gas_income(
    map: &SurveyMap,
    base: &Base,
    race: Race,
    geyser: u16,
    workers: usize,
    seed: u32,
    (settle, window): (u32, u32),
) -> Result<Income, SurveyError> {
    let mut field = map.field_with_gas(base, race, workers, seed)?;
    let actions: Vec<Action> = (0..workers as u16)
        .map(|worker| Action::GatherGas {
            worker,
            gas: geyser,
        })
        .collect();
    for batch in actions.chunks(ACTIONS_PER_FRAME) {
        field.step(batch);
    }
    let from = field.game.frame + settle;
    play(&mut field, from);
    let before = field.gathered_gas();
    play(&mut field, from + window);
    let gathered = field.gathered_gas() - before;
    Ok(Income {
        workers,
        per_minute: f64::from(gathered) * FRAMES_PER_MINUTE / f64::from(window),
    })
}
