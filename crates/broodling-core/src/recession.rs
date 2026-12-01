//! Starting and stopping creep recession for a building (creep.md 3.4, 3.5), and the recede step
//! at the start of every object step. Which tiles recede depends on the other buildings around
//! (the sustain test), so the scan lives here, next to the unit finder; the tile and list work is
//! [`crate::creep::CreepMap`]'s.

use crate::creep::{creep_area, in_creep_ellipse, tile_has_creep};
use crate::finder::Rect;
use crate::game::Game;
use crate::list::Slot;
use crate::terrain::flags::bit;
use crate::unit::status;
use broodling_rules::UnitId;
use broodling_rules::generated::units;

const EXTRACTOR: u16 = 0x95;
/// units.dat flags the area membership test reads: a building, of the Zerg group.
const BUILDING: u32 = 0x1;
const ZERG_GROUP: u8 = 0x1;

impl Game {
    /// `update_dcreep_lists`: first thing in every object step.
    pub(crate) fn recede_creep(&mut self) {
        if self.world.terrain().is_none() {
            // A game with no map has no tiles, and nothing can recede.
            let r = &mut self.world.receding;
            if r.recede_timer != 0 {
                r.recede_timer -= 1;
            }
            return;
        }
        self.with_creep(|creep, rng| creep.recede_step(rng));
    }

    /// `add_creep_tiles_in_region(type, x, y, completed)` and its twin for a unit
    /// (`update_creep_spread_for_unit`): every creep tile of the area, in rows,
    /// inside the ellipse for a spreading area, not occupied (an Extractor's area excepted) and
    /// not already receding, that no other Zerg building sustains, starts to recede. False when
    /// the pool runs out, which stops the scan; otherwise the retry timer is reset.
    pub(crate) fn start_recession(&mut self, ty: UnitId, x: i32, y: i32, completed: bool) -> bool {
        let (w, h) = (self.world.width(), self.world.height());
        let area = creep_area(ty, x, y, completed, w, h);
        let mask = if ty.0 == EXTRACTOR {
            bit::CREEP_RECEDING
        } else {
            bit::CREEP_RECEDING | bit::OCCUPIED
        };
        let r = area.rect;
        for tyy in r.top..=r.bottom {
            for tx in r.left..=r.right {
                // Off-map tiles of an unclamped edge are skipped (creep.md 5).
                let Some(i) = self.tile_index(tx, tyy) else {
                    continue;
                };
                if !tile_has_creep(self.world.tile_ids[i])
                    || (area.ellipse && !in_creep_ellipse(tx, tyy, x, y))
                    || self.world.flags[i] & mask != 0
                    || self.creep_sustained(tx, tyy)
                {
                    continue;
                }
                let registered = self
                    .with_creep(|creep, _| creep.register_receding(tx, tyy))
                    .unwrap_or(false);
                if !registered {
                    return false;
                }
            }
        }
        self.world.receding.retry_timer = 0;
        true
    }

    /// `update_creep_spread_for_unit`: recession for a unit's own type, position
    /// and completed state.
    pub(crate) fn unit_recession(&mut self, unit: Slot) -> bool {
        let u = &self.units[unit];
        let (ty, p) = (u.unit_id, u.flingy.position);
        let completed = u.status_flags & status::COMPLETED != 0;
        self.start_recession(ty, p.x.into(), p.y.into(), completed)
    }

    /// `throttled_creep_update` (creep.md 4.4): a dying unit whose recession found
    /// the pool full retries it once the shared retry timer runs out, then waits 3 frames again
    /// unless the retry registered everything.
    pub(crate) fn throttled_creep_update(&mut self, unit: Slot) -> bool {
        let r = &mut self.world.receding;
        if r.retry_timer != 0 {
            r.retry_timer -= 1;
            return false;
        }
        r.retry_timer = 3;
        self.unit_recession(unit)
    }

    /// `stop_creep_disappearing_at_building` for a unit at its position.
    pub(crate) fn stop_recession(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let (ty, p) = (u.unit_id, u.flingy.position);
        let completed = u.status_flags & status::COMPLETED != 0;
        self.with_creep(|creep, _| creep.stop_receding(ty, p.x.into(), p.y.into(), completed));
    }

    fn tile_index(&self, tx: i32, ty: i32) -> Option<usize> {
        let (w, h) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        ((0..w).contains(&tx) && (0..h).contains(&ty)).then(|| (ty * w + tx) as usize)
    }

    /// The sustain test (`clamp_tile_region_to_map_bounds` with
    /// `tile_is_in_any_unit_creep_spread_area`): a landed building found by the
    /// border query of the box 640 by 400 pixels either side of the tile's centre (each axis
    /// clamped low, or else high) whose creep area holds the tile.
    fn creep_sustained(&mut self, tx: i32, ty: i32) -> bool {
        let (cx, cy) = (tx * 32, ty * 32);
        let (mut left, mut top, mut right, mut bottom) =
            (cx - 0x270, cy - 0x180, cx + 0x290, cy + 0x1a0);
        let (pw, ph) = (
            i32::from(self.world.width()) * 32,
            i32::from(self.world.height()) * 32,
        );
        if left < 0 {
            left = 0;
        } else if right >= pw {
            right = pw - 1;
        }
        if top < 0 {
            top = 0;
        } else if bottom >= ph {
            bottom = ph - 1;
        }
        let rect = Rect::new(left as i16, top as i16, right as i16, bottom as i16);
        let mut found = core::mem::take(&mut self.query);
        self.finder.border_query(rect, &mut found);
        let sustained = found.iter().any(|&u| {
            let r = &self.units[u];
            r.status_flags & status::GROUNDED_BUILDING != 0 && unit_area_holds(r, tx, ty, self)
        });
        found.clear();
        self.query = found;
        sustained
    }
}

/// `tile_is_in_unit_creep_spread_area`: a Zerg building's area, for its completed
/// state at its position, holds the tile, and the tile is inside the ellipse around it (tested
/// for footprint areas too, where it never excludes a real footprint tile).
fn unit_area_holds(u: &crate::unit::Unit, tx: i32, ty: i32, g: &Game) -> bool {
    let id = u.unit_id;
    if units::SPECIAL_ABILITY_FLAGS[id.index()] & BUILDING == 0
        || units::STAR_EDIT_GROUP_FLAGS[id.index()] & ZERG_GROUP == 0
    {
        return false;
    }
    let (x, y) = (
        i32::from(u.flingy.position.x),
        i32::from(u.flingy.position.y),
    );
    let completed = u.status_flags & status::COMPLETED != 0;
    let r = creep_area(id, x, y, completed, g.world.width(), g.world.height()).rect;
    (r.left..=r.right).contains(&tx)
        && (r.top..=r.bottom).contains(&ty)
        && in_creep_ellipse(tx, ty, x, y)
}
