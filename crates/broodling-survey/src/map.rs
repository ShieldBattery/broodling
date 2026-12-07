//! A map file as the survey uses it: the raw `CHK`, the sections a game starts from, the
//! terrain built once and shared by every game played on it, and the map's bases.

use std::sync::Arc;

use broodling_core::setup::{MapSetup, MapUnit};
use broodling_core::terrain::Terrain;
use broodling_rules::generated::units;

/// The start location entry of `UNIT`.
pub const START_LOCATION: u16 = 0xd6;
/// The Vespene Geyser.
pub const GEYSER: u16 = 0xbc;

/// Whether a unit type is one of the three mineral fields.
pub const fn is_mineral_field(unit_type: u16) -> bool {
    matches!(unit_type, 0xb0..=0xb2)
}

/// Why a survey could not be made.
#[derive(Debug)]
pub enum SurveyError {
    /// The map file could not be read.
    Map(String),
    /// A base could not be put in play as asked.
    Field(String),
}

impl std::fmt::Display for SurveyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Map(e) | Self::Field(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for SurveyError {}

/// A place to mine from: where the town hall stands and the resources worked from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    /// The town hall's center, in pixels.
    pub depot: (u16, u16),
    /// The start location's index among the map's, for a base that is one.
    pub start: Option<u8>,
    /// The mineral fields' centers, nearest the town hall first.
    pub minerals: Vec<(u16, u16)>,
    /// The geysers' centers.
    pub geysers: Vec<(u16, u16)>,
}

/// A map read for surveying.
#[derive(Clone, Debug)]
pub struct SurveyMap {
    pub(crate) chk: Vec<u8>,
    pub setup: MapSetup,
    pub terrain: Arc<Terrain>,
}

impl SurveyMap {
    /// From a map file's bytes (`.scm` or `.scx`).
    pub fn from_map_file(bytes: &[u8]) -> Result<Self, SurveyError> {
        let mut chk = Vec::new();
        broodmap::extract_chk_from_map_with(bytes, None, None, &Default::default(), |b| {
            chk.extend_from_slice(b)
        })
        .map_err(|e| SurveyError::Map(e.to_string()))?;
        Self::from_chk(chk)
    }

    /// From a map's raw `CHK`.
    pub fn from_chk(chk: Vec<u8>) -> Result<Self, SurveyError> {
        let setup = broodling_load::read_map(&chk).map_err(|e| SurveyError::Map(e.to_string()))?;
        let terrain =
            Terrain::build(&(&setup).into()).map_err(|e| SurveyError::Map(format!("{e:?}")))?;
        Ok(Self {
            chk,
            setup,
            terrain: Arc::new(terrain),
        })
    }

    /// The map's start locations, in file order.
    pub fn start_locations(&self) -> impl Iterator<Item = &MapUnit> {
        self.setup
            .units
            .iter()
            .filter(|u| u.unit_id == START_LOCATION)
    }

    /// The units a melee game on the map would hold before any player's: the resources, whoever
    /// the file says owns them, and the neutral player's other units, less those the starting
    /// town halls clear with every start location in play.
    pub fn neutral_units(&self) -> impl Iterator<Item = &MapUnit> {
        let starts: Vec<&MapUnit> = self.start_locations().collect();
        self.setup.units.iter().filter(move |u| {
            u.unit_id != START_LOCATION
                && (u.owner == 11 || is_mineral_field(u.unit_id) || u.unit_id == GEYSER)
                && !starts.iter().any(|s| clears(s, u))
        })
    }
}

/// Whether the town hall a melee game starts on start location `s` removes `u`
/// (`placement.md` 1.9): `u`'s box meets the rectangle the hall is placed in, `(sx - 64) & !31`
/// to 127 pixels right of it and `(sy - 48) & !31` to 95 below, edges inclusive. Every race's
/// town hall is 128 by 96.
fn clears(s: &MapUnit, u: &MapUnit) -> bool {
    let left = i32::from(s.x.wrapping_sub(64) & 0xffe0);
    let top = i32::from(s.y.wrapping_sub(48) & 0xffe0);
    let [l, t, r, b] = units::BOUNDS[usize::from(u.unit_id)].map(i32::from);
    let (x, y) = (i32::from(u.x), i32::from(u.y));
    x - l <= left + 127 && x + r >= left && y - t <= top + 95 && y + b >= top
}

/// The squared distance between two pixel positions.
pub fn distance_squared(a: (u16, u16), b: (u16, u16)) -> u64 {
    let dx = u64::from(a.0.abs_diff(b.0));
    let dy = u64::from(a.1.abs_diff(b.1));
    dx * dx + dy * dy
}
