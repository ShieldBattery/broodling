//! The plain Rust behind the bindings: every function takes and returns ordinary values and
//! reports a failure as a `String`, so it can be tested natively.

use std::borrow::Cow;

use broodling_survey::best::{best_rate, best_rate_from};
use broodling_survey::gas_spots::gas_spots;
use broodling_survey::json;
use broodling_survey::map::{Base, SurveyMap};
use broodling_survey::mining::{Boost, PatchRates};
use broodling_survey::replay::{self, Subject};
use broodling_survey::survey::{
    BaseSurvey, Options, base_name, geyser_income, mean_income, patch_field, worker_counts,
};
use broodling_survey::timed_return::{timed_return, timed_return_from};
use broodling_survey::{Field, Placed, Race, Standing};

/// The largest minimap scale the renderer draws.
const MAX_MINIMAP_SCALE: u32 = 16;

/// A map's minimap image, RGBA, row by row.
pub struct MinimapImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A map read for surveying, and the most recent one-worker field patches were timed on.
pub struct Session {
    file: Vec<u8>,
    map: SurveyMap,
    bases: Vec<Base>,
    /// The field of the last patch call, with the base and race it is for and whether it is of the
    /// base alone.
    patch_field: Option<((usize, Race, bool), Field)>,
}

/// A race by the name the API uses.
pub fn parse_race(name: &str) -> Result<Race, String> {
    match name {
        "terran" => Ok(Race::Terran),
        "protoss" => Ok(Race::Protoss),
        "zerg" => Ok(Race::Zerg),
        _ => Err(format!("unknown race {name:?} (terran, protoss or zerg)")),
    }
}

/// A boost by the name the API uses.
pub fn parse_boost(name: &str) -> Result<Boost, String> {
    match name {
        "none" => Ok(Boost::None),
        "return" => Ok(Boost::ReturnCargo),
        "both" => Ok(Boost::Both),
        _ => Err(format!("unknown boost {name:?} (none, return or both)")),
    }
}

fn index(what: &str, value: u32, count: usize) -> Result<usize, String> {
    match usize::try_from(value) {
        Ok(i) if i < count => Ok(i),
        _ => Err(format!(
            "{what} {value} is out of range: there are {count}, counting from 0"
        )),
    }
}

fn worker_count(workers: u32) -> Result<usize, String> {
    match usize::try_from(workers) {
        Ok(n) if n > 0 && n <= usize::from(u16::MAX) => Ok(n),
        _ => Err(format!("{workers} workers is not a count of workers")),
    }
}

/// Points given as x and y by turns.
fn spot_list(flat: &[u16]) -> Result<Vec<(u16, u16)>, String> {
    let (pairs, rest) = flat.as_chunks::<2>();
    match rest {
        [] => Ok(pairs.iter().map(|&[x, y]| (x, y)).collect()),
        _ => Err(format!("{} numbers are not x and y by turns", flat.len())),
    }
}

/// How many types of units there are.
const UNIT_TYPES: u16 = 228;

/// Units given as type, x and y by turns.
fn placed_list(flat: &[u16]) -> Result<Vec<Placed>, String> {
    let (units, rest) = flat.as_chunks::<3>();
    if !rest.is_empty() {
        return Err(format!(
            "{} numbers are not type, x and y by turns",
            flat.len()
        ));
    }
    units
        .iter()
        .map(|&[unit_id, x, y]| match unit_id < UNIT_TYPES {
            true => Ok(Placed {
                unit_id,
                pos: (x, y),
            }),
            false => Err(format!("{unit_id} is not a type of unit")),
        })
        .collect()
}

impl Session {
    /// Reads a map file (`.scm` or `.scx`).
    pub fn new(file: &[u8]) -> Result<Self, String> {
        let map = SurveyMap::from_map_file(file).map_err(|e| format!("not a readable map: {e}"))?;
        let bases = map.bases();
        Ok(Self {
            file: file.to_vec(),
            map,
            bases,
            patch_field: None,
        })
    }

    /// The same map as it stands in a running game: without `gone`, with `added`, and with
    /// `town_halls`, each given as type, x and y by turns.
    pub fn as_it_stands(
        &self,
        gone: &[u16],
        added: &[u16],
        town_halls: &[u16],
    ) -> Result<Self, String> {
        let (map, bases) = self.map.as_it_stands(&Standing {
            gone: &placed_list(gone)?,
            added: &placed_list(added)?,
            town_halls: &placed_list(town_halls)?,
        });
        Ok(Self {
            file: self.file.clone(),
            map,
            bases,
            patch_field: None,
        })
    }

    /// The map's size in tiles.
    pub fn size_tiles(&self) -> (u16, u16) {
        (self.map.setup.width, self.map.setup.height)
    }

    fn base(&self, base: u32) -> Result<&Base, String> {
        Ok(&self.bases[index("base", base, self.bases.len())?])
    }

    /// Every base as a JSON object (the survey JSON's base, with no races), then the worker
    /// counts of its income curve (`workers`) and of its gas curve (`gas_workers`).
    pub fn bases_json(&self) -> String {
        let (width, height) = (
            u32::from(self.map.setup.width) * 32,
            u32::from(self.map.setup.height) * 32,
        );
        let gas_workers = Options::default().gas_workers;
        let number_list = |counts: &[usize]| json::list(counts.iter().map(usize::to_string));
        json::list(self.bases.iter().enumerate().map(|(i, base)| {
            let entry = BaseSurvey {
                number: i + 1,
                name: base_name(base, i, width, height),
                base: base.clone(),
                races: Vec::new(),
            };
            let workers = worker_counts(base.minerals.len(), None);
            format!(
                "{{{},\"races\":[],\"workers\":{},\"gas_workers\":{}}}",
                json::base_members(&entry),
                number_list(&workers),
                number_list(&gas_workers),
            )
        }))
    }

    /// The map's minimap, scaled up by `scale` (1 to 16).
    pub fn minimap(&self, scale: u32) -> Result<MinimapImage, String> {
        self.image(scale, broodmap_render::MinimapOptions::default())
    }

    /// The minimap's terrain alone: no units, resources or start locations.
    pub fn terrain(&self, scale: u32) -> Result<MinimapImage, String> {
        let bare = broodmap_render::MinimapOptions {
            show_units: false,
            show_resources: false,
            start_locations: broodmap_render::StartLocations::Hidden,
            ..Default::default()
        };
        self.image(scale, bare)
    }

    fn image(
        &self,
        scale: u32,
        options: broodmap_render::MinimapOptions,
    ) -> Result<MinimapImage, String> {
        if !(1..=MAX_MINIMAP_SCALE).contains(&scale) {
            return Err(format!(
                "minimap scale {scale} is not between 1 and {MAX_MINIMAP_SCALE}"
            ));
        }
        let (chk, _mpq) = broodmap::extract_chk_from_map_with_limits(
            &self.file,
            None,
            None,
            &broodmap::ResourceLimits::default(),
        )
        .map_err(|e| format!("not a readable map: {e}"))?;
        let options = broodmap_render::MinimapOptions { scale, ..options };
        let image = broodmap_render::render_chk_minimap(&chk, None, &options).image;
        Ok(MinimapImage {
            width: image.width,
            height: image.height,
            rgba: image.data,
        })
    }

    /// One patch's rates as the survey JSON's patch object, or `null` when the worker made no
    /// two deposits; the setup is measured if `with_setup`, as the command line does by
    /// default. The field is kept for the next call at the same base and race.
    pub fn patch_json(
        &mut self,
        base: u32,
        race: &str,
        patch: u32,
        boost: &str,
        with_setup: bool,
    ) -> Result<String, String> {
        let boost = parse_boost(boost)?;
        let (field, patch) = self.patch_field(base, race, patch, false)?;
        let rates: Option<PatchRates> =
            broodling_survey::mining::patch_rates(field, patch, boost, with_setup);
        Ok(json::patch_rates(&rates))
    }

    /// The one-worker field of a base and race, on the map or on the base `alone`
    /// ([`SurveyMap::alone`]), kept for the next call at the same ones, and `patch` as an index
    /// into its patches.
    fn patch_field(
        &mut self,
        base: u32,
        race: &str,
        patch: u32,
        alone: bool,
    ) -> Result<(&Field, u16), String> {
        let race = parse_race(race)?;
        let base_index = index("base", base, self.bases.len())?;
        let patch = index("patch", patch, self.bases[base_index].minerals.len())?;
        // A base's patches are far fewer than `u16::MAX`.
        let patch = u16::try_from(patch).map_err(|_| "patch out of range".to_owned())?;
        let key = (base_index, race, alone);
        if self.patch_field.as_ref().is_none_or(|(k, _)| *k != key) {
            let seeds = Options::default().seeds;
            let base = &self.bases[base_index];
            let field = patch_field(&self.map_for(base, alone), base, race, &seeds)
                .map_err(|e| e.to_string())?;
            self.patch_field = Some((key, field));
        }
        let (_, field) = self.patch_field.as_ref().expect("the field was just made");
        Ok((field, patch))
    }

    /// The map to measure `base` on: as it is, or with the base `alone`.
    fn map_for(&self, base: &Base, alone: bool) -> Cow<'_, SurveyMap> {
        match alone {
            true => Cow::Owned(self.map.alone(base)),
            false => Cow::Borrowed(&self.map),
        }
    }

    /// One patch's best rate and the spots that give it, measured on the base alone, as a JSON
    /// object ([`json::best_rate`]), or `null` when the worker made no two deposits. With `spots`, x and
    /// y by turns, only those are tried.
    pub fn best_json(
        &mut self,
        base: u32,
        race: &str,
        patch: u32,
        spots: Option<&[u16]>,
    ) -> Result<String, String> {
        let spots = spots.map(spot_list).transpose()?;
        let (field, patch) = self.patch_field(base, race, patch, true)?;
        let best = match spots {
            Some(spots) => best_rate_from(field, patch, &spots),
            None => best_rate(field, patch),
        };
        Ok(json::best_rate(&best))
    }

    /// What pressing Return Cargo on every trip gives on one patch whose best rate without it is
    /// `best`, given by `spots` (x and y by turns), measured on the base alone, as a JSON object
    /// ([`json::timed_return`]), or `null` where it gains too little.
    pub fn timed_return_json(
        &mut self,
        base: u32,
        race: &str,
        patch: u32,
        best: f64,
        spots: &[u16],
    ) -> Result<String, String> {
        let spots = spot_list(spots)?;
        let (field, patch) = self.patch_field(base, race, patch, true)?;
        Ok(json::timed_return(&timed_return(
            field, patch, best, &spots,
        )))
    }

    /// [`Self::timed_return_json`] with the worker sent from `from` (an x and a y, or nothing for
    /// straight) and the presses aimed for `acts` alone.
    pub fn timed_return_from_json(
        &mut self,
        base: u32,
        race: &str,
        patch: u32,
        best: f64,
        from: &[u16],
        acts: u32,
    ) -> Result<String, String> {
        let from = match spot_list(from)?[..] {
            [] => None,
            [from] => Some(from),
            _ => return Err("a worker is sent from one spot".to_owned()),
        };
        let (field, patch) = self.patch_field(base, race, patch, true)?;
        Ok(json::timed_return(&timed_return_from(
            field, patch, best, from, acts,
        )))
    }

    /// The bytes that tell a base from every other base of any map.
    pub fn base_identity(&self, base: u32) -> Result<Vec<u8>, String> {
        Ok(self.map.base_identity(self.base(base)?))
    }

    /// The minerals a minute of `workers` workers as the survey JSON's income object, averaged
    /// over the default seeds.
    pub fn income_json(&self, base: u32, race: &str, workers: u32) -> Result<String, String> {
        let race = parse_race(race)?;
        let base = self.base(base)?;
        let workers = worker_count(workers)?;
        let seeds = Options::default().seeds;
        let point = mean_income(&self.map, base, race, workers, &seeds)
            .map_err(|e| e.to_string())?
            .ok_or("there are no seeds to average over")?;
        Ok(json::income(&point))
    }

    /// The gas a minute of `workers` workers at geyser `geyser` as the survey JSON's income
    /// object, on the map or on the base `alone`.
    pub fn gas_json(
        &self,
        base: u32,
        race: &str,
        geyser: u32,
        workers: u32,
        alone: bool,
    ) -> Result<String, String> {
        let race = parse_race(race)?;
        let base_index = index("base", base, self.bases.len())?;
        let base = &self.bases[base_index];
        let geyser = index("geyser", geyser, base.geysers.len())?;
        let workers = worker_count(workers)?;
        let seeds = Options::default().seeds;
        let point = geyser_income(
            &self.map_for(base, alone),
            base,
            race,
            u16::try_from(geyser).map_err(|_| "geyser out of range".to_owned())?,
            workers,
            &seeds,
        )
        .map_err(|e| e.to_string())?;
        Ok(json::income(&point))
    }

    /// Where one building has three workers at geyser `geyser` bring in more, measured on the base
    /// alone, as a JSON object ([`json::gas_spots`]).
    pub fn gas_spots_json(&self, base: u32, race: &str, geyser: u32) -> Result<String, String> {
        let race = parse_race(race)?;
        let base = self.base(base)?;
        let geyser = index("geyser", geyser, base.geysers.len())?;
        let geyser = u16::try_from(geyser).map_err(|_| "geyser out of range".to_owned())?;
        let spots =
            gas_spots(&self.map.alone(base), base, race, geyser).map_err(|e| e.to_string())?;
        Ok(json::gas_spots(race.gas_spot_building(), &spots))
    }

    /// A replay of one worker on one patch, with the commands the search finds for `boost`.
    pub fn patch_replay(
        &self,
        base: u32,
        race: &str,
        patch: u32,
        boost: &str,
    ) -> Result<Vec<u8>, String> {
        let race = parse_race(race)?;
        let boost = parse_boost(boost)?;
        let base_index = index("base", base, self.bases.len())?;
        let patch = index("patch", patch, self.bases[base_index].minerals.len())?;
        let patch = u16::try_from(patch).map_err(|_| "patch out of range".to_owned())?;
        replay::replay(
            &self.map,
            base_index,
            race,
            &Subject::Patch(patch, boost),
            0,
        )
        .map(|r| r.bytes)
    }

    /// A replay of one worker on one patch with its setup: moved first to the point the setup
    /// found, where it found one, then sent to the patch.
    pub fn setup_replay(&self, base: u32, race: &str, patch: u32) -> Result<Vec<u8>, String> {
        let race = parse_race(race)?;
        let base_index = index("base", base, self.bases.len())?;
        let patch = index("patch", patch, self.bases[base_index].minerals.len())?;
        let patch = u16::try_from(patch).map_err(|_| "patch out of range".to_owned())?;
        replay::replay(&self.map, base_index, race, &Subject::Setup(patch), 0).map(|r| r.bytes)
    }

    /// A replay of `workers` workers sent to mine and left alone for `frames` frames.
    pub fn workers_replay(
        &self,
        base: u32,
        race: &str,
        workers: u32,
        frames: u32,
    ) -> Result<Vec<u8>, String> {
        let race = parse_race(race)?;
        let base_index = index("base", base, self.bases.len())?;
        let workers = worker_count(workers)?;
        replay::replay(
            &self.map,
            base_index,
            race,
            &Subject::Workers(workers),
            frames,
        )
        .map(|r| r.bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn races_and_boosts_have_exact_names() {
        assert_eq!(parse_race("zerg"), Ok(Race::Zerg));
        assert_eq!(parse_boost("both"), Ok(Boost::Both));
        for bad in ["Terran", "t", "", "orc"] {
            assert!(parse_race(bad).is_err(), "{bad:?}");
        }
        for bad in ["return_cargo", "Both", ""] {
            assert!(parse_boost(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn indices_are_checked() {
        assert_eq!(index("base", 2, 3), Ok(2));
        let e = index("patch", 3, 3).unwrap_err();
        assert!(e.contains("patch 3") && e.contains("3"), "{e}");
        assert!(worker_count(0).is_err());
        assert!(worker_count(70_000).is_err());
        assert_eq!(worker_count(18), Ok(18));
    }

    #[test]
    fn spots_are_pairs() {
        assert_eq!(spot_list(&[]), Ok(vec![]));
        assert_eq!(spot_list(&[1, 2, 3, 4]), Ok(vec![(1, 2), (3, 4)]));
        assert!(spot_list(&[1, 2, 3]).is_err());
    }

    #[test]
    fn placed_units_are_a_type_and_a_place() {
        let geyser = Placed {
            unit_id: 188,
            pos: (64, 96),
        };
        assert_eq!(placed_list(&[188, 64, 96]), Ok(vec![geyser]));
        assert_eq!(placed_list(&[]), Ok(vec![]));
        assert!(placed_list(&[188, 64]).is_err());
        assert!(placed_list(&[228, 64, 96]).is_err());
    }

    #[test]
    fn a_file_that_is_not_a_map_is_an_error() {
        for bytes in [&b""[..], b"not a map at all"] {
            let e = Session::new(bytes).err().expect("not a map");
            assert!(e.starts_with("not a readable map"), "{e}");
        }
    }
}
