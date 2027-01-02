//! Where one building has the workers on a geyser bring in more.
//!
//! On many bases the workers on gas don't walk the shortest way between the geyser and the town
//! hall, and three of them bring in less than they could. A building in the right place puts them
//! on another way and wins most of that back. Only a few places do, next to others that make it
//! worse, so a building is put in every place near the two and each is played.
//!
//! A building can also stand in the way of the workers on minerals. A place where it does is no
//! good.

use broodling_core::terrain::flags::bit;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

use crate::best::straight_rate;
use crate::field::Race;
use crate::map::{Base, SurveyError, SurveyMap, distance_squared};
use crate::mining::{FRAMES_PER_MINUTE, gas_income};
use crate::standing::Placed;
use crate::survey::{Options, SETTLE, WINDOW, first_seed};

/// How many workers are on the geyser.
pub const WORKERS: usize = 3;
/// A building has to gain more than this to be worth it, in gas a minute.
pub const GAIN: f64 = 4.0;
/// The most that all the base's patches together may lose to it, in minerals a minute, each with
/// one worker sent straight to it.
pub const MINERALS_LOST: f64 = 1.0;

/// The gas of one trip.
const LOAD: f64 = 8.0;
/// Gains no further apart than this, in gas a minute, are one gain: a trip more or less falls
/// within the frames counted.
const SAME: f64 = LOAD * FRAMES_PER_MINUTE / WINDOW as f64;
/// How many tiles past the geyser's center and the town hall's the places reach, to each side.
const REACH: i32 = 6;

/// A place for a building, and what the geyser gives with it there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GasSpot {
    /// The building's center, in pixels.
    pub pos: (u16, u16),
    /// In gas a minute of game time at Fastest.
    pub per_minute: f64,
}

impl Race {
    /// The unit type of the building that is put beside a geyser: the cheapest the race can place
    /// there early.
    pub const fn gas_spot_building(self) -> u16 {
        match self {
            Self::Terran => 0x6d,
            Self::Protoss => 0x9c,
            Self::Zerg => 0x8f,
        }
    }
}

/// The tiles under a building or a resource: left, top, right and bottom, the last two exclusive.
fn footprint(unit_id: u16, (x, y): (u16, u16)) -> [i32; 4] {
    let [w, h] = units::PLACEBOX_SIZE[usize::from(unit_id)].map(|x| i32::from(x) / 32);
    let left = (i32::from(x) - w * 16).div_euclid(32);
    let top = (i32::from(y) - h * 16).div_euclid(32);
    [left, top, left + w, top + h]
}

/// The centers of the places near `base`'s geyser `of_geyser` and its town hall where a building
/// of type `building` fits between the ground and what stands there. Creep isn't looked at.
fn places(map: &SurveyMap, base: &Base, of_geyser: (u16, u16), building: u16) -> Vec<(u16, u16)> {
    let (width, height) = (
        i32::from(map.terrain.width()),
        i32::from(map.terrain.height()),
    );
    let flags = map.terrain.tile_flags();
    let mut taken = vec![footprint(Race::Terran.depot(), base.depot)];
    let fixed = special_ability::BUILDING | special_ability::RESOURCE_CONTAINER;
    taken.extend(
        map.neutral_units()
            .filter(|u| units::SPECIAL_ABILITY_FLAGS[usize::from(u.unit_id)] & fixed != 0)
            .map(|u| footprint(u.unit_id, (u.x, u.y))),
    );
    let fits = |[l, t, r, b]: [i32; 4]| {
        let is_open = |x: i32, y: i32| {
            flags[(y * width + x) as usize] & (bit::UNBUILDABLE | bit::PARTIALLY_WALKABLE) == 0
        };
        0 <= l
            && 0 <= t
            && r <= width
            && b <= height
            && (t..b).all(|y| (l..r).all(|x| is_open(x, y)))
            && !taken
                .iter()
                .any(|o| l < o[2] && o[0] < r && t < o[3] && o[1] < b)
    };
    let [w, h] = units::PLACEBOX_SIZE[usize::from(building)].map(i32::from);
    let tile = |(x, y): (u16, u16)| (i32::from(x) / 32, i32::from(y) / 32);
    let ((gx, gy), (hx, hy)) = (tile(of_geyser), tile(base.depot));
    let mut out = Vec::new();
    for t in gy.min(hy) - REACH..=gy.max(hy) + REACH {
        for l in gx.min(hx) - REACH..=gx.max(hx) + REACH {
            if fits([l, t, l + w / 32, t + h / 32]) {
                out.push(((l * 32 + w / 2) as u16, (t * 32 + h / 2) as u16));
            }
        }
    }
    out
}

/// What one worker alone on each of `base`'s patches brings in, sent straight, all together.
fn minerals(map: &SurveyMap, base: &Base, race: Race, seed: u32) -> Result<f64, SurveyError> {
    let field = map.field(base, race, 1, seed)?;
    let patches = 0..base.minerals.len() as u16;
    Ok(patches.filter_map(|x| straight_rate(&field, x)).sum())
}

/// Every place where one building ([`Race::gas_spot_building`]) has three workers on `base`'s
/// geyser `geyser` (an index into [`Base::geysers`]) bring in more than [`GAIN`] over what they do
/// without it, and leaves the base's minerals as they are. The best place is first; of places with
/// the same gain, the one nearest the geyser is.
///
/// `map` is the base [alone](SurveyMap::alone), as its other rates are measured. A place's gas is
/// what [`crate::survey::geyser_income`] gives once the building stands there. Whether the game
/// lets a player build there is for the game to say: this knows nothing of creep, or of units that
/// move.
pub fn gas_spots(
    map: &SurveyMap,
    base: &Base,
    race: Race,
    geyser: u16,
) -> Result<Vec<GasSpot>, SurveyError> {
    let seed = first_seed(&Options::default().seeds);
    let gas = |map: &SurveyMap| {
        gas_income(map, base, race, geyser, WORKERS, seed, (SETTLE, WINDOW)).map(|x| x.per_minute)
    };
    let unit_id = race.gas_spot_building();
    let built = |pos| map.alone_with(Placed { unit_id, pos });

    let of_geyser = base.geysers[usize::from(geyser)];
    let now = gas(map)?;
    // A building that leaves the workers no room to stand in gives an error.
    let mut left: Vec<GasSpot> = places(map, base, of_geyser, unit_id)
        .into_iter()
        .filter_map(|pos| {
            let per_minute = gas(&built(pos)).ok()?;
            Some(GasSpot { pos, per_minute })
        })
        .filter(|x| x.per_minute > now + GAIN)
        .collect();
    if left.is_empty() {
        return Ok(left);
    }
    let needed = minerals(map, base, race, seed)? - MINERALS_LOST;
    left.retain(|x| minerals(&built(x.pos), base, race, seed).is_ok_and(|x| x >= needed));

    left.sort_by(|a, b| b.per_minute.total_cmp(&a.per_minute));
    let mut spots = Vec::new();
    while let Some(best) = left.first() {
        let least = best.per_minute - SAME;
        let rest = left.split_off(left.partition_point(|x| x.per_minute >= least));
        left.sort_by_key(|x| (distance_squared(x.pos, of_geyser), x.pos));
        spots.append(&mut left);
        left = rest;
    }
    Ok(spots)
}
