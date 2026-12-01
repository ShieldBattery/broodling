//! Zerg-only behaviour: unit morphs through eggs (`production.md` 1.4), the hatchery's larva
//! side weights (`placement.md` 1.7) and Drone construction (`construction.md` 1.5).

mod build;
mod cancel;
mod larva;
mod morph;

use crate::creep::CreepMap;
use crate::game::{Game, Inexact};
use crate::rng::Rng;

/// Lair, Hive, Greater Spire, Spore Colony, Sunken Colony: types made by morphing a building,
/// whose build self grows no hit points and transforms at the end.
pub(crate) const fn is_morph_result(id: u16) -> bool {
    matches!(id.wrapping_sub(0x84), d if d <= 0xe && 0x5023 & (1 << d) != 0)
}

impl Game {
    /// `unit_is_morphing_zerg_building`: not completed, and the current queue
    /// entry is a building morph's result.
    pub(crate) fn is_morphing_zerg_building(&self, unit: crate::list::Slot) -> bool {
        let u = &self.units[unit];
        u.status_flags & crate::unit::status::COMPLETED == 0
            && is_morph_result(u.build_queue[usize::from(u.current_build_slot) % 5])
    }

    /// Run `f` on the map's creep state; `None` (and the run marked inexact) on a game with no
    /// map.
    pub(crate) fn with_creep<R>(
        &mut self,
        f: impl FnOnce(&mut CreepMap<'_>, &mut Rng) -> R,
    ) -> Option<R> {
        let Some(tileset) = self.world.terrain().map(crate::terrain::Terrain::tileset) else {
            self.mark_inexact(Inexact::Unsupported("creep on a game with no map"));
            return None;
        };
        let (w, h) = (self.world.width(), self.world.height());
        let world = &mut self.world;
        let mut creep = CreepMap::new(
            &mut world.flags,
            &mut world.tile_ids,
            &mut world.creep_originals,
            w,
            h,
            tileset,
            &mut world.receding,
        );
        Some(f(&mut creep, &mut self.rng))
    }
}
