//! The pathfinding seam over a decoded dump: the finder arrays and units as the snapshot holds
//! them, with movement.md 6's blocking relationship.

use broodling_core::finder::{FinderBox, Rect};
use broodling_core::geom::Point;
use broodling_core::list::Slot;
use broodling_core::path::legal::BlockerState;
use broodling_core::path::{Axis, Extents, Units};
use broodling_oracle::snapshot::{Snapshot, UnitSnap};
use broodling_rules::generated::units::BOUNDS;

/// Status flags (unit +0xdc).
const LANDED_BUILDING: u32 = 0x2;
const IN_AIR: u32 = 0x4;
const NO_COLLIDE: u32 = 0x20_0000;
const ENEMY_PASSABLE: u32 = 0x40_0000;
const GATHERING: u32 = 0x80_0000;
const LARVA: u16 = 0x23;
/// Map doors (`Special_*_Door`).
const DOORS: [u16; 4] = [0xc9, 0xca, 0xcb, 0xcc];

pub fn extents_of(unit_id: u16) -> Extents {
    let [l, t, r, b] = BOUNDS[usize::from(unit_id)];
    Extents::new(l, t, r, b)
}

pub struct DumpUnits<'a> {
    snap: &'a Snapshot,
    mover: &'a UnitSnap,
    x: Vec<(usize, i32)>,
    y: Vec<(usize, i32)>,
    /// Per slot, the array indices of `L`, `R`, `T`, `B`.
    idx: Vec<[u32; 4]>,
    /// Every unit blocks, moving or not, gathering or not: the hypothesis that the paths were
    /// made with the other workers as obstacles.
    all_block: bool,
}

impl<'a> DumpUnits<'a> {
    /// The finder as the dump holds it.
    pub fn new(snap: &'a Snapshot, mover: usize) -> Self {
        Self::with_moves(snap, mover, &[], false)
    }

    /// The finder with the given units' boxes moved to the given points (arrays re-sorted,
    /// equal coordinates keeping the dump's order).
    pub fn with_moves(
        snap: &'a Snapshot,
        mover: usize,
        moves: &[(usize, Point)],
        all_block: bool,
    ) -> Self {
        let mut x = snap.finder.x.clone();
        let mut y = snap.finder.y.clone();
        for &(slot, p) in moves {
            let u = snap.unit(slot).expect("moved unit");
            let i = u
                .position_search
                .expect("in the finder")
                .map(|v| v as usize);
            let e = extents_of(u.unit_id);
            x[i[0]].1 = i32::from(p.x) - i32::from(e.left);
            x[i[1]].1 = i32::from(p.x) + i32::from(e.right);
            y[i[2]].1 = i32::from(p.y) - i32::from(e.top);
            y[i[3]].1 = i32::from(p.y) + i32::from(e.bottom);
        }
        let mut xs: Vec<(usize, (usize, i32))> = x.into_iter().enumerate().collect();
        let mut ys: Vec<(usize, (usize, i32))> = y.into_iter().enumerate().collect();
        xs.sort_by_key(|&(i, (_, c))| (c, i));
        ys.sort_by_key(|&(i, (_, c))| (c, i));
        let mut idx = vec![[u32::MAX; 4]; snap.unit_capacity];
        for (axis, arr) in [(0, &xs), (1, &ys)] {
            let mut seen = vec![false; snap.unit_capacity];
            // The low edge of a unit sorts first (no type has a zero extent).
            for (j, &(_, (s, _))) in arr.iter().enumerate() {
                let k = axis * 2 + usize::from(seen[s]);
                seen[s] = true;
                idx[s][k] = j as u32;
            }
        }
        Self {
            snap,
            mover: snap.unit(mover).expect("mover in snapshot"),
            x: xs.into_iter().map(|(_, e)| e).collect(),
            y: ys.into_iter().map(|(_, e)| e).collect(),
            idx,
            all_block,
        }
    }

    fn unit(&self, u: Slot) -> &UnitSnap {
        self.snap.unit(u.index()).expect("finder unit in snapshot")
    }

    /// `unit_blocks_movement_of_unit(candidate, mover)` (movement.md 6), from the dump's fields.
    fn blocks_movement(&self, c: &UnitSnap) -> bool {
        let m = self.mover;
        if c.flags & IN_AIR != 0 || c.flags & NO_COLLIDE != 0 || c.slot == m.slot {
            return false;
        }
        if c.flags & ENEMY_PASSABLE != 0 && c.player != m.player {
            return false;
        }
        if m.unit_id == LARVA {
            return c.flags & LANDED_BUILDING != 0;
        }
        if c.unit_id == LARVA {
            return false;
        }
        if m.flags & GATHERING == 0 {
            return true;
        }
        c.flags & LANDED_BUILDING != 0
            || (c.flags & GATHERING != 0 && c.order == 0x52 && m.order != 0x54)
    }

    fn at_move_target(c: &UnitSnap) -> bool {
        c.flingy.position == c.flingy.move_target.pos
    }
}

impl Units for DumpUnits<'_> {
    fn finder_len(&self, axis: Axis) -> usize {
        match axis {
            Axis::X => self.x.len(),
            Axis::Y => self.y.len(),
        }
    }

    fn finder_entry(&self, axis: Axis, index: usize) -> (Slot, i32, bool) {
        let (s, c) = match axis {
            Axis::X => self.x[index],
            Axis::Y => self.y[index],
        };
        let unit = Slot::new(s);
        // The high edge is the entry the unit's `R` or `B` index names.
        let high = self.idx[unit.index()][axis as usize * 2 + 1] as usize == index;
        (unit, c, high)
    }

    fn finder_across(&self, axis: Axis, index: usize) -> [i32; 2] {
        let (unit, _, _) = self.finder_entry(axis, index);
        let b = self.finder_box(unit);
        match axis {
            Axis::X => [b.top, b.bottom],
            Axis::Y => [b.left, b.right],
        }
    }

    fn finder_box(&self, unit: Slot) -> FinderBox {
        let i = self.idx[unit.index()].map(|v| v as usize);
        FinderBox {
            left: self.x[i[0]].1,
            right: self.x[i[1]].1,
            top: self.y[i[2]].1,
            bottom: self.y[i[3]].1,
        }
    }

    fn collision_rect(&self, unit: Slot) -> FinderBox {
        let c = self.unit(unit);
        let p = c.flingy.position;
        let [l, t, r, b] = broodling_rules::generated::units::BOUNDS[usize::from(c.unit_id)];
        FinderBox {
            left: i32::from(p.x.wrapping_sub(l)),
            top: i32::from(p.y.wrapping_sub(t)),
            right: i32::from(p.x.wrapping_add(r)),
            bottom: i32::from(p.y.wrapping_add(b)),
        }
    }

    fn blocks_pathing(&self, candidate: Slot) -> bool {
        let c = self.unit(candidate);
        if self.all_block {
            return c.slot != self.mover.slot && c.flags & IN_AIR == 0;
        }
        Self::at_move_target(c) && !DOORS.contains(&c.unit_id) && self.blocks_movement(c)
    }

    fn collision_candidate(&mut self, at: Point) -> Option<Slot> {
        // Unit-finder 4.1 approximated: the first unit in x-array order whose box, grown by the
        // mover's opposite extents plus one, contains the point.
        let e = extents_of(self.mover.unit_id);
        let (x, y) = (i32::from(at.x), i32::from(at.y));
        let mut seen = Vec::new();
        for &(s, _) in &self.x {
            if seen.contains(&s) {
                continue;
            }
            seen.push(s);
            let slot = Slot::new(s);
            let b = self.finder_box(slot);
            let inside = b.left - i32::from(e.right) - 1 <= x
                && x <= b.right + i32::from(e.left) + 1
                && b.top - i32::from(e.bottom) - 1 <= y
                && y <= b.bottom + i32::from(e.top) + 1;
            if inside && self.blocks_pathing(slot) {
                return Some(slot);
            }
        }
        None
    }

    fn is_beacon(&self, _unit: Slot) -> bool {
        false
    }

    fn area_blockers(&mut self, _rect: Rect, _f: &mut dyn FnMut(Slot, FinderBox, Extents)) {
        unimplemented!("not used by the witness")
    }

    fn pathing_overlaps(&mut self, _rect: Rect, _f: &mut dyn FnMut(Slot, FinderBox)) {
        unimplemented!("not used by the witness")
    }

    fn blocker_state(&self, _unit: Slot) -> BlockerState {
        unimplemented!("not used by the witness")
    }
}
