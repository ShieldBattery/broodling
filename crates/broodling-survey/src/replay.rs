//! A replay of one measurement, to watch the game play it.

use crate::boost::Legs;
use crate::field::{self, Field, Race};
use crate::map::SurveyMap;
use crate::mining::{Boost, PatchRate, patch_rate, play};
use crate::setup::{setup, setup_run};

/// What a replay is of.
#[derive(Debug, PartialEq)]
pub enum Subject {
    /// One worker on one patch (from 0), with the commands the search finds for the boost.
    Patch(u16, Boost),
    /// One worker on one patch (from 0) with its setup: first moved to the point the setup
    /// found, where it found one, then sent to the patch.
    Setup(u16),
    /// This many workers sent to mine and left alone.
    Workers(usize),
}

/// A replay that was written and checked.
#[derive(Debug)]
pub struct Replayed {
    /// The replay file.
    pub bytes: Vec<u8>,
    /// What was played, such as `2 workers`.
    pub what: String,
    /// Frames the game ran.
    pub frames: u32,
    /// Minerals gathered over them.
    pub minerals: u32,
}

impl Replayed {
    /// A line about the replay, such as `9 workers, 5001 frames, 640 minerals gathered`.
    pub fn summary(&self) -> String {
        format!(
            "{}, {} frames, {} minerals gathered",
            self.what, self.frames, self.minerals
        )
    }
}

const fn legs(boost: Boost) -> Legs {
    match boost {
        Boost::None => Legs::NONE,
        Boost::ReturnCargo => Legs::RETURN,
        Boost::Both => Legs::BOTH,
    }
}

/// Plays `subject` at the map's base `base` (from 0) for `race` and writes it as a replay.
/// `frames` is how long [`Subject::Workers`] plays; a patch plays as long as it is timed. The
/// replay is played back before it is returned, and an error says if it does not gather what the
/// field did.
pub fn replay(
    map: &SurveyMap,
    base: usize,
    race: Race,
    subject: &Subject,
    frames: u32,
) -> Result<Replayed, String> {
    let bases = map.bases();
    let base = bases
        .get(base)
        .ok_or_else(|| format!("the map has {} bases, not {}", bases.len(), base + 1))?;
    let seed = 1;
    let patch_field = |patch: u16| {
        if usize::from(patch) >= base.minerals.len() {
            return Err(format!("the base has {} patches", base.minerals.len()));
        }
        map.field(base, race, 1, seed).map_err(|e| e.to_string())
    };
    let rate = |rate: Option<PatchRate>| {
        rate.map_or("no two deposits".to_owned(), |r| {
            format!(
                "{:.1} frames a trip, {:.1} minerals a minute",
                r.frames_per_trip, r.per_minute
            )
        })
    };
    let (played, what): (Field, String) = match *subject {
        Subject::Patch(patch, boost) => {
            let field = patch_field(patch)?;
            let (r, played) = patch_rate(&field, patch, legs(boost));
            (played, rate(r))
        }
        Subject::Setup(patch) => {
            let field = patch_field(patch)?;
            let (plain, played) = patch_rate(&field, patch, Legs::NONE);
            match plain.map(|plain| setup(&field, patch, plain).move_to) {
                Some(Some(to)) => {
                    let (r, played) = setup_run(&field, patch, to);
                    (
                        played,
                        format!("moved to {},{} first: {}", to.0, to.1, rate(r)),
                    )
                }
                _ => (played, format!("no move helps: {}", rate(plain))),
            }
        }
        Subject::Workers(workers) => {
            let mut field = map
                .field(base, race, workers, seed)
                .map_err(|e| e.to_string())?;
            field.send_all();
            let until = field.game.frame + frames;
            play(&mut field, until);
            (field, format!("{workers} workers"))
        }
    };
    let bytes = played.replay(map).map_err(|e| e.to_string())?;
    let replayed = field::replay_gathers(&bytes).map_err(|e| e.to_string())?;
    let played_gathers = (played.gathered(), played.gathered_gas());
    if replayed != played_gathers {
        return Err(format!(
            "the replay gathers {replayed:?} (minerals, gas) but the field gathered \
             {played_gathers:?}: it was not written"
        ));
    }
    Ok(Replayed {
        bytes,
        what,
        frames: played.game.frame,
        minerals: played_gathers.0,
    })
}
