//! Changing a unit's type and owner in place (`construction.md` 2.3, 2.5; `death.md` 1.8):
//! `transform_unit`, `unit_changing_player`, and the geyser becoming a Refinery.

use super::status;
use crate::collision::is_subunit_type;
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::sprite::Placement;
use broodling_rules::generated::{orders, units};
use broodling_rules::{ImageId, UnitId};

const VESPENE_GEYSER: u16 = 0xbc;
/// units.dat special ability flag: a building.
const BUILDING: u32 = 0x1;
/// The image a converted geyser gets on top of its new type's.
const GAS_BUILDING_BASE: ImageId = ImageId(0x159);

impl Game {
    /// `transform_unit`: a new type in the same slot,
    /// keeping order, queue, timers and the second unit-specific block (resource amount,
    /// larva weights, gather links).
    pub(crate) fn transform_unit(&mut self, unit: Slot, to: UnitId) {
        let hidden = self.sprite_hidden(unit);
        if !hidden {
            self.end_collision_tracking(unit);
        }
        self.count_unit(unit, -1);
        let completed = self.units[unit].status_flags & status::COMPLETED != 0;
        if completed {
            self.count_completed(unit, -1, true);
        }
        let sprite = self.units[unit].flingy.sprite;
        let visibility = sprite.is_some().then(|| self.sprites[sprite].visibility);
        let pos = self.units[unit].flingy.position;
        let cloak = self.cloak_draw_state(unit);
        if !self.reinitialize_type(unit, to) {
            return self.mark_inexact(Inexact::Unsupported("a type change with no sprite"));
        }
        // Step 8 restores the draw state: the new sprite keeps the old one's visibility mask
        // (witnessed: a converted geyser seen only by its builder's player, Pole Star 3777).
        let new_sprite = self.units[unit].flingy.sprite;
        if let Some(v) = visibility
            && new_sprite.is_some()
        {
            self.set_sprite_visibility(new_sprite, v);
        }
        self.count_unit(unit, 1);
        if completed {
            self.count_completed(unit, 1, true);
        }
        if let Some(c) = cloak {
            self.restore_cloak_draw(unit, unit, c);
        }
        let u = &mut self.units[unit];
        if units::SPECIAL_ABILITY_FLAGS[to.index()] & BUILDING != 0
            && u.status_flags & status::INVISIBILITY != 0
        {
            self.set_secondary_order(unit, crate::orders::id::NOTHING);
            self.units[unit].status_flags &= !status::INVISIBILITY;
        }
        let clamped = self.clamp_type_position(to, pos);
        if clamped != pos {
            self.move_unit(unit, clamped);
        }
        if !hidden {
            self.begin_collision_tracking(unit);
        }
        self.transform_turret(unit);
        let u = &self.units[unit];
        let e = &u.effects;
        let timers = [
            e.matrix,
            e.lockdown,
            e.maelstrom,
            e.irradiate,
            u.ensnare_timer,
            e.stasis,
            e.plague,
            e.acid_spore_count,
        ];
        if timers.iter().any(|&t| t != 0) {
            // later: `unit_reapply_status_effects`.
            self.mark_inexact(Inexact::Unsupported("status effects across a type change"));
        }
    }

    /// A cloaked unit's draw state before a type change (`transform_unit_preserving_sprite_state`):
    ///its invisibility flags as a draw mode, and its main image's level and timer.
    fn cloak_draw_state(&self, unit: Slot) -> Option<(u8, u8, u8)> {
        let mode = ((self.units[unit].status_flags & status::INVISIBILITY) >> 8) as u8;
        if mode == 0 {
            return None;
        }
        let sprite = self.units[unit].flingy.sprite;
        let p = self.sprites[sprite]
            .main_image
            .get()
            .map_or_else(Default::default, |m| self.images[m].draw_param);
        Some((mode, p.level, p.timer))
    }

    /// The new sprite drawn as the old one was: mode 1 resumes a cloak, 2 a decloak, 3 shows it
    /// cloaked; then the detected family if the local view detects `detected` (the turret's
    /// parent for a turret).
    fn restore_cloak_draw(
        &mut self,
        unit: Slot,
        detected: Slot,
        (mode, level, timer): (u8, u8, u8),
    ) {
        let sprite = self.units[unit].flingy.sprite;
        self.set_unit_images_draw_function(sprite, mode, level, timer);
        if self.units[detected].detection_status & u32::from(self.local_visions) != 0 {
            self.draw_detected(sprite);
        }
    }

    /// The turret part of `transform_unit`: the subunit becomes the new type's subunit through
    /// the bare reinitialisation (no counters, collision, clamp or visibility restore), its sprite
    /// is marked a turret, its image offset is the parent's special overlay entry 0, and it takes
    /// the parent sprite's visibility mask.
    fn transform_turret(&mut self, parent: Slot) {
        let s = self.units[parent].subunit;
        if s.is_none() {
            return;
        }
        let new_sub = UnitId(units::SUB_UNIT_1[self.units[parent].unit_id.index()]);
        let cloak = self.cloak_draw_state(s);
        let saved = self.context.unit;
        self.context.unit = s;
        let ok = self.reinitialize_type(s, new_sub);
        self.context.unit = saved;
        if !ok {
            return self.mark_inexact(Inexact::Unsupported("a type change with no sprite"));
        }
        let ss = self.units[s].flingy.sprite;
        self.mark_turret_sprite(ss);
        if let Some(c) = cloak {
            self.restore_cloak_draw(s, parent, c);
        }
        let ps = self.units[parent].flingy.sprite;
        if let (Some(pm), Some(sm)) = (
            self.sprites[ps].main_image.get(),
            self.sprites[ss].main_image.get(),
        ) && let Some(offset) = self.overlay_offset(pm, 2, 0)
        {
            self.images[sm].offset = offset;
        }
        let v = self.sprites[ps].visibility;
        self.set_sprite_visibility(ss, v);
    }

    /// `transform_unit_reinitialize`: the new type in place, keeping order, state,
    /// target and the second unit-specific block; hp rescaled. False if no sprite was made.
    fn reinitialize_type(&mut self, unit: Slot, to: UnitId) -> bool {
        let u = &self.units[unit];
        let (order, state, target) = (u.order, u.order_state, u.order_target);
        let (old, old_hp) = (u.unit_id, u.flingy.hp);
        let (resource, larva) = (u.resource, u.larva_weights);
        let w = u.worker;
        self.units[unit].previous_unit_id = old.0;
        self.units[unit].previous_hp = ((old_hp >> 8) as u16).max(1);
        let sprite = self.units[unit].flingy.sprite;
        // The new sprite takes the old one's player byte, not the unit's:
        //an Egg given to player 11 by a leave hatches under its first owner's
        // sprite player (witnessed: fs2v2-f10745 frame 10802).
        let sprite_player = sprite.is_some().then(|| self.sprites[sprite].player);
        if sprite.is_some() {
            self.destroy_sprite(sprite);
            self.units[unit].flingy.sprite = Slot::NONE;
        }
        self.free_unit_path(unit);
        let pos = self.units[unit].flingy.position;
        let player = self.units[unit].player;
        if !self.initialize_unit_type(unit, to, pos.x, pos.y, player) {
            return false;
        }
        let new_sprite = self.units[unit].flingy.sprite;
        if let Some(p) = sprite_player
            && new_sprite.is_some()
        {
            self.sprites[new_sprite].player = p;
        }
        let u = &mut self.units[unit];
        u.resource = resource;
        u.larva_weights = larva;
        u.worker.harvest_target = w.harvest_target;
        u.worker.prev_awaiting = w.prev_awaiting;
        u.worker.next_awaiting = w.next_awaiting;
        u.status_flags &= !status::DISABLED;
        // `(M_new >> 8) * (hp >> 8) / (M_old >> 8) << 8`, 0 raised to 1; an old maximum below
        // one point (a turret's) gives 0x100.
        let m_new = units::HIT_POINTS[to.index()] >> 8;
        let m_old = units::HIT_POINTS[old.index()] >> 8;
        u.flingy.hp = if m_old == 0 {
            0x100
        } else {
            let hp = ((m_new.wrapping_mul(old_hp >> 8)) / m_old) << 8;
            if hp == 0 { 1 } else { hp }
        };
        self.update_strength(unit);
        let u = &mut self.units[unit];
        if orders::INTERRUPTIBLE[order.index()] == 0 {
            u.status_flags |= status::ORDER_NOT_INTERRUPTIBLE;
        } else {
            u.status_flags &= !status::ORDER_NOT_INTERRUPTIBLE;
        }
        u.status_flags &= !status::NO_BREAK;
        if u.status_flags & status::GROUNDED_BUILDING != 0 {
            let slot = usize::from(u.current_build_slot) % 5;
            u.build_queue[slot] = 0xe4;
        }
        u.order = order;
        u.order_state = state;
        u.order_target = target;
        let card = if u.status_flags & status::COMPLETED != 0 {
            to.0
        } else {
            0xe4
        };
        self.set_buttons(unit, card);
        true
    }

    /// The position clamp of a type's extents to the map (`move_unit`'s).
    pub(crate) fn clamp_type_position(&self, id: UnitId, p: Point) -> Point {
        let [l, t, r, b] = units::BOUNDS[id.index()].map(i32::from);
        let (mw, mh) = self.map_size_i32();
        let x = i32::from(p.x).max(l).min(mw - r - 1);
        let y = i32::from(p.y).max(t).min(mh - b - 33);
        Point::new(x as i16, y as i16)
    }

    /// `unit_changing_player(unit, q, score)`: counters off the old owner, to the
    /// head of the new owner's list, counters on (scored when `score`), the turret likewise.
    pub(crate) fn change_unit_player(&mut self, unit: Slot, q: u8, score: bool) {
        let old = self.units[unit].player;
        if old == q {
            return;
        }
        let completed = self.units[unit].status_flags & status::COMPLETED != 0;
        self.count_unit(unit, -1);
        if completed {
            self.count_completed(unit, -1, false);
        }
        self.units.players[usize::from(old)].unlink(&mut self.units.player_links, unit);
        self.units.players[usize::from(q)].push_head(&mut self.units.player_links, unit);
        self.units[unit].player = q;
        self.count_unit(unit, 1);
        if completed {
            self.count_completed(unit, 1, score);
        }
        // `clear_stale_weapon_target_references` acts only on orders that target with weapons,
        // and a resource has no attackers in a human game; reported if it could matter.
        if self.units[unit].order_target.unit.is_some() {
            self.mark_inexact(Inexact::Unsupported(
                "stale weapon targets on an owner change",
            ));
        }
        let sub = self.units[unit].subunit;
        if sub.is_some() && is_subunit_type(self.units[sub].unit_id) {
            self.change_unit_player(sub, q, score);
        }
    }

    /// `apply_to_unit_and_subunit_chain(unit, p)`: the sprite player of the unit
    /// and of each subunit-type unit down its subunit chain. (Each changed sprite's images are
    /// also marked for redraw, which is not kept.)
    pub(crate) fn set_sprite_player_chain(&mut self, unit: Slot, p: u8) {
        let mut cur = unit;
        loop {
            let sprite = self.units[cur].flingy.sprite;
            if sprite.is_some() {
                self.sprites[sprite].player = p;
            }
            cur = self.units[cur].subunit;
            if cur.is_none() || !is_subunit_type(self.units[cur].unit_id) {
                return;
            }
        }
    }

    /// `build_refinery(builder, type)` (inline in the SCV's Build): the geyser at
    /// the builder's target becomes the gas building, same slot, resources kept.
    pub(crate) fn build_refinery(&mut self, builder: Slot, ty: UnitId) -> Option<Slot> {
        let t = self.units[builder].order_target;
        let geyser = if t.unit.is_some() && self.units[t.unit].unit_id.0 == VESPENE_GEYSER {
            t.unit
        } else {
            self.geyser_in_tile(t.pos)?
        };
        self.count_completed(geyser, -1, true);
        self.units[geyser].status_flags &= !status::COMPLETED;
        let player = self.units[builder].player;
        self.change_unit_player(geyser, player, false);
        self.set_sprite_player_chain(geyser, player);
        self.transform_unit(geyser, ty);
        self.set_buttons(geyser, 0xe7);
        let sprite = self.units[geyser].flingy.sprite;
        if sprite.is_some() {
            self.create_image(sprite, GAS_BUILDING_BASE, (0, 0), Placement::AfterMain);
        }
        self.units[geyser].flingy.hp = (units::HIT_POINTS[ty.index()] as u32 / 10) as i32;
        Some(geyser)
    }

    /// The death of a visible gas building (`unit_death_cleanup`; `orders.md` 1.6.1
    /// step 5): an Extractor's footprint loses its creep at once, then the unit becomes a
    /// completed Vespene Geyser of player 11 with full hit points and its idle order set raw.
    pub(crate) fn gas_building_to_geyser(&mut self, unit: Slot) {
        let id = self.units[unit].unit_id;
        if id.0 == 0x95 {
            let p = self.unit_pos(unit);
            self.with_creep(|creep, _| creep.remove_unit_creep_area(id, p.x.into(), p.y.into()));
        }
        if self.units[unit].status_flags & status::COMPLETED != 0 {
            self.count_completed(unit, -1, false);
        }
        self.units[unit].status_flags &= !status::COMPLETED;
        let geyser = UnitId(VESPENE_GEYSER);
        self.transform_unit(unit, geyser);
        let u = &mut self.units[unit];
        u.order = broodling_rules::OrderId(units::HUMAN_AI_IDLE[geyser.index()]);
        u.order_target = crate::flingy::Target::default();
        u.order_state = 0;
        u.order_fow_unit = crate::orders::NO_FOW;
        u.flingy.hp = units::HIT_POINTS[geyser.index()];
        self.change_unit_player(unit, 11, false);
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.sprites[sprite].player = 11;
        }
        self.units[unit].status_flags |= status::COMPLETED;
        self.count_completed(unit, 1, true);
    }

    /// `find_unit_of_type_at_point_in_same_tile(0xBC, p)`: the first geyser of the
    /// point query whose position is in `p`'s tile.
    pub(crate) fn geyser_in_tile(&mut self, p: Point) -> Option<Slot> {
        let rect = crate::finder::Rect::new(p.x, p.y, p.x, p.y);
        let mut found = core::mem::take(&mut self.query);
        self.finder.area_query(rect, &mut found);
        let hit = found.iter().copied().find(|&u| {
            let q = self.unit_pos(u);
            self.units[u].unit_id.0 == VESPENE_GEYSER
                && q.x / 32 == p.x / 32
                && q.y / 32 == p.y / 32
        });
        found.clear();
        self.query = found;
        hit
    }
}
