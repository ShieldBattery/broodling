//! A map file as the survey uses it: the raw `CHK`, the sections a game starts from, the
//! terrain built once and shared by every game played on it, and the map's bases.

use std::sync::Arc;

use broodling_core::setup::{MapSetup, MapUnit};
use broodling_core::terrain::Terrain;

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
    /// the file says owns them, and the neutral player's other units.
    pub fn neutral_units(&self) -> impl Iterator<Item = &MapUnit> {
        self.setup.units.iter().filter(|u| {
            u.unit_id != START_LOCATION
                && (u.owner == 11 || is_mineral_field(u.unit_id) || u.unit_id == GEYSER)
        })
    }

    /// The base at each start location: the resources within `reach` pixels of it.
    pub fn start_bases(&self, reach: u32) -> Vec<Base> {
        self.start_locations()
            .enumerate()
            .map(|(i, s)| {
                let near = |u: &&MapUnit| {
                    distance_squared((s.x, s.y), (u.x, u.y)) <= u64::from(reach).pow(2)
                };
                let mut minerals: Vec<_> = self
                    .neutral_units()
                    .filter(|u| is_mineral_field(u.unit_id))
                    .filter(near)
                    .map(|u| (u.x, u.y))
                    .collect();
                minerals.sort_by_key(|&m| (distance_squared((s.x, s.y), m), m));
                let geysers = self
                    .neutral_units()
                    .filter(|u| u.unit_id == GEYSER)
                    .filter(near)
                    .map(|u| (u.x, u.y))
                    .collect();
                Base {
                    depot: (s.x, s.y),
                    start: Some(i as u8),
                    minerals,
                    geysers,
                }
            })
            .collect()
    }
}

/// The squared distance between two pixel positions.
pub fn distance_squared(a: (u16, u16), b: (u16, u16)) -> u64 {
    let dx = u64::from(a.0.abs_diff(b.0));
    let dy = u64::from(a.1.abs_diff(b.1));
    dx * dx + dy * dy
}
