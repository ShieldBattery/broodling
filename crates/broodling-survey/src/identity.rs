//! What tells a base from every other: all that can change how a worker mines there, as bytes.
//!
//! Two versions of a map that leave a base alone give it the same bytes, so what was measured
//! of it in one holds in the other. Bases that look alike in different places have different
//! ones, because the order gate and the pathfinder tell places apart and so mine differently.
//!
//! The ground is taken as far as [`NEARBY`] past the base. The pathing regions are built from
//! the whole map, so ground further off can in principle change a path near the town hall.

use broodling_core::setup::{MapDoodad, MapUnit};

use crate::map::{Base, GEYSER, SurveyMap, is_mineral_field};
use crate::standing::Placed;

/// How far past the town hall and the resources the ground and the units count, in tiles.
pub const NEARBY: i32 = 8;

/// Raised when the bytes come to mean something else.
const FORMAT: u8 = 1;

/// Set in the flags of a doodad that is a sprite and not a unit.
const DOODAD_IS_SPRITE: u16 = 0x1000;

/// Half a town hall's footprint, in pixels.
const HALL: (i32, i32) = (64, 48);
/// Half a geyser's, the larger one of the resources'.
const RESOURCE: (i32, i32) = (64, 32);

/// Puts the units of a base [alone](SurveyMap::alone) in the order they are placed in.
fn put_in_order(units: &mut [MapUnit]) {
    units.sort_by_key(|u| (u.unit_id, u.x, u.y, u.resources, u.state_flags));
}

impl SurveyMap {
    /// The tiles around `base` that count for it: left, top, right and bottom, the last two
    /// exclusive.
    fn nearby(&self, base: &Base) -> [i32; 4] {
        let around = |&(x, y): &(u16, u16), (w, h): (i32, i32)| {
            let (x, y) = (i32::from(x), i32::from(y));
            [x - w, y - h, x + w, y + h]
        };
        let resources = base.minerals.iter().chain(&base.geysers);
        let all = resources
            .map(|r| around(r, RESOURCE))
            .fold(around(&base.depot, HALL), |a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            });
        let (width, height) = (i32::from(self.setup.width), i32::from(self.setup.height));
        [
            (all[0].div_euclid(32) - NEARBY).max(0),
            (all[1].div_euclid(32) - NEARBY).max(0),
            (all[2].div_euclid(32) + 1 + NEARBY).min(width),
            (all[3].div_euclid(32) + 1 + NEARBY).min(height),
        ]
    }

    /// This map with nothing on it but what is around `base`, one of its own, in an order that
    /// doesn't depend on the file's. What stands elsewhere never meets the base's workers, but
    /// each unit shifts the workers' places in the unit list, and with them the frames their
    /// order gates fall on. Measured on this map, a base gives the same numbers whatever else
    /// the map holds.
    pub fn alone(&self, base: &Base) -> Self {
        let [left, top, right, bottom] = self.nearby(base);
        let is_near = |x: u16, y: u16| {
            let (tx, ty) = (i32::from(x) / 32, i32::from(y) / 32);
            left <= tx && tx < right && top <= ty && ty < bottom
        };
        let mut units: Vec<MapUnit> = self
            .neutral_units()
            .filter(|u| is_near(u.x, u.y))
            .cloned()
            .collect();
        put_in_order(&mut units);
        let mut doodads: Vec<MapDoodad> = self.setup.doodads.clone();
        doodads.retain(|d| d.flags & DOODAD_IS_SPRITE == 0 && is_near(d.x, d.y));
        doodads.sort_by_key(|d| (d.id, d.x, d.y, d.owner, d.flags));

        let mut alone = self.clone();
        // A field takes its units from the setup and its doodads from the map's last section of
        // them.
        alone.chk.extend_from_slice(b"THG2");
        alone
            .chk
            .extend_from_slice(&(doodads.len() as u32 * 10).to_le_bytes());
        for d in &doodads {
            for x in [d.id, d.x, d.y, u16::from(d.owner), d.flags] {
                alone.chk.extend_from_slice(&x.to_le_bytes());
            }
        }
        alone.setup.unit_section_lengths = vec![units.len() as u32];
        alone.setup.units = units;
        alone.setup.doodads = doodads;
        alone
    }

    /// This map, which is a base [alone](Self::alone), with one more building on it: the same as the
    /// base alone on the map [as it stands](Self::as_it_stands) with that building.
    pub(crate) fn alone_with(&self, building: Placed) -> Self {
        let mut map = self.clone();
        map.setup.units.push(building.to_unit());
        put_in_order(&mut map.setup.units);
        map.setup.unit_section_lengths = vec![map.setup.units.len() as u32];
        map
    }

    /// The bytes that tell `base`, one of this map's, from every other base of any map. They
    /// run to some tens of kilobytes, so a store keeps a digest of them.
    pub fn base_identity(&self, base: &Base) -> Vec<u8> {
        let mut out = vec![FORMAT];
        let mut put = |x: u16| out.extend_from_slice(&x.to_le_bytes());
        put(self.setup.width);
        put(self.setup.height);
        put(base.depot.0);
        put(base.depot.1);
        // The order the file has them in says nothing about the base.
        for resources in [&base.minerals, &base.geysers] {
            let mut resources = resources.clone();
            resources.sort_unstable();
            put(resources.len() as u16);
            for (x, y) in resources {
                put(x);
                put(y);
            }
        }
        let alone = self.alone(base).setup;
        put(alone.units.len() as u16);
        for u in &alone.units {
            let holds = is_mineral_field(u.unit_id) || u.unit_id == GEYSER;
            let amount = if holds { u.resources } else { 0 };
            let amount = [amount as u16, (amount >> 16) as u16];
            for x in [u.unit_id, u.x, u.y, u.state_flags, amount[0], amount[1]] {
                put(x);
            }
        }
        put(alone.doodads.len() as u16);
        for d in &alone.doodads {
            for x in [d.id, d.x, d.y, u16::from(d.owner), d.flags] {
                put(x);
            }
        }

        // Each tile as a walking worker meets it: its terrain bits, and which of its sixteen
        // minitiles can be walked on.
        let [left, top, right, bottom] = self.nearby(base).map(|t| t as u16);
        for ty in top..bottom {
            for tx in left..right {
                let i = usize::from(ty) * usize::from(self.setup.width) + usize::from(tx);
                put((self.terrain.tile_flags()[i] >> 16) as u16);
                let walkable = (0..16).filter(|m| {
                    self.terrain
                        .is_walkable(tx * 32 + (m % 4) * 8, ty * 32 + (m / 4) * 8)
                });
                put(walkable.fold(0, |bits, m| bits | 1 << m));
            }
        }

        // The pathing regions there, which the pathfinder plans over. They are numbered by their
        // order among themselves: the map's own numbers move with ground anywhere.
        let regions = self.terrain.regions();
        let minitiles = |ty: u16| (left * 4..right * 4).map(move |mx| (mx * 8, ty));
        let at: Vec<u16> = (top * 4..bottom * 4)
            .flat_map(|my| minitiles(my * 8))
            .map(|(x, y)| regions.region_at(x, y))
            .collect();
        let mut here = at.clone();
        here.sort_unstable();
        here.dedup();
        let number = |region: u16| here.binary_search(&region).map_or(u16::MAX, |i| i as u16);
        at.iter().for_each(|&region| put(number(region)));
        for &id in &here {
            let region = &regions.regions()[usize::from(id)];
            put(region.class);
            for x in region.center {
                put(x as u16);
                put((x >> 16) as u16);
            }
            for x in regions.neighbors(id) {
                put(number(*x));
            }
        }
        out
    }
}
