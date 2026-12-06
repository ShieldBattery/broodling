//! Collision tracking (unit-finder spec 2.3): what starts when a unit is put on the map and stops
//! when it is taken off. The finder entry, a landed building's occupied footprint
//! (placement.md 1.8), the collision recheck marks and an air unit's place in the repulse field.

use crate::finder::{FinderBox, Rect};
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::terrain::flags::bit;
use crate::unit::status;
use broodling_rules::UnitId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// The Interceptor never joins the repulse field.
const INTERCEPTOR: u16 = 0x49;

/// The flyers' repulse field (`register_unit_in_repulse_state`): a saturating count
/// of air units per 48-pixel chunk, on the game's fixed 171 by 171 grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepulseField {
    cells: Box<[u8]>,
}

/// The repulse grid's side, in chunks.
pub const REPULSE_SIDE: usize = 171;
/// A repulse chunk's side, in pixels.
pub const REPULSE_CHUNK: i32 = 48;

impl RepulseField {
    pub fn new() -> Self {
        Self {
            cells: vec![0; REPULSE_SIDE * REPULSE_SIDE].into_boxed_slice(),
        }
    }

    /// A field holding `cells` row-major (state import); `None` unless 171 by 171.
    pub fn from_cells(cells: &[u8]) -> Option<Self> {
        (cells.len() == REPULSE_SIDE * REPULSE_SIDE).then(|| Self {
            cells: cells.into(),
        })
    }

    /// Every chunk's count, row-major.
    pub fn cells(&self) -> &[u8] {
        &self.cells
    }

    /// The count of the chunk `(cx, cy)`.
    pub fn count(&self, cx: u8, cy: u8) -> u8 {
        self.cells[usize::from(cy) * REPULSE_SIDE + usize::from(cx)]
    }

    fn cell(&mut self, cx: u8, cy: u8) -> &mut u8 {
        &mut self.cells[usize::from(cy) * REPULSE_SIDE + usize::from(cx)]
    }
}

impl Default for RepulseField {
    fn default() -> Self {
        Self::new()
    }
}

/// A unit type's collision extents `[left, top, right, bottom]`.
pub(crate) fn extents(unit: UnitId) -> [i16; 4] {
    units::BOUNDS[unit.index()]
}

/// Whether a type is a subunit (turret).
pub(crate) fn is_subunit_type(unit: UnitId) -> bool {
    units::SPECIAL_ABILITY_FLAGS[unit.index()] & special_ability::SUBUNIT != 0
}

impl Game {
    /// The unit's collision box at its sprite position (unit-finder spec 1).
    pub(crate) fn unit_box(&self, unit: Slot) -> FinderBox {
        let u = &self.units[unit];
        let pos = self.sprites[u.flingy.sprite].pos;
        let [l, t, r, b] = extents(u.unit_id).map(i32::from);
        let (x, y) = (i32::from(pos.x), i32::from(pos.y));
        FinderBox {
            left: x - l,
            top: y - t,
            right: x + r,
            bottom: y + b,
        }
    }

    /// How far the unit's position is inside each edge of its stored box, `[left, top, right,
    /// bottom]`; `None` for a unit not in the finder.
    fn finder_extent_of(&self, unit: Slot) -> Option<[i32; 4]> {
        let b = self.finder.stored_box(unit)?;
        let p = self.unit_pos(unit);
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        Some([x - b.left, y - b.top, b.right - x, b.bottom - y])
    }

    /// Note an imported unit's box with the finder's extent bound.
    pub(crate) fn widen_finder_extent(&mut self, unit: Slot) {
        if let Some(e) = self.finder_extent_of(unit) {
            self.finder.widen_extent(e);
        }
    }

    /// Every unit in the finder has its position inside its stored box, within the finder's
    /// extent bound of each edge: what [`Finder::nearest_among`] rests on.
    pub(crate) fn finder_extent_holds(&self) -> bool {
        let bound = self.finder.extent();
        self.finder.keys().all(|(u, _)| {
            self.finder_extent_of(u)
                .is_some_and(|e| e.iter().zip(bound).all(|(&d, m)| (0..=m).contains(&d)))
        })
    }

    /// `begin_collision_tracking`.
    pub(crate) fn begin_collision_tracking(&mut self, unit: Slot) {
        let id = self.units[unit].unit_id;
        if !is_subunit_type(id) {
            let b = self.unit_box(unit);
            self.refresh_finder_key(unit);
            self.finder.insert(unit, b);
            self.finder.widen_extent(extents(id).map(i32::from));
        }
        let flags = self.units[unit].status_flags;
        if flags & status::GROUNDED_BUILDING != 0 {
            self.set_footprint_occupied(unit, true);
        }
        self.mark_overlapping_units(unit);
        if flags & status::FLYING != 0 {
            self.register_repulse(unit);
        }
        // Foliage marks for mineral fields and geysers are drawing only.
    }

    /// `end_collision_tracking`.
    pub(crate) fn end_collision_tracking(&mut self, unit: Slot) {
        self.finder.remove(unit);
        let flags = self.units[unit].status_flags;
        if flags & status::GROUNDED_BUILDING != 0 {
            self.set_footprint_occupied(unit, false);
        }
        if flags & status::FLYING != 0 {
            self.unregister_repulse(unit);
        }
    }

    /// Set or clear tile flag 0x08000000 over a landed building's placement footprint
    /// (placement.md 1.8). Off-map tiles cannot occur for a building inside the map and are
    /// skipped.
    fn set_footprint_occupied(&mut self, unit: Slot, occupied: bool) {
        let pos = self.sprites[self.units[unit].flingy.sprite].pos;
        self.set_footprint_occupied_at(unit, pos, occupied);
    }

    /// The same over the footprint the unit's type would have at `pos`
    /// (`set_unit_placement_tile_flag` and its clear, a landing building's reservation).
    pub(crate) fn set_footprint_occupied_at(&mut self, unit: Slot, pos: Point, occupied: bool) {
        let u = &self.units[unit];
        let [pw, ph] = units::PLACEBOX_SIZE[u.unit_id.index()].map(i32::from);
        let (tw, th) = (pw / 32, ph / 32);
        let tx = i32::from(pos.x) / 32 - tw / 2;
        let ty = i32::from(pos.y) / 32 - th / 2;
        let (w, h) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        for y in ty.max(0)..(ty + th).min(h) {
            for x in tx.max(0)..(tx + tw).min(w) {
                let f = &mut self.world.flags[(y * w + x) as usize];
                if occupied {
                    *f |= bit::OCCUPIED;
                } else {
                    *f &= !bit::OCCUPIED;
                }
            }
        }
    }

    /// `mark_overlapping_units_for_collision_recheck`: an area query over the
    /// unit's collision box, the unit itself included. A landed building found marks the unit;
    /// any other ground unit found is marked if it is not gathering (unless the unit is a landed
    /// building) and the two stored finder boxes overlap.
    pub(crate) fn mark_overlapping_units(&mut self, unit: Slot) {
        let b = self.unit_box(unit);
        let rect = Rect::new(b.left as i16, b.top as i16, b.right as i16, b.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        let unit_is_building = self.units[unit].status_flags & status::GROUNDED_BUILDING != 0;
        let own = self.finder.stored_box(unit);
        for &c in &found {
            let cf = self.units[c].status_flags;
            if cf & status::GROUNDED_BUILDING != 0 {
                self.units[unit].status_flags |= status::COLLISION;
            } else if cf & status::FLYING != 0 || (cf & status::GATHERING != 0 && !unit_is_building)
            {
            } else if let (Some(a), Some(o)) = (self.finder.stored_box(c), own)
                && boxes_overlap(a, o)
            {
                self.units[c].status_flags |= status::COLLISION;
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// Whether an air unit takes part in the repulse field.
    fn repulse_eligible(&self, unit: Slot) -> bool {
        let u = &self.units[unit];
        u.status_flags & status::CAN_MOVE != 0
            && units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::BUILDING == 0
            && u.unit_id.0 != INTERCEPTOR
    }

    /// `register_unit_in_repulse_state`: the first time a slot registers it draws
    /// (source 0x25) its repulse direction and marker; then it joins its chunk's count.
    pub(crate) fn register_repulse(&mut self, unit: Slot) {
        if !self.repulse_eligible(unit) {
            return;
        }
        if self.units[unit].repulse.0 & 0xf0 == 0 {
            let r = self.rng.draw();
            let marker = if r & 0xf000 != 0 {
                ((r >> 8) & 0xf0) as u8
            } else {
                0xf0
            };
            let u = &mut self.units[unit];
            u.repulse.1 = r as u8;
            u.repulse.0 |= marker;
        }
        let pos = self.sprites[self.units[unit].flingy.sprite].pos;
        let cx = (i32::from(pos.x) / REPULSE_CHUNK) as u8;
        let cy = (i32::from(pos.y) / REPULSE_CHUNK) as u8;
        let u = &mut self.units[unit];
        u.repulse.0 &= 0xf8;
        u.repulse_chunk = (cx, cy);
        let c = self.repulse.cell(cx, cy);
        *c = c.saturating_add(1);
    }

    /// `unregister_unit_from_repulse_state`.
    pub(crate) fn unregister_repulse(&mut self, unit: Slot) {
        if !self.repulse_eligible(unit) {
            return;
        }
        let (cx, cy) = self.units[unit].repulse_chunk;
        let c = self.repulse.cell(cx, cy);
        *c = c.saturating_sub(1);
    }
}

/// `units_overlap_in_position_search`: stored boxes, inclusive on every side.
const fn boxes_overlap(a: FinderBox, b: FinderBox) -> bool {
    a.left <= b.right && b.left <= a.right && a.top <= b.bottom && b.top <= a.bottom
}

impl crate::recopy::Recopy for RepulseField {
    fn recopy(&mut self, src: &Self) {
        let Self { cells } = self;
        cells.recopy(&src.cells);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inclusive_overlap() {
        let a = FinderBox {
            left: 0,
            top: 0,
            right: 10,
            bottom: 10,
        };
        let touching = FinderBox {
            left: 10,
            top: 10,
            right: 20,
            bottom: 20,
        };
        let apart = FinderBox {
            left: 11,
            ..touching
        };
        assert!(boxes_overlap(a, touching));
        assert!(!boxes_overlap(a, apart));
    }

    #[test]
    fn repulse_cells_saturate() {
        let mut f = RepulseField::new();
        for _ in 0..300 {
            let c = f.cell(170, 170);
            *c = c.saturating_add(1);
        }
        assert_eq!(f.count(170, 170), 0xff);
    }
}
