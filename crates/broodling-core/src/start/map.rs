//! The map's doodads and units (`map-init.md` 3.5 to 3.8): in melee only the neutral resources
//! and critters (every unit with map-default starting units), with map settings every unit the
//! owner filter lets through.

use crate::creep::{requires_creep, spreads_creep};
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::setup::ums::UmsSetup;
use crate::setup::{MapDoodad, MapSetup, MapUnit};
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;
use broodling_rules::{OrderId, SpriteId, UnitId};

/// `THG2` flag bits.
const DOODAD_IS_SPRITE: u16 = 0x1000;
const DOODAD_DISABLED: u16 = 0x8000;
/// The start location unit.
const START_LOCATION: u16 = 0xd6;
/// The availability flag of Brood War-only units.
const BROOD_WAR_ONLY: u16 = 0x200;
/// The hallucination death timer (`unit_get_default_death_timer`).
const HALLUCINATION_TIMER: u16 = 0x546;
/// A Broodling's default death timer.
const BROODLING_TIMER: u16 = 0x708;
/// units.dat group flag: neutral, the units a user-select slot keeps.
const NEUTRAL_GROUP: u8 = 0x80;
/// The Nydus Canal.
const NYDUS_CANAL: u16 = 0x86;
/// Burrowing, and the order a burrowed unit idles in.
const BURROWING: u8 = 0x0b;
const BURROWED: OrderId = OrderId(0x75);
/// The secondary order of a hallucination.
const HALLUCINATION_ORDER: OrderId = OrderId(0x95);

/// The properties `apply_unit_properties` reads: a `UNIT` entry's from 0xC, or an `UPRP` record
/// (the same 20-byte layout) for Create Unit with Properties.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct UnitProperties {
    pub valid_state_flags: u16,
    pub valid_elements: u16,
    pub hp_percent: u8,
    pub shield_percent: u8,
    pub energy_percent: u8,
    pub resources: u32,
    pub hangar: u16,
    pub state_flags: u16,
}

impl UnitProperties {
    pub(crate) const fn of_map_unit(e: &MapUnit) -> Self {
        Self {
            valid_state_flags: e.valid_state_flags,
            valid_elements: e.valid_elements,
            hp_percent: e.hp_percent,
            shield_percent: e.shield_percent,
            energy_percent: e.energy_percent,
            resources: e.resources,
            hangar: e.hangar,
            state_flags: e.state_flags,
        }
    }

    /// An `UPRP` record: valid state flags, valid elements, owner (unread), hit points, shields
    /// and energy in percent, resources, hangar count, state flags.
    pub(crate) fn of_record(r: &[u8; 20]) -> Self {
        let word = |at: usize| u16::from_le_bytes([r[at], r[at + 1]]);
        Self {
            valid_state_flags: word(0),
            valid_elements: word(2),
            hp_percent: r[5],
            shield_percent: r[6],
            energy_percent: r[7],
            resources: u32::from_le_bytes([r[8], r[9], r[10], r[11]]),
            hangar: word(0xc),
            state_flags: word(0xe),
        }
    }
}

/// `unit_cloaking_tech_id`: Personnel Cloaking for the Ghost family and Infested
/// Kerrigan, Cloaking Field for the Wraith family; any other type has none, and
/// `check_tech_use_requirements` would refuse it.
fn cloaking_tech(id: u16) -> Option<u8> {
    match id {
        0x01 | 0x10 | 0x33 | 0x63 | 0x64 | 0x68 => Some(0x0a),
        0x08 | 0x15 => Some(0x09),
        _ => None,
    }
}

/// A melee map's neutral units: mineral fields, the geyser and critters (`map-init.md` 3.6
/// step 3).
fn melee_neutral(id: u16) -> bool {
    matches!(id, 0xb0..=0xb2 | 0xbc)
        || ((0x59..=0x60).contains(&id) && (0xf3 >> (id - 0x59)) & 1 != 0)
}

/// The matched pairs of a pairing list (`map-init.md` 3.6, after all entries): walking it from
/// its head, the last created first, each record takes the first later record whose related id
/// is its instance id; both leave the list, or only it when none matches.
fn pairs(created: Vec<(u32, u32, Slot)>) -> Vec<(Slot, Slot)> {
    let mut list: Vec<_> = created.into_iter().rev().collect();
    let mut out = Vec::new();
    while !list.is_empty() {
        let (instance, _, a) = list.remove(0);
        if let Some(j) = list.iter().position(|&(_, related, _)| related == instance) {
            let (_, _, b) = list.remove(j);
            out.push((a, b));
        }
    }
    out
}

/// The animation a mineral field's amount selects (`map-init.md` 3.8 step 4).
pub(crate) fn mineral_animation(amount: u16) -> Animation {
    match amount {
        750.. => Animation::WorkingToIdle,
        500.. => Animation::AlmostBuilt,
        250.. => Animation::SpecialState2,
        _ => Animation::SpecialState1,
    }
}

impl Game {
    /// `read_chk_thg2_section` (3.5), entries in file order.
    /// In melee only player 11's units are created; with map settings, every owner's (doors are
    /// player 11's either way).
    pub(super) fn load_doodads(&mut self, doodads: &[MapDoodad], map_settings: bool) {
        for d in doodads {
            if d.flags & DOODAD_IS_SPRITE != 0 {
                self.create_lone_sprite(SpriteId(d.id), d.x.into(), d.y.into(), d.owner);
                continue;
            }
            let owner = if (0xcd..=0xd0).contains(&d.id) {
                11
            } else {
                d.owner
            };
            if owner != 11 && !map_settings {
                continue;
            }
            if usize::from(d.id) >= units::COUNT {
                self.mark_inexact(Inexact::NonStock("a doodad unit id out of range"));
                continue;
            }
            let Some(u) = self.create_chk_unit(UnitId(d.id), d.x as i16, d.y as i16, owner) else {
                continue;
            };
            if d.flags & DOODAD_DISABLED != 0 {
                self.apply_disabled_state(u);
            }
        }
    }

    /// `read_chk_unit_section` (3.6) for each `UNIT` section in file order. `all` is the
    /// template's map-default starting units: every entry of an active slot or of
    /// player 8 and above is created, in a game that uses the map's settings or not.
    pub(super) fn load_map_units(&mut self, map: &MapSetup, ums: Option<&UmsSetup>, all: bool) {
        let lengths = &map.unit_section_lengths;
        let whole = [map.units.len() as u32];
        let sections = if lengths.iter().map(|&n| n as usize).sum::<usize>() == map.units.len() {
            lengths.as_slice()
        } else {
            &whole
        };
        let mut at = 0;
        for &n in sections {
            let entries = &map.units[at..at + n as usize];
            at += n as usize;
            self.load_unit_section(entries, ums, all);
        }
    }

    fn load_unit_section(&mut self, entries: &[MapUnit], ums: Option<&UmsSetup>, all: bool) {
        let mut starts = [Point::default(); 8];
        // Pairing records (instance, related, unit), each list in creation order.
        let mut nydus = Vec::new();
        let mut addons = Vec::new();
        for e in entries {
            if e.unit_id == START_LOCATION {
                if e.owner < 8 {
                    starts[usize::from(e.owner)] = Point::new(e.x as i16, e.y as i16);
                }
                continue;
            }
            if e.owner < 8 && !matches!(self.players.kinds[usize::from(e.owner)], 1..=4 | 7) {
                continue;
            }
            match ums {
                // Not map default: only player 11's resources and critters.
                None if !all && (e.owner != 11 || !melee_neutral(e.unit_id)) => continue,
                // A slot whose race the user picks keeps only neutral-flagged units.
                Some(u)
                    if e.owner < 8
                        && u.user_select[usize::from(e.owner)]
                        && units::STAR_EDIT_GROUP_FLAGS
                            .get(usize::from(e.unit_id))
                            .is_none_or(|g| g & NEUTRAL_GROUP == 0) =>
                {
                    continue;
                }
                _ => {}
            }
            if usize::from(e.unit_id) >= units::COUNT {
                // An id with no row in units.dat: `create_unit` draws, then allocating fails for
                // a position off the map (an entry of 0xFF bytes: one draw and no unit).
                // Elsewhere the engine cannot know the outcome.
                let (mw, mh) = self.map_size_i32();
                if i32::from(e.x) >= mw || i32::from(e.y) >= mh {
                    self.rng.draw();
                } else {
                    self.mark_inexact(Inexact::NonStock("a map unit id out of range"));
                }
                continue;
            }
            let Some(u) = self.create_chk_unit(UnitId(e.unit_id), e.x as i16, e.y as i16, e.owner)
            else {
                continue;
            };
            self.apply_unit_properties(u, &UnitProperties::of_map_unit(e));
            if e.related_instance_id != 0 {
                let record = (e.instance_id, e.related_instance_id, u);
                let terran_building = self.units[u].status_flags & status::GROUNDED_BUILDING != 0
                    && units::STAR_EDIT_GROUP_FLAGS[usize::from(e.unit_id)] & 0x2 != 0;
                if e.unit_id == NYDUS_CANAL {
                    nydus.push(record);
                } else if terran_building {
                    addons.push(record);
                }
            }
        }
        self.start_locations = starts;
        for (a, b) in pairs(nydus) {
            self.units[a].building.nydus_partner = b;
            self.units[b].building.nydus_partner = a;
        }
        for (a, b) in pairs(addons) {
            let (ta, tb) = (self.units[a].unit_id.0, self.units[b].unit_id.0);
            let parent = crate::orders::addon::addon_parent;
            if parent(ta) == tb {
                self.link_building_to_addon(b, a);
            } else if parent(tb) == ta {
                self.link_building_to_addon(a, b);
            }
        }
        let active: Vec<Slot> = self.units.walk(self.units.active).collect();
        for u in active {
            self.update_unit_visibility(u);
        }
        // Map load has already flagged the pylon refresh.
    }

    /// `create_chk_unit` (3.7).
    fn create_chk_unit(&mut self, id: UnitId, x: i16, y: i16, owner: u8) -> Option<Slot> {
        if units::STAR_EDIT_AVAILABILITY_FLAG[id.index()] & BROOD_WAR_ONLY != 0 && !self.brood_war {
            return None;
        }
        let u = self.create_unit(id, x, y, owner)?;
        // Creep as for a completed unit: `unit_spreads_creep_on_creation` is
        // asked with `completed` true.
        if spreads_creep(id, true) || requires_creep(id) {
            self.initialize_unit_creep(u);
        }
        if !self.finish_unit(u) {
            self.kill_without_death_animation(u);
            return None;
        }
        self.add_guard_ai_to_unit(u);
        Some(u)
    }

    /// `unit_apply_disabled_state`.
    pub(crate) fn apply_disabled_state(&mut self, unit: Slot) {
        if self.units[unit].status_flags & status::DISABLED != 0 {
            return;
        }
        // Lockdown, stasis and maelstrom timers are 0 on a new unit.
        self.units[unit].status_flags |= status::DISABLED;
        // The binary forces animation 0x0F, AlmostBuilt in the stock numbering, which is what
        // the doors' images then play.
        self.unit_set_animation(unit, Animation::AlmostBuilt, true);
        self.units[unit].status_flags |= status::NO_COLLIDE;
        let id = self.units[unit].unit_id.0;
        let sprite = self.units[unit].flingy.sprite;
        if matches!(id, 0xcb | 0xcd..=0xd1) && sprite.is_some() {
            self.set_sprite_elevation(sprite, 1);
        }
        if matches!(id, 0xcb | 0xd1..=0xd5) {
            self.units.wake_mover(unit);
            let u = &mut self.units[unit];
            u.status_flags |= status::INVISIBILITY;
            u.detection_status = 0x8000_0000;
            u.secondary_order_wait = 0;
        }
    }

    /// `apply_unit_properties` (3.8).
    pub(crate) fn apply_unit_properties(&mut self, unit: Slot, e: &UnitProperties) {
        let id = self.units[unit].unit_id;
        let i = id.index();
        let elements = e.valid_elements;
        if elements & 0x2 != 0 {
            let max = self.unit_hit_points(i);
            let mut hp = (max as u32).wrapping_mul(u32::from(e.hp_percent)) / 100;
            if hp == 0 {
                hp = 1;
            }
            // `unit_set_hp` runs whether or not the value changed: a building
            // placed damaged gains its flames here.
            self.set_hp(unit, (hp as i32).min(max));
        }
        if elements & 0x4 != 0 {
            self.set_shields_percent(unit, u32::from(e.shield_percent));
        }
        if elements & 0x8 != 0 {
            self.set_energy_percent(unit, u32::from(e.energy_percent));
        }
        if elements & 0x10 != 0
            && units::SPECIAL_ABILITY_FLAGS[i] & special_ability::RESOURCE_CONTAINER != 0
        {
            self.units[unit].resource.amount = e.resources as u16;
            if (0xb0..=0xb2).contains(&id.0) {
                self.update_mineral_animation(unit);
            }
        }
        if elements & 0x20 != 0 {
            // The count is the low byte.
            self.fill_hangar(unit, e.hangar as u8);
        }
        let state = e.valid_state_flags & e.state_flags;
        let player = self.units[unit].player;
        if state & 0x1 != 0
            && let Some(tech) = cloaking_tech(id.0)
            && self.check_tech_use_requirements(tech, player, unit)
        {
            self.unit_set_cloaked(unit);
        }
        if state & 0x2 != 0 && self.check_tech_use_requirements(BURROWING, player, unit) {
            // The burrowed pose at once: no burrowing animation, image flags or collision update.
            self.unit_set_animation(unit, Animation::SpecialState2, true);
            self.hide_spider_mine(unit);
            self.unit_set_cloaked(unit);
            self.units[unit].status_flags |= status::NO_COLLIDE;
            self.issue_immediate_order_without_target(unit, BURROWED);
        }
        if state & 0x4 != 0 && self.check_order_requirements(OrderId(0x48), player, unit) {
            self.lift_map_unit(unit);
        }
        if state & 0x8 != 0 {
            self.mark_hallucinated(unit);
        }
        if state & 0x10 != 0 {
            self.units[unit].status_flags |= status::INVINCIBLE;
        }
        if id.0 == 0x28 {
            self.shorten_death_timer(unit, BROODLING_TIMER);
        }
    }

    /// `unit_set_shields` of a percentage of the type's shields: whole points, at
    /// most the type's.
    pub(crate) fn set_shields_percent(&mut self, unit: Slot, percent: u32) {
        let max = u32::from(self.unit_shields(self.units[unit].unit_id.index()));
        let points = (max.wrapping_mul(percent) / 100).min(max);
        self.units[unit].shields = (points << 8) as i32;
    }

    /// `unit_set_energy` of a percentage of the unit's maximum energy: a byte of
    /// whole points, at most the maximum.
    pub(crate) fn set_energy_percent(&mut self, unit: Slot, percent: u32) {
        let (id, player) = (self.units[unit].unit_id, self.units[unit].player);
        let max = u32::from(crate::unit::max_energy(id, |up| {
            self.players.upgrade_level(player, up)
        })) >> 8;
        let points = u32::from((max.wrapping_mul(percent) / 100) as u8);
        self.units[unit].energy = (points.min(max) << 8) as u16;
    }

    /// `update_mineral_field_animation_from_amount`: the animation the amount selects, played if
    /// it is not the one recorded.
    pub(crate) fn update_mineral_animation(&mut self, unit: Slot) {
        let anim = mineral_animation(self.units[unit].resource.amount);
        if self.units[unit].resource.iscript_anim != anim as u8 {
            self.units[unit].resource.iscript_anim = anim as u8;
            self.unit_set_animation(unit, anim, false);
        }
    }

    /// A map unit placed lifted (3.8 step 6): the shadow 0x2A lower, animation 0x0D, then
    /// `reset_unit_movement_and_subunit_flags` and the air flag between the collision tracking.
    fn lift_map_unit(&mut self, unit: Slot) {
        let sprite = self.units[unit].flingy.sprite;
        // `sprite_set_shadow_image_y_offset`: the last image, if a shadow.
        if let Some(last) = self.sprites[sprite].images.tail().get()
            && self.images[last].draw_function == crate::sprite::draw::SHADOW
        {
            self.images[last].offset.1 = 0x2a;
        }
        self.unit_set_animation(unit, Animation::SpecialState1, true);
        self.end_collision_tracking(unit);
        let subunit = crate::collision::is_subunit_type(self.units[unit].unit_id);
        let u = &mut self.units[unit];
        u.status_flags &= !(status::GROUNDED_BUILDING | status::CAN_MOVE);
        u.status_flags |= status::CAN_TURN;
        if !subunit {
            u.status_flags |= status::CAN_MOVE;
        }
        self.reset_unit_movement(unit);
        self.set_sprite_elevation(sprite, 12);
        // `unit_set_air_flag(unit, 1)`: the flag, then the movement reset again.
        self.units[unit].status_flags |= status::FLYING;
        self.reset_unit_movement(unit);
        self.begin_collision_tracking(unit);
    }

    /// `mark_unit_and_children_hallucinated`.
    fn mark_hallucinated(&mut self, unit: Slot) {
        self.count_unit(unit, -1);
        self.count_completed(unit, -1, true);
        self.set_buttons(unit, 0xf4);
        self.units[unit].status_flags |= status::HALLUCINATION;
        let sprite = self.units[unit].flingy.sprite;
        if sprite.is_some() {
            // Always run in a replay; in a live game only for the local player.
            self.set_hallucination_draw_mode(sprite);
        }
        if crate::collision::is_subunit_type(self.units[unit].unit_id) {
            return;
        }
        self.shorten_death_timer(unit, HALLUCINATION_TIMER);
        self.update_strength(unit);
        self.set_secondary_order(unit, HALLUCINATION_ORDER);
        let sub = self.units[unit].subunit;
        if sub.is_some() {
            self.mark_hallucinated(sub);
        }
        // A Carrier's Interceptors are not made hallucinations: the hangar is cleared, killing
        // those inside. A Reaver's Scarabs inside are, head first.
        let id = self.units[unit].unit_id.0;
        if !crate::orders::hangar::uses_hangar(id) {
            return;
        }
        if !crate::orders::hangar::is_reaver_family(id) {
            self.clear_hangar_children(unit);
            return;
        }
        let mut cur = self.units[unit].hangar_inside.head();
        while let Some(c) = cur.get() {
            cur = self.units.hangar_links[c.index()].next;
            self.mark_hallucinated(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn melee_neutral_types() {
        for id in [0xb0, 0xb1, 0xb2, 0xbc, 0x59, 0x5a, 0x5d, 0x5e, 0x5f, 0x60] {
            assert!(melee_neutral(id), "{id:#x}");
        }
        for id in [0x5b, 0x5c, 0xbd, 0x07, 0x6a, 0xd6] {
            assert!(!melee_neutral(id), "{id:#x}");
        }
    }

    #[test]
    fn mineral_animation_thresholds() {
        assert_eq!(mineral_animation(1500), Animation::WorkingToIdle);
        assert_eq!(mineral_animation(750), Animation::WorkingToIdle);
        assert_eq!(mineral_animation(749), Animation::AlmostBuilt);
        assert_eq!(mineral_animation(250), Animation::SpecialState2);
        assert_eq!(mineral_animation(0), Animation::SpecialState1);
    }
}
