//! The map as it stands in a running game: what was built, added and taken away since it started,
//! and the bases that makes.
//!
//! A game that shows how its map mines plays on a map whose bases change: a town hall goes up a tile
//! off, a mineral field is moved, a building closes the way to one. Measured on the map this gives,
//! a base gives what it does in that game, and its identity tells whether anything that matters
//! changed: a base left alone, or put back as it was, has the one it has in the file.
//!
//! The file's critters are taken to stand where it has them, whatever became of them.
//!
//! **Bases.** They are found as in the file ([`SurveyMap::bases`]), from the resources there are
//! now, and the town halls there are then take the place of those the survey would put there:
//!
//! - a base whose town hall stands where the survey puts one is that base;
//! - another one that has every resource of a town hall nobody built within [`REACH`] works that
//!   base. Where there are several, each resource goes to the nearest;
//! - resources too few for a base of their own belong to the nearest of those town halls that has
//!   them within [`REACH`];
//! - a town hall that is left with no resources is a building like others, in the way or not.

use broodling_core::setup::MapUnit;

use crate::bases::{REACH, Rect, Resource, base, hall_rect};
use crate::map::{Base, GEYSER, SurveyMap, distance_squared, is_mineral_field};

/// How far from its place in the file a unit can stand, on either axis, in pixels: the game moves
/// one it has no room for there.
const MOVED: u16 = 128;
/// What a mineral field and a geyser put on the map hold.
const MINERALS: u32 = 1500;
const GAS: u32 = 5000;
/// The bit of a placed unit's valid elements that says it holds what the map gives it.
const HOLDS_RESOURCES: u16 = 0x10;

/// A unit by its type and where its center is, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub unit_id: u16,
    pub pos: (u16, u16),
}

/// What a running game has on the map besides its units: mineral fields, geysers (one with a gas
/// building on it too) and buildings, whoever owns them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Standing<'a> {
    /// What the file places that isn't there.
    pub gone: &'a [Placed],
    /// What is there that the file doesn't place, town halls aside.
    pub added: &'a [Placed],
    /// The town halls there are.
    pub town_halls: &'a [Placed],
}

impl Placed {
    pub(crate) fn to_unit(self) -> MapUnit {
        let resources = match self.unit_id {
            GEYSER => GAS,
            x if is_mineral_field(x) => MINERALS,
            _ => 0,
        };
        MapUnit {
            x: self.pos.0,
            y: self.pos.1,
            unit_id: self.unit_id,
            owner: 11,
            hp_percent: 100,
            shield_percent: 100,
            energy_percent: 100,
            valid_elements: if resources > 0 { HOLDS_RESOURCES } else { 0 },
            resources,
            ..MapUnit::default()
        }
    }

    /// The unit of `units` this is, which is the one of its type nearest its place, if any is near.
    fn find_in(self, units: &[MapUnit]) -> Option<usize> {
        let (x, y) = self.pos;
        units
            .iter()
            .enumerate()
            .filter(|(_, u)| {
                u.unit_id == self.unit_id && u.x.abs_diff(x) <= MOVED && u.y.abs_diff(y) <= MOVED
            })
            .min_by_key(|(_, u)| distance_squared((u.x, u.y), self.pos))
            .map(|(i, _)| i)
    }
}

impl SurveyMap {
    /// The map with what stands on it in a running game, and its bases there. The bases are to be
    /// measured on that map.
    pub fn as_it_stands(&self, standing: &Standing<'_>) -> (Self, Vec<Base>) {
        let mut units: Vec<MapUnit> = self.neutral_units().cloned().collect();
        for gone in standing.gone {
            if let Some(i) = gone.find_in(&units) {
                units.remove(i);
            }
        }
        units.extend(standing.added.iter().map(|x| x.to_unit()));

        // A start location says where a town hall goes, until one stands beside it.
        let halls = standing.town_halls;
        let is_taken = |s: &MapUnit| {
            let place = hall_rect((s.x, s.y));
            let beside = |h: &Placed| h.pos != (s.x, s.y) && hall_rect(h.pos).overlaps(place);
            halls.iter().any(beside)
        };
        let mut map = self.clone();
        map.setup.units = self
            .start_locations()
            .filter(|s| !is_taken(s))
            .cloned()
            .chain(units)
            .collect();
        let (bases, idle) = worked_from(&map.bases(), &map.resources(), halls);

        let mut units: Vec<MapUnit> = map.neutral_units().cloned().collect();
        units.extend(idle.iter().map(|x| x.to_unit()));
        map.setup.unit_section_lengths = vec![units.len() as u32];
        map.setup.units = units;
        (map, bases)
    }
}

/// The bases of a map on which the survey finds `found` and that holds `resources`, with the town
/// halls `halls` on it, and those of them that no base is worked from.
fn worked_from(
    found: &[Base],
    resources: &[Resource],
    halls: &[Placed],
) -> (Vec<Base>, Vec<Placed>) {
    let (at_their_place, others): (Vec<Placed>, Vec<Placed>) = halls
        .iter()
        .copied()
        .partition(|h| found.iter().any(|b| b.depot == h.pos));
    let reaches =
        |h: &Placed, r: &Resource| hall_rect(h.pos).gap(Rect::of(r.unit_id, r.pos)) <= REACH;
    // The index of the nearest of the other town halls that `may` have `r`.
    let nearest = |r: &Resource, may: &dyn Fn(&Placed) -> bool| {
        others
            .iter()
            .enumerate()
            .filter(|(_, h)| may(h))
            .min_by_key(|(i, h)| (distance_squared(h.pos, r.pos), *i))
            .map(|(i, _)| i)
    };

    let mut worked: Vec<Vec<Resource>> = vec![Vec::new(); others.len()];
    let mut bases = Vec::new();
    for b in found {
        let of_base: Vec<Resource> = resources
            .iter()
            .filter(|r| b.minerals.contains(&r.pos) || b.geysers.contains(&r.pos))
            .copied()
            .collect();
        let may = |h: &Placed| of_base.iter().all(|r| reaches(h, r));
        if at_their_place.iter().any(|h| h.pos == b.depot) || !others.iter().any(may) {
            bases.push(b.clone());
            continue;
        }
        for r in &of_base {
            if let Some(i) = nearest(r, &may) {
                worked[i].push(*r);
            }
        }
    }
    let is_loose = |r: &Resource| {
        let of_base = |b: &Base| b.minerals.contains(&r.pos) || b.geysers.contains(&r.pos);
        !r.is_blocker() && !found.iter().any(of_base)
    };
    for r in resources.iter().filter(|r| is_loose(r)) {
        if let Some(i) = nearest(r, &|h| reaches(h, r)) {
            worked[i].push(*r);
        }
    }

    let mut idle = Vec::new();
    for (h, resources) in others.into_iter().zip(worked) {
        match resources.is_empty() {
            true => idle.push(h),
            false => bases.push(base(h.pos, None, &resources)),
        }
    }
    (bases, idle)
}
