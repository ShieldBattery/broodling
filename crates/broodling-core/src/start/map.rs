//! The map's doodads and units in a melee game (`map-init.md` 3.5 to 3.8).

use crate::creep::{requires_creep, spreads_creep};
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use crate::setup::{MapDoodad, MapSetup, MapUnit};
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::iscript::Animation;
use broodling_rules::{OrderId, SpriteId, UnitId};

/// `THG2` flag bits.
const DOODAD_IS_SPRITE: u16 = 0x1000;
const DOODAD_DISABLED: u16 = 0x8000;
/// The start location unit.
const START_LOCATION: u16 = 0xd6;
/// units.dat flags.
const RESOURCE_CONTAINER: u32 = 0x2000;
/// The availability flag of Brood War-only units.
const BROOD_WAR_ONLY: u16 = 0x200;
/// The hallucination death timer (`unit_get_default_death_timer`).
const HALLUCINATION_TIMER: u16 = 0x546;
/// A Broodling's default death timer.
const BROODLING_TIMER: u16 = 0x708;
/// The secondary order of a hallucination.
const HALLUCINATION_ORDER: OrderId = OrderId(0x95);

/// A melee map's neutral units: mineral fields, the geyser and critters (`map-init.md` 3.6
/// step 3).
fn melee_neutral(id: u16) -> bool {
    matches!(id, 0xb0..=0xb2 | 0xbc)
        || ((0x59..=0x60).contains(&id) && (0xf3 >> (id - 0x59)) & 1 != 0)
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
    pub(super) fn load_doodads(&mut self, doodads: &[MapDoodad]) {
        for d in doodads {
            if d.flags & DOODAD_IS_SPRITE != 0 {
                if usize::from(d.id) >= broodling_rules::generated::sprites::COUNT {
                    // Named here rather than in `create_sprite`: the map, not a script, asked.
                    self.mark_inexact(Inexact::NonStock("a map sprite id beyond sprites.dat"));
                    continue;
                }
                self.create_lone_sprite(SpriteId(d.id), d.x.into(), d.y.into(), d.owner);
                continue;
            }
            let owner = if (0xcd..=0xd0).contains(&d.id) {
                11
            } else {
                d.owner
            };
            if owner != 11 {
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

    /// `read_chk_unit_section` (3.6) for each `UNIT` section in file order.
    pub(super) fn load_map_units(&mut self, map: &MapSetup) {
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
            self.load_unit_section(entries);
        }
    }

    fn load_unit_section(&mut self, entries: &[MapUnit]) {
        let mut starts = [Point::default(); 8];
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
            // Melee: the template's starting units are not "map default".
            if e.owner != 11 || !melee_neutral(e.unit_id) {
                continue;
            }
            let Some(u) = self.create_chk_unit(UnitId(e.unit_id), e.x as i16, e.y as i16, e.owner)
            else {
                continue;
            };
            self.apply_unit_properties(u, e);
            // Nydus and add-on pairing records are kept only for nydus canals and Terran
            // buildings, which the melee filter never creates.
        }
        self.start_locations = starts;
        let active: Vec<Slot> = self.units.walk(self.units.active).collect();
        for u in active {
            self.update_unit_visibility(u);
        }
        // The pylon refresh flag only matters once pylons exist.
    }

    /// `create_chk_unit` (3.7).
    fn create_chk_unit(&mut self, id: UnitId, x: i16, y: i16, owner: u8) -> Option<Slot> {
        if units::STAR_EDIT_AVAILABILITY_FLAG[id.index()] & BROOD_WAR_ONLY != 0 && !self.brood_war {
            return None;
        }
        let u = self.create_unit(id, x, y, owner)?;
        // LEAD(openbw): unverified that "spreads creep on creation" is the completed rule.
        if spreads_creep(id, true) || requires_creep(id) {
            self.initialize_unit_creep(u);
        }
        if !self.finish_unit(u) {
            self.kill_without_death_animation(u);
            return None;
        }
        // `add_guard_ai_to_unit` acts only for computer players.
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
        // the dumps show on the doors' images.
        self.unit_set_animation(unit, Animation::AlmostBuilt, true);
        self.units[unit].status_flags |= status::NO_COLLIDE;
        let id = self.units[unit].unit_id.0;
        let sprite = self.units[unit].flingy.sprite;
        if matches!(id, 0xcb | 0xcd..=0xd1) && sprite.is_some() {
            self.set_sprite_elevation(sprite, 1);
        }
        if matches!(id, 0xcb | 0xd1..=0xd5) {
            let u = &mut self.units[unit];
            u.status_flags |= status::INVISIBILITY;
            u.detection_status = 0x8000_0000;
            u.secondary_order_wait = 0;
        }
    }

    /// `apply_unit_properties` (3.8).
    fn apply_unit_properties(&mut self, unit: Slot, e: &MapUnit) {
        let id = self.units[unit].unit_id;
        let i = id.index();
        let elements = e.valid_elements;
        if elements & 0x2 != 0 {
            let max = units::HIT_POINTS[i];
            let mut hp = (max as u32).wrapping_mul(u32::from(e.hp_percent)) / 100;
            if hp == 0 {
                hp = 1;
            }
            let hp = (hp as i32).min(max);
            if hp != self.units[unit].flingy.hp {
                if self.units[unit].status_flags & status::GROUNDED_BUILDING != 0 {
                    self.mark_inexact(Inexact::Unsupported(
                        "damage overlays on a building the map places damaged",
                    ));
                }
                self.units[unit].flingy.hp = hp;
            }
            // `unit_set_hp` runs whether or not the value changed.
            if self.units[unit].status_flags & status::COMPLETED != 0 {
                self.update_strength(unit);
            }
        }
        if elements & 0x4 != 0 {
            let max = u32::from(units::SHIELD_AMOUNT[i]);
            let points = (max.wrapping_mul(u32::from(e.shield_percent)) / 100).min(max);
            self.units[unit].shields = (points << 8) as i32;
        }
        if elements & 0x8 != 0 {
            let player = self.units[unit].player;
            let max = u32::from(crate::unit::max_energy(id, |up| {
                self.players.upgrade_level(player, up)
            })) >> 8;
            let points = u32::from((max.wrapping_mul(u32::from(e.energy_percent)) / 100) as u8);
            self.units[unit].energy = (points.min(max) << 8) as u16;
        }
        if elements & 0x10 != 0 && units::SPECIAL_ABILITY_FLAGS[i] & RESOURCE_CONTAINER != 0 {
            let amount = e.resources as u16;
            self.units[unit].resource.amount = amount;
            if (0xb0..=0xb2).contains(&id.0) {
                let anim = mineral_animation(amount);
                if self.units[unit].resource.iscript_anim != anim as u8 {
                    self.units[unit].resource.iscript_anim = anim as u8;
                    self.unit_set_animation(unit, anim, false);
                }
            }
        }
        if elements & 0x20 != 0 && e.hangar != 0 && matches!(id.0, 0x48 | 0x51 | 0x53 | 0x52) {
            self.mark_inexact(Inexact::Unsupported("hangar units from map properties"));
        }
        let state = e.valid_state_flags & e.state_flags;
        if state & 0x7 != 0 {
            self.mark_inexact(Inexact::Unsupported(
                "cloaked, burrowed or lifted map units",
            ));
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
        // Hangar children: no hangar unit is a melee map unit.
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
