//! Building placement validity (`construction.md` 1.1, `update_building_placement_state`) and the
//! Build command (`commands.md` 4.5).
//!
//! Only the result's zero-ness is simulation; the nonzero codes are kept because they are
//! cheap and make tests readable.

use crate::events::{Action, Phase, Refusal, point};
use crate::finder::Rect;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::setup::player_kind;
use crate::sprite::sprite_flags;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::special_ability;
use broodling_rules::{OrderId, UnitId};

/// Tile flags read here.
const OCCUPIED: u32 = 0x0800_0000;
const CREEP: u32 = 0x0040_0000;
/// Terrain masks of the tile pass: partially walkable and unbuildable, and creep for non-Zerg.
const ZERG_MASK: u32 = 0x2080_0000;
const OTHER_MASK: u32 = 0x20c0_0000;
const VESPENE_GEYSER: u16 = 0xbc;
const NYDUS_CANAL: u16 = 0x86;

/// The gas buildings: Refinery, Extractor, Assimilator.
const fn is_gas_building(id: u16) -> bool {
    matches!(id, 0x6e | 0x95 | 0x9d)
}

fn rules_flags(id: UnitId) -> u32 {
    units::SPECIAL_ABILITY_FLAGS[id.index()]
}

/// Whether a finder box overlaps the tile at `(x, y)` (pixels of its top-left corner):
/// `L < X + 32`, `R > X`, `T < Y + 32`, `B > Y`.
fn overlaps_tile(b: crate::finder::FinderBox, x: i32, y: i32) -> bool {
    b.left < x + 32 && b.right > x && b.top < y + 32 && b.bottom > y
}

impl Game {
    /// The fog bits of a player (`get_player_visible_tile_flag`, `_explored_`): "not visible"
    /// and "not explored", both 0 unless the player's record type is human.
    fn fog_bits(&self, player: u8) -> (u32, u32) {
        if self.players.kinds.get(usize::from(player)) == Some(&player_kind::HUMAN) {
            (1 << player, 1 << (u32::from(player) + 8))
        } else {
            (0, 0)
        }
    }

    /// `update_building_placement_state(builder, player, tx, ty, type, _, also_invisible = 0,
    /// include_invisible, force = 0)`: 0 when the building may be placed.
    pub(crate) fn placement_state(
        &mut self,
        builder: Slot,
        player: u8,
        tx: i16,
        ty: i16,
        building: UnitId,
        include_invisible: bool,
    ) -> u8 {
        let spot = (tx, ty, building);
        self.placement_state_forced(builder, player, spot, include_invisible, false)
    }

    /// The same with `force`, which a Drone passes (1.1.6): fogged tiles are tested for creep
    /// and units as if visible.
    pub(crate) fn placement_state_forced(
        &mut self,
        builder: Slot,
        player: u8,
        spot: (i16, i16, UnitId),
        include_invisible: bool,
        force: bool,
    ) -> u8 {
        self.placement_state_with(builder, builder, player, spot, include_invisible, force)
    }

    /// The computer AI's form (`ai_update_building_placement_state`):
    /// `update_building_placement_state(null, player, tx, ty, type, 0, 0, 1, 0)` while the global
    /// `ai_building_placement_worker` holds `worker`. With no builder there is no reachability
    /// step (2) and no Nydus exit pass; the unit pass (step 6) takes the worker as its builder, so
    /// the worker never blocks and invisibility is judged by its owner; invisible units block.
    pub(crate) fn placement_state_for_ai(
        &mut self,
        worker: Slot,
        player: u8,
        spot: (i16, i16, UnitId),
    ) -> u8 {
        self.placement_state_with(Slot::NONE, worker, player, spot, true, false)
    }

    /// `update_building_placement_state` with the builder of steps 2 and 1.1.2 (`builder`)
    /// apart from the one the unit pass sees (`unit_builder`, step 6).
    fn placement_state_with(
        &mut self,
        builder: Slot,
        unit_builder: Slot,
        player: u8,
        (tx, ty, building): (i16, i16, UnitId),
        include_invisible: bool,
        force: bool,
    ) -> u8 {
        let [pw, ph] = units::PLACEBOX_SIZE[building.index()].map(i32::from);
        let (tw, th) = (pw / 32, ph / 32);
        let (mw, mh) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        let (tx, ty) = (i32::from(tx), i32::from(ty));
        if tx < 0 || ty < 0 || tx + tw > mw || ty + th > mh {
            return 3;
        }
        if builder.is_some() {
            let b = &self.units[builder];
            let landed = b.status_flags & status::GROUNDED_BUILDING != 0;
            let air = b.status_flags & status::FLYING != 0;
            if !landed && !air && !self.same_pathing_group(builder, tx * 32, ty * 32) {
                return 7;
            }
        }
        let (nv, ne) = self.fog_bits(player);
        if is_gas_building(building.0) {
            return self.gas_placement(tx, ty, nv, ne);
        }
        let rf = rules_flags(building);
        if rf & special_ability::REQUIRES_PSI != 0
            && !self.has_pylon_power_at(building, tx * 32 + pw / 2, ty * 32 + ph / 2, player)
        {
            return 6;
        }
        // A Nydus exit (the builder is a canal) needs creep on every tile, seen or not.
        let exit = builder.is_some() && self.units[builder].unit_id.0 == NYDUS_CANAL;
        let zerg = units::STAR_EDIT_GROUP_FLAGS[building.index()] & 1 != 0;
        let mut codes = [0u8; 8 * 6];
        let mut t = 0;
        for row in 0..th {
            for col in 0..tw {
                let i = ((ty + row) * mw + tx + col) as usize;
                let f = self.world.tile_flag(i);
                let code = if f & ne != 0 {
                    0xa
                } else if exit {
                    u8::from(f & CREEP == 0) * 5
                } else if rf & special_ability::REQUIRES_CREEP != 0 {
                    u8::from((force || f & nv == 0) && f & CREEP == 0) * 5
                } else {
                    let mask = if zerg { ZERG_MASK } else { OTHER_MASK };
                    let beacon = (0xc2..=0xc7).contains(&building.0) && f & 0x8000_0000 != 0;
                    if f & nv == 0 && f & mask != 0 && !beacon {
                        4
                    } else if rf & special_ability::RESOURCE_DEPOT != 0
                        && self.resource_too_close(tx + col, ty + row)
                    {
                        2
                    } else {
                        0
                    }
                };
                if let Some(c) = codes.get_mut((row * tw + col) as usize) {
                    *c = code;
                }
                t = t.max(code);
            }
        }
        // A forced test sees every tile as visible to the unit pass.
        let nv_units = if force { 0 } else { nv };
        let u = self.unit_pass(
            unit_builder,
            building,
            tx,
            ty,
            nv_units,
            include_invisible,
            &codes,
        );
        t.max(u)
    }

    /// `check_unit_type_building_placement`, Create Unit's test: no builder and no
    /// fog. A tile is 4 when its flags meet the terrain mask with occupied added (beacons exempt
    /// on the tiles flagged for them), else 2 for a resource depot too close to a resource; no
    /// creep, psi or geyser rule. Then the unit pass, invisible units included.
    pub(crate) fn trigger_placement_state(
        &mut self,
        player: u8,
        tx: i16,
        ty: i16,
        building: UnitId,
    ) -> u8 {
        let [pw, ph] = units::PLACEBOX_SIZE[building.index()].map(i32::from);
        let (tw, th) = (pw / 32, ph / 32);
        let (mw, mh) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        let (tx, ty) = (i32::from(tx), i32::from(ty));
        if tx < 0 || ty < 0 || tx + tw > mw || ty + th > mh {
            return 3;
        }
        let rf = rules_flags(building);
        let zerg = units::STAR_EDIT_GROUP_FLAGS[building.index()] & 1 != 0;
        let mask = OCCUPIED | if zerg { ZERG_MASK } else { OTHER_MASK };
        let mut codes = [0u8; 8 * 6];
        let mut t = 0;
        for row in 0..th {
            for col in 0..tw {
                let f = self.world.flags[((ty + row) * mw + tx + col) as usize];
                let beacon = (0xc2..=0xc7).contains(&building.0) && f & 0x8000_0000 != 0;
                let code = if f & mask != 0 && !beacon {
                    4
                } else if rf & special_ability::RESOURCE_DEPOT != 0
                    && self.resource_too_close(tx + col, ty + row)
                {
                    2
                } else {
                    0
                };
                if let Some(c) = codes.get_mut((row * tw + col) as usize) {
                    *c = code;
                }
                t = t.max(code);
            }
        }
        let nv = self.fog_bits(player).0;
        let u = self.unit_pass(Slot::NONE, building, tx, ty, nv, true, &codes);
        t.max(u)
    }

    /// The placement a Drone Land with nothing queued tests at the tile of `at`
    /// (`construction.md` 1.5.2): only the map bounds (3) and, for a builder on the ground, the
    /// pathing group (7) can refuse it.
    pub(crate) fn placement_state_nothing_queued(&self, builder: Slot, at: Point) -> u8 {
        let (tx, ty) = (i32::from(at.x) / 32, i32::from(at.y) / 32);
        let (mw, mh) = (
            i32::from(self.world.width()),
            i32::from(self.world.height()),
        );
        if tx < 0 || ty < 0 || tx > mw || ty > mh {
            return 3;
        }
        let b = &self.units[builder];
        let landed = b.status_flags & status::GROUNDED_BUILDING != 0;
        let air = b.status_flags & status::FLYING != 0;
        if !landed && !air && !self.same_pathing_group(builder, tx * 32, ty * 32) {
            return 7;
        }
        0
    }

    /// `unit_can_path_to_position` for a ground builder: the same region group.
    fn same_pathing_group(&self, unit: Slot, x: i32, y: i32) -> bool {
        let Some(t) = self.world.terrain() else {
            return true;
        };
        let p = self.unit_pos(unit);
        let r = t.regions();
        r.group_at(p.x as u16, p.y as u16) == r.group_at(x as u16, y as u16)
    }

    /// The depot test of the tile pass: a resource container's x edge within
    /// `[tile_x - 96, tile_y - 96, tile_x + 128, tile_y + 128]` (border query).
    fn resource_too_close(&mut self, col: i32, row: i32) -> bool {
        let x0 = ((col + 4) * 32 - 0xe0) as i16;
        let y0 = ((row + 4) * 32 - 0xe0) as i16;
        let rect = Rect::new(x0, y0, x0.wrapping_add(0xe0), y0.wrapping_add(0xe0));
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let hit = found.iter().any(|&u| {
            rules_flags(self.units[u].unit_id) & special_ability::RESOURCE_CONTAINER != 0
        });
        found.clear();
        self.query.give(found);
        hit
    }

    /// `check_gas_building_placement` (1.1.3): the geyser's footprint, explored, and a geyser
    /// at its center unless no tile of it is visible.
    fn gas_placement(&mut self, tx: i32, ty: i32, nv: u32, ne: u32) -> u8 {
        let [pw, ph] = units::PLACEBOX_SIZE[usize::from(VESPENE_GEYSER)].map(i32::from);
        let mw = i32::from(self.world.width());
        let mut any_visible = false;
        for row in 0..ph / 32 {
            for col in 0..pw / 32 {
                let f = self.world.tile_flag(((ty + row) * mw + tx + col) as usize);
                if f & ne != 0 {
                    return 0xa;
                }
                any_visible |= f & nv == 0;
            }
        }
        if nv != 0 && !any_visible {
            return 0;
        }
        let (x, y) = (tx * 32 + pw / 2, ty * 32 + ph / 2);
        // `find_units_containing_point_by_position_search`: the units whose box holds the point.
        let rect = Rect::new(x as i16, y as i16, x as i16, y as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        let hit = found.iter().any(|&u| {
            let p = self.unit_pos(u);
            self.units[u].unit_id.0 == VESPENE_GEYSER
                && i32::from(p.x) / 32 == x / 32
                && i32::from(p.y) / 32 == y / 32
        });
        found.clear();
        self.query.give(found);
        if hit { 0 } else { 8 }
    }

    /// `check_building_placement_unit_collisions` (1.1.5): one border query over the new
    /// building's collision box, then each footprint tile whose tile code is 0 and which is
    /// visible.
    #[allow(clippy::too_many_arguments)] // The binary's own argument list, kept flat.
    fn unit_pass(
        &mut self,
        builder: Slot,
        building: UnitId,
        tx: i32,
        ty: i32,
        nv: u32,
        include_invisible: bool,
        codes: &[u8],
    ) -> u8 {
        let [pw, ph] = units::PLACEBOX_SIZE[building.index()].map(i32::from);
        let [l, t, r, b] = units::BOUNDS[building.index()].map(i32::from);
        let (cx, cy) = (tx * 32 + pw / 2, ty * 32 + ph / 2);
        let rect = Rect::new(
            (cx - l) as i16,
            (cy - t) as i16,
            (cx + r) as i16,
            (cy + b) as i16,
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let mw = i32::from(self.world.width());
        let addon = rules_flags(building) & special_ability::ADDON != 0;
        let builder_player = if builder.is_some() {
            self.units[builder].player
        } else {
            0
        };
        let mut worst = 0u8;
        for row in 0..ph / 32 {
            for col in 0..pw / 32 {
                if codes.get((row * (pw / 32) + col) as usize) != Some(&0) {
                    continue;
                }
                let f = self.world.tile_flag(((ty + row) * mw + tx + col) as usize);
                if f & nv != 0 {
                    continue;
                }
                let (x, y) = ((tx + col) * 32, (ty + row) * 32);
                if f & OCCUPIED != 0 && !self.builder_covers(builder, x, y) {
                    worst = worst.max(4);
                    continue;
                }
                let blocker = found.iter().copied().find(|&u| {
                    let v = &self.units[u];
                    let invisible = v.status_flags & status::INVISIBILITY != 0
                        && v.detection_status & (1 << builder_player) == 0;
                    (!addon || v.status_flags & status::CAN_MOVE == 0)
                        && u != builder
                        && v.status_flags & (status::FLYING | status::GROUNDED_BUILDING) == 0
                        && !matches!(v.unit_id.0, 0xca | 0x69)
                        && !self.sprite_hidden(u)
                        && (!invisible || include_invisible)
                        && self
                            .finder
                            .stored_box(u)
                            .is_some_and(|fb| overlaps_tile(fb, x, y))
                });
                if let Some(u) = blocker {
                    let v = &self.units[u];
                    let invisible = v.status_flags & status::INVISIBILITY != 0
                        && v.detection_status & (1 << builder_player) == 0;
                    worst = worst.max(if invisible { 1 } else { 4 });
                }
            }
        }
        found.clear();
        self.query.give(found);
        worst
    }

    /// The occupied-tile exemption: the builder is a shown landed building other than a Nydus
    /// Canal whose finder box overlaps the tile.
    fn builder_covers(&self, builder: Slot, x: i32, y: i32) -> bool {
        if builder.is_none() {
            return false;
        }
        let b = &self.units[builder];
        let sprite = b.flingy.sprite;
        b.status_flags & status::GROUNDED_BUILDING != 0
            && b.unit_id.0 != NYDUS_CANAL
            && sprite.is_some()
            && self.sprites[sprite].flags & sprite_flags::HIDDEN == 0
            && self
                .finder
                .stored_box(builder)
                .is_some_and(|fb| overlaps_tile(fb, x, y))
    }

    /// `check_unit_resources_and_supply(player, type, 1, 1)`.
    pub(crate) fn can_afford(&self, player: u8, ty: UnitId) -> bool {
        self.check_unit_resources_and_supply(player, ty, true)
    }

    /// [`Self::can_afford`] for the queued type of an SCV or Probe at its site, which may be
    /// the None id. With nothing queued a failing check sends the builder to its next order, as
    /// here; a passing one is not built, and the run is marked inexact.
    pub(crate) fn can_afford_queued(&mut self, player: u8, ty: UnitId) -> bool {
        if ty.0 < crate::production::NO_UNIT {
            return self.can_afford(player, ty);
        }
        if self.none_unit_cost(player).is_some() {
            self.mark_inexact(crate::game::Inexact::NonStock(
                "an SCV or Probe at its site with nothing queued",
            ));
        }
        false
    }

    /// `spend_cached_resources`: the type's minerals and gas.
    pub(crate) fn spend_unit_cost(&mut self, player: u8, ty: UnitId) {
        let p = usize::from(player);
        let (minerals, gas) = (self.unit_minerals(ty.index()), self.unit_gas(ty.index()));
        let pl = &mut self.players;
        pl.minerals[p] = pl.minerals[p].wrapping_sub(u32::from(minerals));
        pl.gas[p] = pl.gas[p].wrapping_sub(u32::from(gas));
    }

    /// Build (0x0c, `recv_build`).
    pub(crate) fn command_build(&mut self, player: u8, order: OrderId, tile: Point, ty: UnitId) {
        let (sel, n) = self.command_selection();
        if n != 1 || ty.index() >= units::COUNT {
            return;
        }
        let unit = sel[0];
        if tile.x as u16 >= self.world.width() || tile.y as u16 >= self.world.height() {
            return;
        }
        let allowed = match order.0 {
            0x19 | 0x1e | 0x1f | 0x20 | 0x24 => {
                self.check_unit_requirements(ty, player, unit)
                    && self.check_order_requirements(order, player, unit)
            }
            0x2e | 0x47 => {
                self.units[unit].unit_id == ty && self.check_order_requirements(order, player, unit)
            }
            0x9b => {
                self.triggers.elapsed_seconds <= 0x258
                    && self.units[unit].unit_id == ty
                    && self.check_order_requirements(order, player, unit)
            }
            _ => false,
        };
        let action = if order.0 == 0x47 {
            Action::Land(ty.0)
        } else {
            Action::Build(ty.0)
        };
        let site = point(crate::events::building_center(ty, tile.x, tile.y));
        if !allowed {
            return self.event_build_declined(unit, player, order, action, site);
        }
        // `execute_build_command`, whatever the order: placement at the tile, or
        // for an add-on type the builder's own placement at the tile less the add-on position;
        // the order goes to the center of what was placed.
        let owner = self.units[unit].player;
        let code = self.placement_state(unit, owner, tile.x, tile.y, ty, false);
        if code != 0 {
            let reason = Refusal::Placement(code);
            return self.event_refused(unit, action, site, Phase::Command, reason);
        }
        let at = if rules_flags(ty) & special_ability::ADDON != 0 {
            let i = ty.index().wrapping_sub(units::ADDON_SIZE_FIRST);
            let [ax, ay] = units::ADDON_SIZE.get(i).copied().unwrap_or([0, 0]);
            let (bx, by) = (tile.x - ax / 32, tile.y - ay / 32);
            let b = self.units[unit].unit_id;
            let code = self.placement_state(unit, owner, bx, by, b, false);
            if code != 0 {
                let reason = Refusal::Placement(code);
                return self.event_refused(unit, action, site, Phase::Command, reason);
            }
            let [pw, ph] = units::PLACEBOX_SIZE[b.index()];
            Point::new(bx * 32 + pw / 2, by * 32 + ph / 2)
        } else {
            let [pw, ph] = units::PLACEBOX_SIZE[ty.index()];
            Point::new(tile.x * 32 + pw / 2, tile.y * 32 + ph / 2)
        };
        self.issue_build_order(order, unit, at, ty);
    }

    /// `issue_build_order`: Land, a canal's exit and a beacon's move go at once,
    /// never queued; a Drone already landing or building ignores it; any other order needs the
    /// type's cost, and then the builder takes the type into its queue, or a building that
    /// builds a building takes it as its add-on type.
    fn issue_build_order(&mut self, order: OrderId, unit: Slot, at: Point, ty: UnitId) {
        let target = crate::flingy::Target {
            pos: at,
            unit: Slot::NONE,
        };
        if order.0 == 0x47 {
            return self.issue_immediate_order(unit, order, target, NO_FOW);
        }
        if self.drone_ignores_build(unit) {
            return;
        }
        if order.0 == 0x9b || (order.0 == 0x2e && self.units[unit].unit_id.0 == NYDUS_CANAL) {
            return self.issue_immediate_order(unit, order, target, NO_FOW);
        }
        let owner = self.units[unit].player;
        if !self.can_afford(owner, ty) {
            return self.event_unaffordable(unit, ty, point(at), Phase::Command);
        }
        self.issue_immediate_order(unit, order, target, NO_FOW);
        // `clear_build_queue` also returns the current slot to 0 (as for a Command Center's
        // Comsat Station).
        self.clear_build_queue(unit);
        let builder = rules_flags(self.units[unit].unit_id);
        if builder & special_ability::BUILDING == 0
            || rules_flags(ty) & special_ability::BUILDING == 0
        {
            self.prepare_build_unit(unit, ty);
        } else {
            self.units[unit].building.addon_type = ty.0;
        }
    }
}
