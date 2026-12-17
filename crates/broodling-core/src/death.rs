//! Death (`death.md` 1.4, 1.5, 1.7, 1.12): the Die order, hiding and destroying a unit, the
//! death cleanup with its reference walks, and the dying-list pass that frees the slot.

use crate::flingy::Target;
use crate::game::Game;
use crate::list::Slot;
use crate::orders::id as order;
use crate::setup::player_kind;
use crate::sprite::{SpriteStep, sprite_flags};
use crate::unit::{REF_ACTIVE, REF_HIDDEN, status};
use broodling_rules::SpriteId;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;

/// Order flag 4: die without the Death animation.
pub(crate) const NO_DEATH_ANIMATION: u8 = 0x4;
/// Unit flag 0x80000000: the unit destroyed itself (scarab, spider mine, self-destruct).
pub(crate) const SELF_DESTRUCTED: u32 = 0x8000_0000;
/// Unit flag 0x4000: a creep update is pending on the dying list.
const CREEP_RETRY: u32 = 0x4000;
/// The hallucination's death sprite.
const HALLUCINATION_DEATH: SpriteId = SpriteId(0x176);
const BUNKER: u16 = 0x7d;

/// Rally-capable types (`unit_can_rally`), whose rally unit is cleared to a point.
fn can_rally(id: u16) -> bool {
    crate::command::can_rally(id)
}

impl Game {
    /// `order_die`, every frame, before the disabled test.
    pub(crate) fn order_die(&mut self, unit: Slot) {
        if self.units[unit].order_flags & NO_DEATH_ANIMATION != 0 {
            self.hide_unit(unit);
        }
        let sub = self.units[unit].subunit;
        if sub.is_some() && !crate::collision::is_subunit_type(self.units[unit].unit_id) {
            // `transfer_unit_order_to_unit`: the turret's main image moves to the
            // front of the parent's sprite, then the turret is destroyed.
            let (ss, ps) = (
                self.units[sub].flingy.sprite,
                self.units[unit].flingy.sprite,
            );
            if ss.is_some()
                && ps.is_some()
                && let Some(img) = self.sprites[ss].main_image.get()
            {
                self.wake_sprite(ss);
                self.wake_sprite(ps);
                self.sprites[ss].images.unlink(&mut self.image_links, img);
                self.fog_reserve.image_ended(ss.index());
                self.fog_reserve.image_linked(ps.index());
                self.sprites[ps]
                    .images
                    .push_head(&mut self.image_links, img);
                let i = &mut self.images[img];
                i.parent = ps;
                i.flags &= !crate::sprite::image_flags::DIRECTIONAL;
                self.sprites[ss].main_image = Slot::NONE;
            }
            self.destroy_unit(sub);
            self.units[unit].subunit = Slot::NONE;
        }
        self.units[unit].order_state = 1;
        if self.sprite_hidden(unit) {
            self.hide_unit(unit);
            self.destroy_unit(unit);
            return;
        }
        let u = &self.units[unit];
        if u.status_flags & status::HALLUCINATION != 0 && u.status_flags & SELF_DESTRUCTED == 0 {
            let sprite = u.flingy.sprite;
            let pos = u.flingy.position;
            let (elevation, visibility) = (
                self.sprites[sprite].elevation,
                self.sprites[sprite].visibility,
            );
            if let Some(s) =
                self.create_lone_sprite(HALLUCINATION_DEATH, pos.x.into(), pos.y.into(), 0)
            {
                self.set_sprite_elevation(s, elevation.wrapping_add(1));
                self.set_sprite_visibility(s, visibility);
            }
            self.hide_unit(unit);
            self.destroy_unit(unit);
            return;
        }
        self.unit_set_animation(unit, Animation::Death, true);
        self.unit_death_cleanup(unit);
    }

    /// `hide_unit`: references without the hidden walk, bullet references,
    /// selections, collision tracking, movement, active to hidden list, sprites hidden. A unit
    /// already hidden is left alone.
    pub(crate) fn hide_unit(&mut self, unit: Slot) {
        if self.sprite_hidden(unit) {
            return;
        }
        self.remove_references(unit, false);
        self.clear_bullet_references(unit);
        self.selections.remove_everywhere(unit);
        self.end_collision_tracking(unit);
        self.reset_unit_movement(unit);
        self.units.active_unlink(unit);
        self.units.hidden.insert_second(&mut self.units.links, unit);
        let sprite = self.units[unit].flingy.sprite;
        self.hide_sprite(sprite);
        let sub = self.units[unit].subunit;
        if sub.is_some() && self.units[sub].flingy.sprite.is_some() {
            let s = self.units[sub].flingy.sprite;
            self.hide_sprite(s);
        }
    }

    /// `destroy_unit`: the subunit first, then the cleanup and the sprite.
    pub(crate) fn destroy_unit(&mut self, unit: Slot) {
        let sub = self.units[unit].subunit;
        if sub.is_some() && !crate::collision::is_subunit_type(self.units[unit].unit_id) {
            self.destroy_unit(sub);
            self.units[unit].subunit = Slot::NONE;
        }
        self.unit_death_cleanup(unit);
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            self.destroy_sprite(sprite);
            self.units[unit].flingy.sprite = Slot::NONE;
        }
    }

    /// `unit_death_cleanup`.
    pub(crate) fn unit_death_cleanup(&mut self, unit: Slot) {
        self.event_unit_died(unit);
        let id = self.units[unit].unit_id;
        let rf = units::SPECIAL_ABILITY_FLAGS[id.index()];
        let completed = self.units[unit].status_flags & status::COMPLETED != 0;
        if crate::orders::uses_hangar(id.0) {
            self.clear_hangar_children(unit);
        } else if matches!(id.0, 0x01 | 0x10 | 0x64 | 0x68) {
            // A ghost's nuke dot gets its Death animation and is forgotten.
            self.end_nuke_dot(unit);
        } else {
            let completed_gas = matches!(id.0, 0x6e | 0x95 | 0x9d) && completed;
            if crate::command::is_mineral_field(id.0) || completed_gas {
                self.release_all_gatherers(unit);
            }
            match id.0 {
                0x49 | 0x55 if completed => self.unlink_hangar_child(unit),
                // A Nuclear Missile empties the silo it is connected to.
                0x0e => {
                    let silo = self.units[unit].connected;
                    if silo.is_some() && self.units[silo].unit_id.0 == 0x6c {
                        let b = &mut self.units[silo].building;
                        b.silo_nuke = Slot::NONE;
                        b.silo_ready = 0;
                    }
                }
                // A silo kills its missile; `silo_ready` is left as it was.
                0x6c => {
                    let nuke = self.units[unit].building.silo_nuke;
                    if nuke.is_some() {
                        self.kill_unit(nuke);
                        self.units[unit].building.silo_nuke = Slot::NONE;
                    }
                }
                // A canal unlinks itself and its partner, then kills the partner.
                0x86 => {
                    let partner = self.units[unit].building.nydus_partner;
                    if partner.is_some() {
                        self.units[unit].building.nydus_partner = Slot::NONE;
                        self.units[partner].building.nydus_partner = Slot::NONE;
                        self.kill_unit(partner);
                    }
                }
                0x9c => self.pylon_death(unit),
                _ => {}
            }
        }
        let hidden = self.sprite_hidden(unit);
        // A passenger leaves its transport, placed on it and still hidden; a transport puts out
        // (a Bunker) or kills each live passenger, then forgets them all.
        if self.units[unit].status_flags & status::LOADED != 0 {
            self.remove_unit_from_transport(unit, true);
        } else if self.can_transport_units(unit) {
            let bunker = self.units[unit].unit_id.0 == BUNKER;
            for i in 0..8 {
                let p = self.passenger(unit, i);
                // `unit_is_removed_or_dying`: the slot lookup has excluded the removed.
                if p.is_none() || self.units[p].order.0 == 0 {
                    continue;
                }
                if !bunker || !self.try_unload_unit(p) {
                    self.event_dies_with(p);
                    self.kill_unit(p);
                }
            }
            // `clear_unit_removal_fields`: the slots and their high bits.
            self.units[unit].passengers = Default::default();
        }
        self.remove_references(unit, true);
        self.ai_remove_unit(unit, true);
        // `request_ai_target_ignore_reset_for_building`.
        if units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::BUILDING != 0
            && let Some(ai) = self.ai.as_deref_mut()
        {
            ai.counters.ignore_request = 1;
        }
        self.clear_bullet_references(unit);
        if crate::collision::is_subunit_type(id) {
            // Step 7: onto the dying list, off its player's list, no subunit link; the
            // all-units counter skips subunit types.
            self.units.dying.insert_second(&mut self.units.links, unit);
            let p = usize::from(self.units[unit].player);
            self.units.players[p].unlink(&mut self.units.player_links, unit);
            self.units[unit].subunit = Slot::NONE;
            return;
        }
        if !hidden && matches!(id.0, 0x6e | 0x95 | 0x9d) {
            self.gas_building_to_geyser(unit);
            return;
        }
        self.stop_moving(unit);
        if !hidden {
            self.end_collision_tracking(unit);
        }
        let flags = self.units[unit].status_flags;
        if rf & special_ability::BUILDING == 0 {
            // `unit_clear_invisibility_effects`.
            self.units[unit].invisibility_effects = 0;
            self.leave_invisible_list_if_uncounted(unit);
            if flags & status::REQUIRES_DETECTOR != 0 {
                self.decloak_unit(unit);
            }
        }
        if flags & status::GROUNDED_BUILDING != 0 {
            // Step 12, in order: add-ons, research, upgrade, the
            // queue, then Zerg creep.
            if self.constructing_addon(unit) {
                self.cancel_addon_construction(unit);
            }
            if self.units[unit].building.addon.is_some() {
                self.detach_addon(unit);
            }
            self.cancel_research_on_unit_death(unit);
            self.cancel_upgrade_on_unit_death(unit);
            // `unit_build_queue_entry_is_unit`: the current entry is at most 0x69.
            let u = &self.units[unit];
            if u.build_queue[usize::from(u.current_build_slot) % 5] <= 0x69 {
                self.clear_build_queue(unit);
            }
            if units::STAR_EDIT_GROUP_FLAGS[id.index()] & 1 != 0 {
                // A morphing building recedes with its completed area; a full
                // pool leaves the rest for the dying-list retry.
                if self.is_morphing_zerg_building(unit) {
                    self.units[unit].status_flags |= status::COMPLETED;
                }
                if !self.unit_recession(unit) {
                    self.units[unit].status_flags |= CREEP_RETRY;
                }
            }
        }
        // A building that can lift off, dying mid-landing, gives back the tiles its landing
        // reserved (`unit_is_flying_building_type`).
        if units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::FLYING_BUILDING != 0
            && self.units[unit].building.is_landing != 0
        {
            let at = self.units[unit].order_target.pos;
            self.set_footprint_occupied_at(unit, at, false);
        }
        self.free_unit_path(unit);
        let u = &self.units[unit];
        let trained = u.secondary_order_target.unit;
        if trained.is_some() && matches!(u.secondary_order.0, 0x26 | 0x3f) {
            self.kill_unit(trained);
        }
        if self.units[unit].secondary_order != order::NOTHING {
            let u = &mut self.units[unit];
            u.secondary_order = order::NOTHING;
            u.secondary_order_state = 0;
            u.secondary_order_target = Target::default();
        }
        self.drop_powerup(unit);
        self.selections.remove_everywhere(unit);
        self.count_unit(unit, -1);
        if self.units[unit].status_flags & status::COMPLETED != 0 {
            self.count_completed(unit, -1, false);
        }
        let p = usize::from(self.units[unit].player);
        self.units.players[p].unlink(&mut self.units.player_links, unit);
        if matches!(id.0, 0x21 | 0x65) {
            self.units.revealers.unlink(&mut self.units.links, unit);
        } else if hidden {
            self.units.hidden.unlink(&mut self.units.links, unit);
        } else {
            self.units.active_unlink(unit);
        }
        self.units.dying.insert_second(&mut self.units.links, unit);
    }

    /// `remove_references(U, include_hidden)`: every active unit (and with
    /// `include_hidden` every hidden one) forgets `dead` (1.7).
    ///
    /// A list walk is skipped when `Units::ref_hints` shows no unit on that list can hold a
    /// reference to `dead`. Nearly every unit walked holds no reference, so each is first tested
    /// without writing, and only one that does is cleared.
    pub(crate) fn remove_references(&mut self, dead: Slot, include_hidden: bool) {
        if self.units.ref_hints[dead.index()] & REF_ACTIVE != 0 {
            let mut cur = self.units.active.head();
            while let Some(u) = cur.get() {
                cur = self.units.links[u.index()].next;
                self.clear_references_if_any(u, dead);
            }
            self.units.ref_hints[dead.index()] &= !REF_ACTIVE;
        } else {
            #[cfg(debug_assertions)]
            self.assert_no_references(self.units.active, dead);
        }
        if !include_hidden {
            return;
        }
        if self.units.ref_hints[dead.index()] & REF_HIDDEN != 0 {
            let mut cur = self.units.hidden.head();
            while let Some(u) = cur.get() {
                cur = self.units.links[u.index()].next;
                self.clear_references_if_any(u, dead);
            }
            self.units.ref_hints[dead.index()] &= !REF_HIDDEN;
        } else {
            #[cfg(debug_assertions)]
            self.assert_no_references(self.units.hidden, dead);
        }
        let w = &self.units[dead].worker;
        let target = w.harvest_target;
        if units::SPECIAL_ABILITY_FLAGS[self.units[dead].unit_id.index()] & special_ability::WORKER
            != 0
            && target.is_some()
        {
            // `remove_worker_from_resource_gathering` (`gathering.md` 2.1).
            if w.is_harvesting != 0 {
                self.release_resource(dead, target);
            } else {
                self.unlink_waiter(target, dead);
            }
        }
    }

    #[cfg(debug_assertions)]
    fn assert_no_references(&self, list: crate::list::List, dead: Slot) {
        for u in self.units.walk(list) {
            debug_assert!(
                !self.refers_to(u, dead),
                "ref_hints missed a reference from {u:?} to {dead:?}"
            );
        }
    }

    /// Record every slot currently referenced by `u` (and its subunit and queued orders) in
    /// `Units::ref_hints`.
    pub(crate) fn note_unit_refs(&mut self, u: Slot) {
        self.note_own_refs(u);
        let sub = self.units[u].subunit;
        if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
            self.note_own_refs(sub);
        }
    }

    fn note_own_refs(&mut self, u: Slot) {
        let r = &self.units[u];
        let mut refs = [
            r.secondary_order_target.unit,
            r.order_target.unit,
            r.flingy.move_target.unit,
            r.previous_attacker,
            r.connected,
            r.effects.irradiated_by,
            Slot::NONE,
            Slot::NONE,
            Slot::NONE,
        ];
        let mut n = 6;
        if units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()] & special_ability::WORKER != 0 {
            refs[n] = r.worker.current_harvest_target;
            n += 1;
            if r.worker.is_harvesting != 0 {
                refs[n] = r.worker.harvest_target;
                n += 1;
            }
        } else if r.status_flags & status::GROUNDED_BUILDING != 0 {
            refs[n] = r.building.addon;
            n += 1;
        }
        if can_rally(r.unit_id.0) {
            refs[n] = r.rally.unit;
            n += 1;
        }
        for s in &refs[..n] {
            self.units.note_ref(*s);
        }
        if self.units.queued_unit_targets[u.index()] != 0 {
            let mut cur = self.units[u].order_queue.head();
            while let Some(o) = cur.get() {
                cur = self.orders.links[o.index()].next;
                self.units.note_ref(self.orders.arena[o].target.unit);
            }
        }
    }

    /// Rebuild `Units::ref_hints` from every active and hidden unit (called on import).
    pub(crate) fn rebuild_ref_hints(&mut self) {
        self.units.ref_hints.fill(0);
        let mut cur = self.units.active.head();
        while let Some(u) = cur.get() {
            cur = self.units.links[u.index()].next;
            self.note_unit_refs(u);
        }
        let mut cur = self.units.hidden.head();
        while let Some(u) = cur.get() {
            cur = self.units.links[u.index()].next;
            self.note_unit_refs(u);
        }
    }

    /// The death of a resource: no active gatherer, and every waiter
    /// unlinked with its waiting fields zeroed; their orders are untouched.
    fn release_all_gatherers(&mut self, r: Slot) {
        self.units[r].resource.has_awaiting_workers = 0;
        while let Some(w) = self.units[r].resource.first_awaiting_worker.get() {
            self.unlink_waiter(r, w);
        }
    }

    /// [`Self::clear_references_to`] on a unit [`Self::refers_to`] finds a reference in. Debug
    /// builds clear the others too and check that nothing changed.
    #[inline]
    fn clear_references_if_any(&mut self, u: Slot, dead: Slot) {
        if self.refers_to(u, dead) {
            self.clear_references_to(u, dead);
        } else {
            #[cfg(debug_assertions)]
            {
                let sub = self.units[u].subunit;
                let records =
                    |g: &Self| (g.units[u].clone(), sub.get().map(|s| g.units[s].clone()));
                let before = records(self);
                self.clear_references_to(u, dead);
                debug_assert!(records(self) == before, "a reference refers_to missed");
            }
        }
    }

    /// Whether [`Self::clear_references_to`] would change anything: one of the fields it clears,
    /// on the unit or its subunit, or a queued order of either, names `dead`.
    #[inline]
    fn refers_to(&self, u: Slot, dead: Slot) -> bool {
        if self.fields_refer_to(u, dead) {
            return true;
        }
        let sub = self.units[u].subunit;
        let sub = sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id);
        sub && self.fields_refer_to(self.units[u].subunit, dead)
    }

    /// The unit's own part of [`Self::refers_to`].
    #[inline]
    fn fields_refer_to(&self, u: Slot, dead: Slot) -> bool {
        let r = &self.units[u];
        // Non-short-circuit tests: the fields share a few cache lines and are all read anyway.
        let mut hit = (r.secondary_order_target.unit == dead)
            | (r.order_target.unit == dead)
            | (r.flingy.move_target.unit == dead)
            | (r.previous_attacker == dead)
            | (r.connected == dead)
            | (r.effects.irradiated_by == dead);
        if units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()] & special_ability::WORKER != 0 {
            hit |= (r.worker.current_harvest_target == dead)
                | (r.worker.is_harvesting != 0 && r.worker.harvest_target == dead);
        } else if r.status_flags & status::GROUNDED_BUILDING != 0 {
            hit |= r.building.addon == dead;
        }
        hit |= can_rally(r.unit_id.0) && r.rally.unit == dead;
        let queue = || r.order_queue.iter(&self.orders.links);
        let targets = self.units.queued_unit_targets[u.index()];
        debug_assert_eq!(
            usize::from(targets),
            queue()
                .filter(|&o| self.orders.arena[o].target.unit.is_some())
                .count(),
            "queued unit-target count"
        );
        hit || (targets != 0 && queue().any(|o| self.orders.arena[o].target.unit == dead))
    }

    /// `clear_unit_references_to_unit` on one unit and its subunit.
    pub(crate) fn clear_references_to(&mut self, u: Slot, dead: Slot) {
        let dead_pos = self.units[dead].flingy.position;
        let r = &mut self.units[u];
        for t in [
            &mut r.secondary_order_target.unit,
            &mut r.order_target.unit,
            &mut r.flingy.move_target.unit,
            &mut r.previous_attacker,
            &mut r.connected,
            &mut r.effects.irradiated_by,
        ] {
            if *t == dead {
                *t = Slot::NONE;
            }
        }
        let flags = units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()];
        if flags & special_ability::WORKER != 0 {
            if r.worker.current_harvest_target == dead {
                r.worker.current_harvest_target = Slot::NONE;
            }
            if r.worker.is_harvesting != 0 && r.worker.harvest_target == dead {
                r.worker.is_harvesting = 0;
                r.worker.harvest_target = Slot::NONE;
            }
        } else if r.status_flags & status::GROUNDED_BUILDING != 0 && r.building.addon == dead {
            r.building.addon = Slot::NONE;
        }
        if can_rally(r.unit_id.0) && r.rally.unit == dead {
            r.rally = Target {
                pos: dead_pos,
                unit: Slot::NONE,
            };
        }
        let sub = r.subunit;
        if sub.is_some() && crate::collision::is_subunit_type(self.units[sub].unit_id) {
            self.clear_references_to(sub, dead);
        }
        let mut cur = self.units[u].order_queue.head();
        while let Some(o) = cur.get() {
            cur = self.orders.links[o.index()].next;
            if self.orders.arena[o].target.unit == dead {
                self.remove_queued_order(u, o);
            }
        }
    }

    /// `clear_unit_references_from_bullets` (`weapons.md` 2.3).
    pub(crate) fn clear_bullet_references(&mut self, dead: Slot) {
        let pos = self.units[dead].flingy.position;
        let mut cur = self.bullets.active.head();
        while let Some(b) = cur.get() {
            cur = self.bullets.links[b.index()].next;
            let r = &mut self.bullets[b];
            if r.target.unit == dead {
                r.target = Target {
                    pos,
                    unit: Slot::NONE,
                };
            }
            if r.parent == dead {
                r.parent = Slot::NONE;
            }
        }
    }

    /// The dying-list pass (`death.md` 1.12, kernel pass 5).
    pub(crate) fn step_dying_units(&mut self) {
        let mut cur = self.units.dying.head();
        while let Some(u) = cur.get() {
            cur = self.units.links[u.index()].next;
            // The iscript unit and flingy are the dying unit; the bullet is
            // left as it was.
            self.set_unit_context(u);
            let sprite = self.units[u].flingy.sprite;
            if sprite.is_some() && self.sprites[sprite].flags & sprite_flags::HIDDEN != 0 {
                self.destroy_sprite(sprite);
                self.units[u].flingy.sprite = Slot::NONE;
            }
            let sprite = self.units[u].flingy.sprite;
            if sprite.is_some() && self.step_sprite(sprite) != SpriteStep::Alive {
                self.units[u].flingy.sprite = Slot::NONE;
            }
            // Flag 0x4000 is never cleared: the retry runs every frame the unit is dying.
            if self.units[u].status_flags & CREEP_RETRY != 0
                && !self.throttled_creep_update(u)
                && self.units[u].flingy.sprite.is_none()
            {
                continue;
            }
            if self.units[u].flingy.sprite.is_some() {
                let player = self.units[u].player;
                if self.vision_refresh
                    && self.players.kinds.get(usize::from(player)) == Some(&player_kind::HUMAN)
                {
                    let mask = self.players.shared_vision[usize::from(player)];
                    self.reveal_around(u, mask, 1);
                }
                self.update_unit_visibility(u);
                continue;
            }
            self.clear_order_queue(u);
            self.units.dying.unlink(&mut self.units.links, u);
            self.units.pool.release(&mut self.units.links, u);
        }
    }
}
