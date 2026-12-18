//! The seam between movement and `crate::path`: the [`Units`] view over the game for one mover,
//! the blocking relationship, and the calls movement makes (`make_path`, the legal-position
//! search, the terrain step test, the point test).

use crate::arena::Arena;
use crate::finder::{Finder, FinderBox, Rect};
use crate::flingy::flags as fl;
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::path::legal::{BlockerState, Legal, LegalUnit, find_legal_position};
use crate::path::make::{KeepUnit, PathUnit, TargetMotion, keeps_waypoint, make_path_after_keep};
use crate::path::step::{Blocked, blocked_at, step_blocked, step_blocked_air};
use crate::path::{Axis, Extents, MapSize, Units};
use crate::players::Players;
use crate::sprite::{Sprite, sprite_flags};
use crate::unit::{Unit, Units as UnitSlots, status};
use broodling_rules::generated::units;

const LARVA: u16 = 0x23;
/// Unit status 0x400000: not blocking enemies (`movement.md` 6).
const PASSABLE_BY_ENEMIES: u32 = 0x40_0000;
/// Harvest Gas (in a gas building) and Return Gas.
const HARVEST_GAS_INSIDE: u8 = 0x52;
const RETURN_GAS: u8 = 0x54;

/// The four map doors (0xCD to 0xD0), which pathing ignores.
const fn is_door(unit: u16) -> bool {
    matches!(unit, 0xcd..=0xd0)
}

/// A type's collision extents as the path module takes them.
pub(crate) fn extents_of(unit: broodling_rules::UnitId) -> Extents {
    let [l, t, r, b] = units::BOUNDS[unit.index()];
    Extents::new(l, t, r, b)
}

/// `unit_blocks_movement_of_unit(candidate, mover)` (`movement.md` 6).
#[inline]
fn blocks(units: &UnitSlots, players: &Players, candidate: Slot, mover: Slot) -> bool {
    if candidate == mover {
        return false;
    }
    let c = &units[candidate];
    if c.pathing_flags & 1 == 0 || c.status_flags & status::NO_COLLIDE != 0 {
        return false;
    }
    let m = &units[mover];
    if c.status_flags & PASSABLE_BY_ENEMIES != 0
        && players.alliances[usize::from(m.player)][usize::from(c.player)] == 0
    {
        return false;
    }
    if m.unit_id.0 == LARVA {
        return c.status_flags & status::GROUNDED_BUILDING != 0;
    }
    if c.unit_id.0 == LARVA {
        return false;
    }
    if m.status_flags & status::GATHERING == 0 {
        return true;
    }
    c.status_flags & status::GROUNDED_BUILDING != 0
        || (c.status_flags & status::GATHERING != 0
            && c.order.0 == HARVEST_GAS_INSIDE
            && m.order.0 != RETURN_GAS)
}

/// The game seen by pathfinding for one mover (`path::Units`).
pub(crate) struct View<'a> {
    pub finder: &'a mut Finder,
    pub units: &'a UnitSlots,
    pub sprites: &'a Arena<Sprite>,
    pub query: &'a mut crate::scratch::QueryScratch,
    pub mover: Slot,
    /// The unit a repath exempts (the path's dodge unit).
    pub exempt: Slot,
    /// `pathing_include_unreached_units`: units still moving count as obstacles.
    pub include_unreached: bool,
    mover_alliances: &'a [u8; crate::players::PLAYERS],
    mover_is_larva: bool,
    mover_is_gathering: bool,
    mover_not_return_gas: bool,
}

impl View<'_> {
    #[inline]
    fn at_move_target_ref(&self, r: &Unit) -> bool {
        let s = r.flingy.sprite;
        let pos = if s.is_some() {
            self.sprites[s].pos
        } else {
            r.flingy.position
        };
        pos == r.flingy.move_target.pos
    }

    #[inline]
    fn blocks_unit_ref(&self, c: &Unit) -> bool {
        let sf = c.status_flags;
        if c.pathing_flags & 1 == 0 || sf & status::NO_COLLIDE != 0 {
            return false;
        }
        if sf & PASSABLE_BY_ENEMIES != 0 && self.mover_alliances[usize::from(c.player)] == 0 {
            return false;
        }
        if self.mover_is_larva {
            return sf & status::GROUNDED_BUILDING != 0;
        }
        if c.unit_id.0 == LARVA {
            return false;
        }
        if !self.mover_is_gathering {
            return true;
        }
        sf & status::GROUNDED_BUILDING != 0
            || (sf & status::GATHERING != 0
                && c.order.0 == HARVEST_GAS_INSIDE
                && self.mover_not_return_gas)
    }

    #[inline]
    fn blocks_unit(&self, candidate: Slot) -> bool {
        candidate != self.mover && self.blocks_unit_ref(&self.units[candidate])
    }
}

impl Units for View<'_> {
    fn finder_len(&self, axis: Axis) -> usize {
        self.finder.axis_len(axis as usize)
    }

    fn finder_entry(&self, axis: Axis, index: usize) -> (Slot, i32, bool) {
        self.finder.axis_entry(axis as usize, index)
    }

    fn finder_across(&self, axis: Axis, index: usize) -> [i32; 2] {
        self.finder.axis_across(axis as usize, index)
    }

    #[inline]
    fn copy_unit_edges(
        &self,
        area: [i32; 4],
        pos: (i32, i32),
        o: [i32; 4],
        mut accept: impl FnMut(Slot) -> bool,
        mut emit: impl FnMut(usize, i16, i16, i16),
    ) -> bool {
        self.finder
            .copy_unit_edges(area, pos, o, &mut accept, &mut emit)
    }

    fn finder_lower_bound(&self, axis: Axis, coord: i32) -> usize {
        self.finder.lower_bound(axis as usize, coord)
    }

    fn finder_box(&self, unit: Slot) -> FinderBox {
        self.finder.stored_box(unit).unwrap_or(FinderBox {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        })
    }

    fn collision_rect(&self, unit: Slot) -> FinderBox {
        let u = &self.units[unit];
        let p = u.flingy.position;
        let [l, t, r, b] = units::BOUNDS[u.unit_id.index()];
        FinderBox {
            left: i32::from(p.x.wrapping_sub(l)),
            top: i32::from(p.y.wrapping_sub(t)),
            right: i32::from(p.x.wrapping_add(r)),
            bottom: i32::from(p.y.wrapping_add(b)),
        }
    }

    #[inline]
    fn blocks_pathing(&self, candidate: Slot) -> bool {
        if candidate == self.mover {
            return false;
        }
        let c = &self.units[candidate];
        self.blocks_unit_ref(c)
            && !is_door(c.unit_id.0)
            && (self.include_unreached || candidate == self.exempt || self.at_move_target_ref(c))
    }

    /// `find_unit_collision_candidates_at_position` (unit-finder.md 4.1 table):
    /// the border query of the largest unit size around the point, keeping units whose box grown
    /// by the mover's opposite extents plus 1 contains it.
    fn collision_candidate(&mut self, at: Point) -> Option<Slot> {
        let (mw, mh) = crate::finder::max_extents();
        let (hw, hh) = (mw / 2 + 1, mh / 2 + 1);
        let rect = Rect::new(
            at.x.wrapping_sub(hw),
            at.y.wrapping_sub(hh),
            at.x.wrapping_add(hw),
            at.y.wrapping_add(hh),
        );
        let e = extents_of(self.units[self.mover].unit_id);
        let (x, y) = (i32::from(at.x), i32::from(at.y));
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let first = found.iter().copied().find(|&c| {
            let Some(b) = self.finder.stored_box(c) else {
                return false;
            };
            b.left - i32::from(e.right) - 1 <= x
                && x <= b.right + i32::from(e.left) + 1
                && b.top - i32::from(e.bottom) - 1 <= y
                && y <= b.bottom + i32::from(e.top) + 1
                && self.blocks_pathing(c)
        });
        found.clear();
        self.query.give(found);
        first
    }

    fn is_beacon(&self, unit: Slot) -> bool {
        matches!(self.units[unit].unit_id.0, 0xc2..=0xc7)
    }

    fn area_blockers(&mut self, rect: Rect, f: &mut dyn FnMut(Slot, FinderBox, Extents)) {
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        for &c in &found {
            if self.blocks_unit(c)
                && let Some(b) = self.finder.stored_box(c)
            {
                f(c, b, extents_of(self.units[c].unit_id));
            }
        }
        found.clear();
        self.query.give(found);
    }

    fn pathing_overlaps(&mut self, rect: Rect, f: &mut dyn FnMut(Slot, FinderBox)) {
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        for &c in &found {
            if c != self.mover {
                let u = &self.units[c];
                if self.blocks_unit_ref(u)
                    && !is_door(u.unit_id.0)
                    && let Some(b) = self.finder.stored_box(c)
                {
                    f(c, b);
                }
            }
        }
        found.clear();
        self.query.give(found);
        self.include_unreached = false;
    }

    fn blocker_state(&self, unit: Slot) -> BlockerState {
        let u = &self.units[unit];
        BlockerState {
            can_move: u.status_flags & status::CAN_MOVE != 0,
            at_move_target: self.at_move_target_ref(u),
            movement_state: u.movement_state,
            landed_building: u.status_flags & status::GROUNDED_BUILDING != 0,
        }
    }
}

impl Game {
    /// `unit_blocks_movement_of_unit(candidate, mover)`.
    pub(crate) fn blocks_movement(&self, candidate: Slot, mover: Slot) -> bool {
        blocks(&self.units, &self.players, candidate, mover)
    }

    /// Run `f` with the pathing view for `mover`, the terrain, the searcher and the path pool.
    fn with_view<R>(
        &mut self,
        mover: Slot,
        exempt: Slot,
        include_unreached: bool,
        f: impl FnOnce(&crate::terrain::Terrain, &mut View<'_>, &mut PathCtx<'_>) -> R,
    ) -> Option<R> {
        let terrain = self.world.terrain()?;
        let searcher = self.searcher.as_deref_mut()?;
        let m = &self.units[mover];
        let mut view = View {
            finder: &mut self.finder,
            units: &self.units,
            sprites: &self.sprites,
            query: &mut self.query,
            mover,
            exempt,
            include_unreached,
            mover_alliances: &self.players.alliances[usize::from(m.player)],
            mover_is_larva: m.unit_id.0 == LARVA,
            mover_is_gathering: m.status_flags & status::GATHERING != 0,
            mover_not_return_gas: m.order.0 != RETURN_GAS,
        };
        let mut ctx = PathCtx {
            searcher,
            pool: &mut self.paths,
            rng: &mut self.rng,
        };
        Some(f(terrain, &mut view, &mut ctx))
    }

    /// The unit's fields pathfinding reads, with the halt distance left 0: only a route search
    /// reads it, so [`Game::make_path`] fills it in once the keep test has refused.
    pub(crate) fn path_unit(&self, unit: Slot) -> PathUnit {
        let u = &self.units[unit];
        let f = &u.flingy;
        PathUnit {
            position: self.unit_pos(unit),
            extents: extents_of(u.unit_id),
            ground: u.status_flags & status::GROUND_UNIT != 0,
            path: u.path,
            move_target: f.move_target.pos,
            move_target_unit: f.move_target.unit.get(),
            next_waypoint: f.next_waypoint,
            facing_target: f.facing_target,
            flingy_flags: f.flags,
            movement_control: f.movement_type,
            movement_direction: f.movement_direction,
            target_direction: f.target_direction,
            immovable: u.status_flags & status::IMMOVABLE != 0,
            halt_distance: 0,
        }
    }

    /// The unit's fields the keep test reads, as [`Game::path_unit`] has them.
    fn keep_unit(&self, unit: Slot) -> KeepUnit {
        let f = &self.units[unit].flingy;
        KeepUnit {
            position: self.unit_pos(unit),
            path: self.units[unit].path,
            move_target: f.move_target.pos,
            movement_control: f.movement_type,
            movement_direction: f.movement_direction,
            target_direction: f.target_direction,
        }
    }

    /// Write back what pathfinding may have changed.
    fn store_path_unit(&mut self, unit: Slot, p: &PathUnit) {
        let u = &mut self.units[unit];
        u.path = p.path;
        let f = &mut u.flingy;
        f.move_target.pos = p.move_target;
        f.next_waypoint = p.next_waypoint;
        f.facing_target = p.facing_target;
        f.flags = p.flingy_flags;
        if p.immovable {
            u.status_flags |= status::IMMOVABLE;
        } else {
            u.status_flags &= !status::IMMOVABLE;
        }
    }

    /// `make_path` (pathfinding.md 1.2) toward the unit's move target. `exempt` is
    /// the unit a repath ignores; `include_unreached` counts moving units as obstacles
    /// (RepathMovers). False only when a ground unit failed to path.
    pub(crate) fn make_path(&mut self, unit: Slot, exempt: Slot, include_unreached: bool) -> bool {
        // Both branches begin with the keep test, which writes nothing; FollowPath asks every
        // frame, so the common answer is settled before anything else is gathered.
        let Some(terrain) = self.world.terrain() else {
            self.mark_inexact(Inexact::Unsupported("pathing on a game with no map"));
            return true;
        };
        // (A ground unit's search also needs the searcher; without one it is reported below.)
        let ground = self.units[unit].status_flags & status::GROUND_UNIT != 0;
        if (!ground || self.searcher.is_some())
            && self.units[unit].path.is_some()
            && keeps_waypoint(terrain, &self.paths, &self.keep_unit(unit))
        {
            return true;
        }
        let mut p = self.path_unit(unit);
        p.halt_distance = super::integrate::stopping_distance(&self.units[unit].flingy);
        let target = p.move_target;
        if !p.ground {
            self.update_move_target_position(unit, target);
            let pos = self.unit_pos(unit);
            let current = self.units[unit].path;
            self.units[unit].path = self.paths.single_step(current, pos, target);
            return true;
        }
        let motion = self.units[unit].flingy.move_target.unit.get().map(|t| {
            let f = &self.units[t].flingy;
            TargetMotion {
                moving: f.flags & fl::MOVING != 0,
                position: self.unit_pos(t),
                movement_direction: f.movement_direction,
            }
        });
        let frame = self.frame;
        let result = self.with_view(unit, exempt, include_unreached, |terrain, view, ctx| {
            make_path_after_keep(
                ctx.searcher,
                terrain,
                view,
                ctx.pool,
                &mut p,
                target,
                motion,
                frame,
            )
        });
        let Some(ok) = result else {
            self.mark_inexact(Inexact::Unsupported("pathing on a game with no map"));
            return true;
        };
        self.store_path_unit(unit, &p);
        ok
    }

    /// `unit_move_to_legal_position_if_needed` (pathfinding.md 1.10). True if it
    /// built a path out.
    pub(crate) fn move_to_legal_position(&mut self, unit: Slot) -> bool {
        let u = &self.units[unit];
        let m = LegalUnit {
            position: self.unit_pos(unit),
            extents: extents_of(u.unit_id),
            ground: u.status_flags & status::GROUND_UNIT != 0,
            uninterruptible: u.status_flags & (status::ORDER_NOT_INTERRUPTIBLE | status::NO_BREAK)
                != 0,
            flingy_flag_8: u.flingy.flags & fl::NO_WALK_ANIM_OR_ATTACKING != 0,
            movement_direction: u.flingy.movement_direction,
            move_target: u.flingy.move_target.pos,
        };
        let mut clearance = u.clearance;
        let Some(legal) = self.with_view(unit, Slot::NONE, false, |terrain, view, ctx| {
            find_legal_position(terrain, view, ctx.rng, &m, &mut clearance)
        }) else {
            self.mark_inexact(Inexact::Unsupported("pathing on a game with no map"));
            return false;
        };
        self.units[unit].clearance = clearance;
        match legal {
            Legal::Clear => false,
            Legal::Collision => {
                self.units[unit].status_flags |= status::COLLISION;
                false
            }
            Legal::Undefined => {
                self.mark_inexact(Inexact::NonStock(
                    "legal-position search off a walled region",
                ));
                false
            }
            Legal::MoveTo(p) => {
                self.free_unit_path(unit);
                if self.at_move_target(unit) || self.units[unit].flingy.flags & fl::COASTING != 0 {
                    self.update_move_target_position(unit, p);
                } else {
                    let f = &mut self.units[unit].flingy;
                    f.facing_target = p;
                    if f.next_waypoint != p {
                        f.next_waypoint = p;
                        f.flags |= fl::TURN_PENDING;
                    }
                }
                let pos = self.unit_pos(unit);
                let u = &mut self.units[unit];
                u.path = self.paths.single_step(None, pos, p);
                u.clearance = Rect::new(0, 0, 0, 0);
                true
            }
        }
    }

    /// `unit_pathing_blocks_movement_delta` whatever the unit's ground flag:
    /// the clearance rect and the segment test.
    pub(crate) fn pathing_blocks_delta(&mut self, unit: Slot, d: (i16, i16)) -> bool {
        let pos = self.unit_pos(unit);
        let Some(terrain) = self.world.terrain() else {
            self.mark_inexact(Inexact::Unsupported("terrain test on a game with no map"));
            return false;
        };
        let u = &mut self.units[unit];
        step_blocked(
            terrain.contours(),
            extents_of(u.unit_id),
            &mut u.clearance,
            pos,
            d,
        )
    }

    /// `unit_movement_is_blocked_by_terrain`: the step test for a ground unit,
    /// the map bounds for any other.
    pub(crate) fn step_blocked_by_terrain(&mut self, unit: Slot, d: (i16, i16)) -> bool {
        let pos = self.unit_pos(unit);
        let Some(terrain) = self.world.terrain() else {
            self.mark_inexact(Inexact::Unsupported("terrain test on a game with no map"));
            return false;
        };
        let u = &mut self.units[unit];
        let e = extents_of(u.unit_id);
        if u.status_flags & status::GROUND_UNIT == 0 {
            return step_blocked_air(MapSize::of(terrain), e, pos, d);
        }
        step_blocked(terrain.contours(), e, &mut u.clearance, pos, d)
    }

    /// `find_blocking_unit_or_terrain_at_position` (pathfinding.md 1.8.1) for the mover at `p`.
    pub(crate) fn point_blocked(&mut self, unit: Slot, p: Point) -> Blocked {
        let e = extents_of(self.units[unit].unit_id);
        self.with_view(unit, Slot::NONE, false, |terrain, view, _| {
            blocked_at(terrain, view, e, p)
        })
        .unwrap_or(Blocked::Free)
    }

    /// Whether the unit has no sprite or its sprite is hidden.
    pub(crate) fn sprite_hidden(&self, unit: Slot) -> bool {
        let s = self.units[unit].flingy.sprite;
        s.is_none() || self.sprites[s].flags & sprite_flags::HIDDEN != 0
    }
}

/// The mutable pathfinding state a call needs besides the view.
pub(crate) struct PathCtx<'a> {
    pub searcher: &'a mut crate::path::Searcher,
    pub pool: &'a mut crate::path::PathPool,
    pub rng: &'a mut crate::rng::Rng,
}
