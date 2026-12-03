//! The trigger actions that create units or change whose they are (`map-settings.md` 6): Create
//! Unit and Create Unit with Properties (one handler, `trigger_action_create_unit`).

use super::program::Action;
use crate::creep::{requires_creep, spreads_creep};
use crate::finder::Rect;
use crate::flingy::Target;
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::orders::NO_FOW;
use crate::start::UnitProperties;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::UnitId;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// The StarEdit availability bit `create_unit_at_clamped_map_position` requires.
const PLACEABLE: u16 = 0x2;
/// units.dat group flag: Terran.
const TERRAN: u8 = 0x2;
/// The neutral player resources are created for.
const NEUTRAL: u8 = 11;
/// The locations a map holds (`MRGN`).
const LOCATIONS: u32 = 255;
/// Order or Move Unit with a destination param the engine does not follow.
const DESTINATION_PAST_LOCATIONS: &str = "a trigger destination past location 255";
/// What `trigger_edit_units` does to each unit.
#[derive(Clone, Copy, Debug)]
pub(super) enum UnitEdit {
    Give,
    HitPoints,
    Energy,
    Shields,
    Resources,
    Hangar,
}

/// The default death timers: a hallucination's and a Broodling's.
const HALLUCINATION_TIMER: u16 = 0x546;
const BROODLING_TIMER: u16 = 0x708;
const BROODLING: u16 = 0x28;

/// The unit ids that stand for a category: any unit, men, buildings, factories.
const ANY_UNIT: u16 = 0xe5;
const MEN: u16 = 0xe6;
const BUILDINGS: u16 = 0xe7;
const FACTORIES: u16 = 0xe8;
/// The default amounts of a created geyser or gas building, and of a mineral field.
const GAS_AMOUNT: u16 = 5000;
const MINERAL_AMOUNT: u16 = 1500;

impl Game {
    /// Create Unit (44) and Create Unit with Properties (11), `trigger_action_create_unit`:
    ///`count` times (0 is once), one unit for each member of the group below 8 at
    /// the location's centre, mineral fields and geysers for player 11; the `UPRP` record the
    /// param names (1 to 64) applied after each. Completes; the unit-count cache is left as it
    /// is. The seed the handler saves and restores is not the synced generator's.
    pub(super) fn trigger_create_unit(&mut self, a: &Action, cur: usize) {
        let Some(loc) = (a.location as u8).checked_sub(1) else {
            return;
        };
        let props = a
            .param
            .checked_sub(1)
            .and_then(|i| self.triggers.unit_properties.get(i as usize).copied())
            .map(|r| UnitProperties::of_record(&r));
        for _ in 0..a.modifier.max(1) {
            for p in self.trigger_members(a.player, cur).iter() {
                if p >= 8 {
                    continue;
                }
                let player = if matches!(a.unit_id, 0xb0..=0xb2 | 0xbc) {
                    NEUTRAL
                } else {
                    p as u8
                };
                let l = self
                    .triggers
                    .locations
                    .get(usize::from(loc))
                    .copied()
                    .unwrap_or_default();
                let x = (l.left as i32).wrapping_add(l.right as i32) / 2;
                let y = (l.top as i32).wrapping_add(l.bottom as i32) / 2;
                let Some(u) = self.create_unit_at_map_position(UnitId(a.unit_id), x, y, player)
                else {
                    continue;
                };
                if let Some(props) = &props {
                    self.apply_unit_properties(u, props);
                }
            }
        }
    }

    /// Give Units to Player (48) and the Modify Unit actions (49 to 53): each unit
    /// in the location whose height it does not exclude, whose owner is in the group and whose
    /// type matches gets the edit, until `count` (0 for 65535) of them have taken it; a unit the
    /// edit refuses does not count. Completes; the unit-count cache is left as it is.
    pub(super) fn trigger_edit_units(&mut self, a: &Action, cur: usize, edit: UnitEdit) {
        let Some(loc) = (a.location as u8).checked_sub(1) else {
            return;
        };
        let mut remaining: u16 = if a.modifier == 0 {
            u16::MAX
        } else {
            u16::from(a.modifier)
        };
        let l = self.location(loc);
        let owners = self.trigger_members(a.player, cur);
        // `for_each_unit_in_area`: the whole query first, then the callback.
        let rect = Rect::new(l.left as i16, l.top as i16, l.right as i16, l.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        for &u in &found {
            if remaining == 0
                || self.excluded_by_elevation(u, l.flags)
                || !owners
                    .iter()
                    .any(|p| p < 12 && p == u32::from(self.units[u].player))
                || !matches_trigger_type(a.unit_id, self.units[u].unit_id.0)
            {
                continue;
            }
            let taken = match edit {
                UnitEdit::Give => {
                    let to = if a.param == 13 { cur as u32 } else { a.param };
                    self.trigger_give_unit(u, to)
                }
                UnitEdit::HitPoints => self.trigger_set_hit_points(u, a.param),
                UnitEdit::Energy => self.trigger_set_energy(u, a.param),
                UnitEdit::Shields => self.trigger_set_shields(u, a.param),
                UnitEdit::Resources => self.trigger_set_resources(u, a.param),
                UnitEdit::Hangar => self.trigger_set_hangar(u, a.param),
            };
            if taken {
                remaining -= 1;
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// `trigger_set_unit_hitpoints_percent`: the percentage of the type's hit
    /// points, at least 1/256, and a hallucination's or Broodling's death timer shortened to
    /// its default.
    fn trigger_set_hit_points(&mut self, unit: Slot, percent: u32) -> bool {
        let max = self.unit_hit_points(self.units[unit].unit_id.index()) as u32;
        let hp = (max.wrapping_mul(percent) / 100).max(1);
        self.set_hp(unit, hp as i32);
        if self.units[unit].status_flags & status::HALLUCINATION != 0 {
            self.shorten_death_timer(unit, HALLUCINATION_TIMER);
        } else if self.units[unit].unit_id.0 == BROODLING {
            self.shorten_death_timer(unit, BROODLING_TIMER);
        }
        true
    }

    /// `trigger_set_unit_energy_percent`: a spellcaster that is not a
    /// hallucination gets the percentage of its maximum energy, a byte of whole points.
    fn trigger_set_energy(&mut self, unit: Slot, percent: u32) -> bool {
        let u = &self.units[unit];
        if units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::SPELLCASTER == 0
            || u.status_flags & status::HALLUCINATION != 0
        {
            return false;
        }
        self.set_energy_percent(unit, percent);
        true
    }

    /// `trigger_set_unit_shields_percent`: a unit with shields gets the
    /// percentage of its type's.
    fn trigger_set_shields(&mut self, unit: Slot, percent: u32) -> bool {
        if units::SHIELD_ENABLED[self.units[unit].unit_id.index()] == 0 {
            return false;
        }
        self.set_shields_percent(unit, percent);
        true
    }

    /// `trigger_set_unit_resource_amount`: a resource container's amount, a
    /// mineral field's animation with it.
    fn trigger_set_resources(&mut self, unit: Slot, amount: u32) -> bool {
        let id = self.units[unit].unit_id;
        if units::SPECIAL_ABILITY_FLAGS[id.index()] & special_ability::RESOURCE_CONTAINER == 0 {
            return false;
        }
        self.units[unit].resource.amount = amount as u16;
        if matches!(id.0, 0xb0..=0xb2) {
            self.update_mineral_animation(unit);
        }
        true
    }

    /// `trigger_set_unit_hangar_count`: a unit with a hangar gets up to `count`
    /// more fighters, each while the requirements of its fighter type allow one; it counts when
    /// any try passed them. A try whose fighter `create_unit` cannot make changes nothing the
    /// next try reads, so every try left fails alike: their draws are taken at once (a count can
    /// be 2^32 - 1).
    fn trigger_set_hangar(&mut self, unit: Slot, count: u32) -> bool {
        if !crate::orders::uses_hangar(self.units[unit].unit_id.0) {
            return false;
        }
        let mut tries = 0u32;
        while tries < count {
            let before = self.rng.draws();
            match self.add_hangar_fighter(unit, true) {
                None => break,
                Some(true) => tries += 1,
                Some(false) => {
                    let each = u64::from(self.rng.draws().wrapping_sub(before));
                    let left = u64::from(count - tries - 1);
                    // The generator's period is 2^32: the low 32 bits of the total suffice.
                    self.rng.skip((each * left) as u32);
                    tries = count;
                }
            }
        }
        tries != 0
    }

    /// `give_unit`'s entry: not to a player past 11, nor a hallucination, a
    /// mineral field or geyser, a hangar child (an Interceptor or Scarab), an add-on, or a unit
    /// the player has already.
    fn trigger_give_unit(&mut self, unit: Slot, to: u32) -> bool {
        let u = &self.units[unit];
        let id = u.unit_id.0;
        if to >= 12
            || u.status_flags & status::HALLUCINATION != 0
            || matches!(id, 0xb0..=0xb2 | 0xbc | 0x49 | 0x55)
            || units::SPECIAL_ABILITY_FLAGS[usize::from(id)] & special_ability::ADDON != 0
            || u32::from(u.player) == to
        {
            return false;
        }
        self.give_unit(unit, to as u8);
        true
    }

    /// Kill Unit (22), Kill Unit at Location (23), Remove Unit (24) and Remove Unit at Location
    /// (25) (`trigger_kill_or_remove_units`): for each member of the group, up to
    /// `count` of its units of the type die (Remove: hidden first, with no death animation).
    /// Without a location the walk is the player's unit list, subunits and dying units skipped;
    /// with one, the location's units its height does not exclude, a transport's matching
    /// passengers and a worker's carried powerup taken first without counting. Completes, and
    /// marks the unit-count cache stale.
    pub(super) fn trigger_kill_units(&mut self, a: &Action, cur: usize, remove: bool, at: bool) {
        let loc = if at {
            let Some(l) = (a.location as u8).checked_sub(1) else {
                return;
            };
            Some(l)
        } else {
            None
        };
        let count: u32 = if !at || a.modifier == 0 {
            999_999
        } else {
            u32::from(a.modifier)
        };
        for p in self.trigger_members(a.player, cur).iter() {
            match loc {
                None => self.kill_player_units(p, a.unit_id, count, remove),
                Some(l) => self.kill_units_at(p, a.unit_id, l, count, remove),
            }
        }
        self.triggers.cache = super::CountCache::Stale;
    }

    /// The whole map: the player's units in list order, each next link read before acting.
    fn kill_player_units(&mut self, player: u32, filter: u16, count: u32, remove: bool) {
        let Ok(p) = u8::try_from(player) else {
            return;
        };
        if p >= 12 {
            return;
        }
        let mut left = count;
        let mut cur = self.units.players[usize::from(p)].head();
        while let Some(u) = cur.get() {
            cur = self.units.player_links[u.index()].next;
            if crate::collision::is_subunit_type(self.units[u].unit_id)
                || self.removed_or_dying(u)
                || !self.trigger_unit_matches(p, filter, u)
            {
                continue;
            }
            self.kill_or_remove(u, remove, false);
            left -= 1;
            if left == 0 {
                break;
            }
        }
    }

    /// A location (`trigger_kill_or_remove_unit_callback`, over the area query).
    fn kill_units_at(&mut self, player: u32, filter: u16, loc: u8, count: u32, remove: bool) {
        let Ok(p) = u8::try_from(player) else {
            return;
        };
        let l = self.location(loc);
        let rect = Rect::new(l.left as i16, l.top as i16, l.right as i16, l.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        let mut left = count;
        for &u in &found {
            if self.excluded_by_elevation(u, l.flags) {
                continue;
            }
            if self.kill_at_location(p, filter, u, remove, false, &mut left) {
                break;
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// One unit of the location walk; a nested one (a passenger or a carried powerup) does not
    /// count. True once the count is reached.
    fn kill_at_location(
        &mut self,
        p: u8,
        filter: u16,
        u: Slot,
        remove: bool,
        nested: bool,
        left: &mut u32,
    ) -> bool {
        if self.can_transport_units(u) {
            for i in 0..8 {
                let passenger = self.passenger(u, i);
                if passenger.is_some() {
                    self.kill_at_location(p, filter, passenger, remove, true, left);
                }
            }
        }
        let carried = self.units[u].worker.powerup;
        if carried.is_some()
            && units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()] & special_ability::WORKER
                != 0
        {
            self.kill_at_location(p, filter, carried, remove, true, left);
        }
        if self.removed_or_dying(u) || !self.trigger_unit_matches(p, filter, u) {
            return false;
        }
        let transport = self.can_transport_units(u);
        self.kill_or_remove(u, remove, transport);
        if nested {
            return false;
        }
        *left -= 1;
        *left == 0
    }

    /// Kill: `kill_unit`. Remove: hidden, then killed; a transport at a location is killed
    /// without its death animation instead.
    fn kill_or_remove(&mut self, u: Slot, remove: bool, transport: bool) {
        // A carried powerup takes its carrier's cargo state with it instead.
        let carrier = self.units[u].powerup.carrier;
        if units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()]
            & special_ability::SINGLE_ENTITY
            != 0
            && carrier.is_some()
        {
            self.remove_cargo_and_carrier_state(carrier);
        } else if !remove {
            self.kill_unit(u);
        } else if transport {
            self.kill_without_death_animation(u);
        } else {
            self.hide_unit(u);
            self.kill_unit(u);
        }
    }

    /// `trigger_unit_matches_player`, `_men`, `_building`, `_factory` and `_id`: the owner, and
    /// the type filter.
    fn trigger_unit_matches(&self, player: u8, filter: u16, u: Slot) -> bool {
        let v = &self.units[u];
        v.player == player && matches_trigger_type(filter, v.unit_id.0)
    }

    /// Set Invincibility (43): every unit in the location its height does not
    /// exclude, and every passenger of one (whatever the height), whose owner is in the group
    /// and whose type matches is made invincible (4), loses its invincibility unless its type
    /// always has it (5), or toggles (6). Completes; the cache is left as it is.
    pub(super) fn trigger_set_invincibility(&mut self, a: &Action, cur: usize) {
        let Some(loc) = (a.location as u8).checked_sub(1) else {
            return;
        };
        let l = self.location(loc);
        let owners = self.trigger_members(a.player, cur);
        let rect = Rect::new(l.left as i16, l.top as i16, l.right as i16, l.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        for &u in &found {
            if !self.excluded_by_elevation(u, l.flags) {
                self.set_unit_invincibility(u, a, &owners);
            }
        }
        found.clear();
        self.query.give(found);
    }

    /// `trigger_modify_invincibility_callback` past the height test.
    fn set_unit_invincibility(&mut self, u: Slot, a: &Action, owners: &super::conditions::Members) {
        if !owners
            .iter()
            .any(|p| p < 12 && p == u32::from(self.units[u].player))
        {
            return;
        }
        if self.can_transport_units(u) {
            for i in 0..8 {
                let passenger = self.passenger(u, i);
                if passenger.is_some() {
                    self.set_unit_invincibility(passenger, a, owners);
                }
            }
        }
        if !matches_trigger_type(a.unit_id, self.units[u].unit_id.0) {
            return;
        }
        let always = units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()]
            & special_ability::INVINCIBLE
            != 0;
        let flags = &mut self.units[u].status_flags;
        let set = match a.modifier {
            4 => true,
            5 => false,
            6 => *flags & status::INVINCIBLE == 0,
            _ => return,
        };
        if set {
            *flags |= status::INVINCIBLE;
        } else if !always {
            *flags &= !status::INVINCIBLE;
        }
    }

    /// Move Location (38): the location in param (1 to 255) is centred on the
    /// first unit of the source location matching the filter, or on the source's centre, then
    /// pushed back inside the map. Completes, and marks the unit-count cache stale.
    pub(super) fn trigger_move_location(&mut self, a: &Action, cur: usize) {
        let Some(src) = (a.location as u8).checked_sub(1) else {
            return;
        };
        let Some(dst) = a.param.checked_sub(1).filter(|&d| d <= 0xfe) else {
            return;
        };
        let (x, y) = match self.trigger_find_unit_at(a, cur, src) {
            Some(u) => {
                let p = self.unit_pos(u);
                (i32::from(p.x), i32::from(p.y))
            }
            None => {
                let l = self.location(src);
                (
                    (l.left as i32).wrapping_add(l.right as i32) / 2,
                    (l.top as i32).wrapping_add(l.bottom as i32) / 2,
                )
            }
        };
        let (mw, mh) = self.map_size_i32();
        let Some(l) = self.triggers.locations.get_mut(dst as usize) else {
            return;
        };
        let (mut left, mut top) = (l.left as i32, l.top as i32);
        let (mut right, mut bottom) = (l.right as i32, l.bottom as i32);
        let dx = x.wrapping_sub(left.wrapping_add(right) / 2);
        let dy = y.wrapping_sub(top.wrapping_add(bottom) / 2);
        left = left.wrapping_add(dx);
        right = right.wrapping_add(dx);
        top = top.wrapping_add(dy);
        bottom = bottom.wrapping_add(dy);
        // The game's i32 arithmetic wraps; so does this, an extreme rectangle included.
        if left < 0 {
            right = right.wrapping_sub(left);
            left = 0;
        }
        if top < 0 {
            bottom = bottom.wrapping_sub(top);
            top = 0;
        }
        if right >= mw {
            left = left.wrapping_add(mw.wrapping_sub(right).wrapping_sub(1));
            right = mw - 1;
        }
        if bottom >= mh {
            top = top.wrapping_add(mh.wrapping_sub(bottom).wrapping_sub(1));
            bottom = mh - 1;
        }
        (l.left, l.top, l.right, l.bottom) = (left as u32, top as u32, right as u32, bottom as u32);
        self.triggers.cache = super::CountCache::Stale;
    }

    /// `trigger_find_unit_at_location`: the first unit of the location's query
    /// that `trigger_unit_matches_filter_recursive` takes.
    pub(super) fn trigger_find_unit_at(&mut self, a: &Action, cur: usize, loc: u8) -> Option<Slot> {
        let l = self.location(loc);
        let owners = self.trigger_members(a.player, cur);
        let rect = Rect::new(l.left as i16, l.top as i16, l.right as i16, l.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        let hit = found.iter().copied().find(|&u| {
            !self.excluded_by_elevation(u, l.flags) && self.filter_matches(u, a.unit_id, &owners)
        });
        found.clear();
        self.query.give(found);
        hit
    }

    /// `trigger_unit_matches_filter_recursive` past the height test: a worker whose carried
    /// powerup matches; else the owner must be in the group, and a transport with a matching
    /// passenger, or a unit of the type, matches.
    fn filter_matches(&self, u: Slot, filter: u16, owners: &super::conditions::Members) -> bool {
        let powerup = self.units[u].worker.powerup;
        if units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()] & special_ability::WORKER
            != 0
            && powerup.is_some()
            && self.filter_matches(powerup, filter, owners)
        {
            return true;
        }
        if !owners
            .iter()
            .any(|p| p < 12 && p == u32::from(self.units[u].player))
        {
            return false;
        }
        if self.can_transport_units(u)
            && (0..8).any(|i| {
                let p = self.passenger(u, i);
                p.is_some() && self.filter_matches(p, filter, owners)
            })
        {
            return true;
        }
        matches_trigger_type(filter, self.units[u].unit_id.0)
    }

    /// Order (46): every unit in the source location its height does not exclude,
    /// whose owner is in the group and whose type matches, that can move, is not a building
    /// landing or lifting off, a nuclear missile or a hangar child, and whose owner is not a
    /// rescuable or unused slot, gets Move (0), Patrol (1), Attack Move (2) or else Nothing to
    /// the destination's centre: a burrowed unit unburrows and gets it queued, any other gets
    /// it at once if its requirements allow. Completes; the cache is left as it is.
    pub(super) fn trigger_order(&mut self, a: &Action, cur: usize) {
        let (Some(src), Some(dst)) = ((a.location as u8).checked_sub(1), a.param.checked_sub(1))
        else {
            return;
        };
        // The destination is the whole param, not its low byte.
        if dst >= LOCATIONS {
            return self.mark_inexact(Inexact::NonStock(DESTINATION_PAST_LOCATIONS));
        }
        let l = self.location(src);
        let d = self.location(dst as u8);
        let target = Target {
            pos: Point::new(
                ((d.left as i32).wrapping_add(d.right as i32) / 2) as i16,
                ((d.top as i32).wrapping_add(d.bottom as i32) / 2) as i16,
            ),
            unit: Slot::NONE,
        };
        let order = OrderId(match a.modifier {
            0 => 0x06,
            1 => 0x98,
            2 => 0x0e,
            _ => 0x17,
        });
        let owners = self.trigger_members(a.player, cur);
        let rect = Rect::new(l.left as i16, l.top as i16, l.right as i16, l.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        for &u in &found {
            let v = &self.units[u];
            let id = v.unit_id.0;
            let flags = units::SPECIAL_ABILITY_FLAGS[usize::from(id)];
            let owner_kind = self.players.kinds.get(usize::from(v.player)).copied();
            if self.excluded_by_elevation(u, l.flags)
                || !owners.iter().any(|p| p < 12 && p == u32::from(v.player))
                || (flags & special_ability::BUILDING != 0 && matches!(v.order.0, 0x47 | 0x48))
                || v.status_flags & status::CAN_MOVE == 0
                || matches!(id, 0x0e | 0x49 | 0x55)
                || matches!(owner_kind, Some(3 | 4))
                || !matches_trigger_type(a.unit_id, id)
            {
                continue;
            }
            let player = v.player;
            if v.status_flags & status::BURROWED != 0 {
                self.begin_unburrow(u);
                self.prepare_issue_order(u, order, target, NO_FOW, false);
            } else if self.check_order_requirements(order, player, u) {
                self.issue_immediate_order(u, order, target, NO_FOW);
            } else {
                continue;
            }
            self.trigger_order_guard_home(u, order, target.pos);
        }
        found.clear();
        self.query.give(found);
    }

    /// Move Unit (39): up to `count` (0 for 999999) units in the source location,
    /// in query order, to the centre of the destination location (param). A unit counts once it
    /// passes the tests, moved or not. Completes, and marks the unit-count cache stale.
    pub(super) fn trigger_move_unit(&mut self, a: &Action, cur: usize) {
        let Some(src) = (a.location as u8).checked_sub(1) else {
            return;
        };
        if a.param == 0 {
            return;
        }
        // The whole param is tested, then its low byte less 1 names the destination; a multiple
        // of 256 is marked.
        let dst = (a.param as u8).wrapping_sub(1);
        if u32::from(dst) >= LOCATIONS {
            return self.mark_inexact(Inexact::NonStock(DESTINATION_PAST_LOCATIONS));
        }
        let l = self.location(src);
        let d = self.location(dst);
        // A landed building takes the centre on 32 bits, any other unit on 16.
        let (cx, cy) = (
            (d.left as i32).wrapping_add(d.right as i32) / 2,
            (d.top as i32).wrapping_add(d.bottom as i32) / 2,
        );
        let centre = Point::new(cx as i16, cy as i16);
        let mut remaining: u32 = if a.modifier == 0 {
            999_999
        } else {
            u32::from(a.modifier)
        };
        let owners = self.trigger_members(a.player, cur);
        let rect = Rect::new(l.left as i16, l.top as i16, l.right as i16, l.bottom as i16);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        for &u in &found {
            let v = &self.units[u];
            let id = v.unit_id.0;
            let flags = units::SPECIAL_ABILITY_FLAGS[usize::from(id)];
            if self.excluded_by_elevation(u, l.flags)
                || self.removed_or_dying(u)
                || !owners.iter().any(|p| p < 12 && p == u32::from(v.player))
                || (flags & special_ability::BUILDING != 0 && matches!(v.order.0, 0x47 | 0x48))
                || matches!(id, 0x0e | 0xca | 0xb0..=0xb2 | 0xbc | 0xcb..=0xd5)
                || flags & special_ability::RESOURCE_CONTAINER != 0
                || !matches_trigger_type(a.unit_id, id)
            {
                continue;
            }
            if self.units[u].status_flags & status::GROUNDED_BUILDING != 0 {
                self.trigger_move_building(u, cx, cy);
            } else {
                self.trigger_move_one_unit(u, centre);
            }
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        }
        found.clear();
        self.query.give(found);
        self.triggers.cache = super::CountCache::Stale;
    }

    /// One unit of Move Unit: detached in place (it stays shown,
    /// `detach_unit_references_and_reset_movement(unit, 0)`), moved to the point, placed near it
    /// (or put back where it was), activated, and if complete its next order begun.
    fn trigger_move_one_unit(&mut self, unit: Slot, to: Point) {
        let from = self.unit_pos(unit);
        self.detach_unit_in_place(unit);
        self.move_unit(unit, to);
        let Some(out) = self.find_placement_near_point(unit, to, false) else {
            self.move_unit(unit, from);
            return self.unhide_and_activate(unit);
        };
        self.move_unit(unit, out);
        self.unhide_and_activate(unit);
        if self.units[unit].status_flags & status::COMPLETED != 0 {
            self.begin_next_queued_or_idle_order(unit);
        }
    }

    /// A location by index, or an empty one past the map's.
    fn location(&self, i: u8) -> crate::setup::ums::Location {
        self.triggers
            .locations
            .get(usize::from(i))
            .copied()
            .unwrap_or_default()
    }

    /// `create_unit_at_clamped_map_position`: a placeable type, its box clamped
    /// into the map; a building snapped to the tile grid and refused where
    /// `check_unit_type_building_placement` fails. Creep, `finish_unit` (a unit with no room is
    /// killed), then an add-on given to player 11 and a Terran building linked to a matching
    /// add-on, the pylon refresh, and the default resource amounts. The `create_unit` AI opcode
    /// makes its unit here too.
    pub(crate) fn create_unit_at_map_position(
        &mut self,
        id: UnitId,
        x: i32,
        y: i32,
        player: u8,
    ) -> Option<Slot> {
        let i = usize::from(id.0);
        if i >= 228 || units::STAR_EDIT_AVAILABILITY_FLAG[i] & PLACEABLE == 0 {
            return None;
        }
        let (mut x, mut y) = self.clamp_box_into_map(id, x, y);
        let flags = units::SPECIAL_ABILITY_FLAGS[i];
        if flags & special_ability::BUILDING != 0 {
            let tx;
            let ty;
            (x, y, tx, ty) = self.snap_building(id, x, y);
            if self.trigger_placement_state(player, tx, ty, id) != 0 {
                return None;
            }
        }
        // `create_unit` takes the point on 32 bits and tests the box against the map there: a
        // point the clamp left outside the 16-bit range is off the map, and only its draw spent.
        let (Ok(x), Ok(y)) = (i16::try_from(x), i16::try_from(y)) else {
            self.rng.draw();
            return None;
        };
        let u = self.create_unit(id, x, y, player)?;
        let spreads = spreads_creep(id, true);
        if spreads {
            let p = self.units[u].flingy.position;
            self.with_creep(|creep, _| {
                creep.place_creep_spreading_unit(id, p.x.into(), p.y.into());
            });
            self.stop_recession(u);
        } else if requires_creep(id) {
            self.initialize_unit_creep(u);
            self.stop_recession(u);
        }
        if !self.finish_unit(u) {
            self.kill_unit(u);
            return None;
        }
        if spreads {
            self.stop_recession(u);
        }
        if flags & special_ability::ADDON != 0 {
            self.unit_changing_player(u, NEUTRAL, false);
        }
        if self.units[u].status_flags & status::GROUNDED_BUILDING != 0
            && units::STAR_EDIT_GROUP_FLAGS[i] & TERRAN != 0
            && let Some(addon) = self.find_matching_addon(u)
        {
            self.link_building_to_addon(u, addon);
        }
        // A computer's new unit takes town or guard AI.
        self.give_ai(u);
        self.pylon_refresh = true;
        let completed_gas = matches!(id.0, 0x6e | 0x95 | 0x9d)
            && self.units[u].status_flags & status::COMPLETED != 0;
        if id.0 == 0xbc || completed_gas {
            self.units[u].resource.amount = GAS_AMOUNT;
        } else if matches!(id.0, 0xb0..=0xb2) {
            self.units[u].resource.amount = MINERAL_AMOUNT;
            self.update_mineral_animation(u);
        }
        Some(u)
    }
}

/// The type filter of the unit actions: a type, or any unit, men, buildings or factories by
/// their units.dat group flags (8, 0x10, 0x20).
fn matches_trigger_type(filter: u16, id: u16) -> bool {
    let group = units::STAR_EDIT_GROUP_FLAGS[usize::from(id)];
    match filter {
        ANY_UNIT => true,
        MEN => group & 0x08 != 0,
        BUILDINGS => group & 0x10 != 0,
        FACTORIES => group & 0x20 != 0,
        f => f == id,
    }
}
