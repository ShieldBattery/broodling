//! The calls the simulation makes where an event happens. Each tests for a log and otherwise
//! returns at once; the work is out of line, so a game without a log pays one branch. The
//! units' lives are in `lifecycle`.

use super::{DamageCause, Event, Refusal, Spell, Stage, UnitRef};
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::Slot;
use broodling_rules::UnitId;
use broodling_rules::generated::units;

/// The harvest beams: the second Fusion Cutter, Spines and Particle Beam rows, which a worker's
/// gathering script fires at its resource.
const HARVEST_WEAPONS: [u8; 3] = [0x0e, 0x2c, 0x3f];

/// Recall's tech.
const RECALL: u8 = 0x15;

/// The player's own race, as the supply counters index races.
pub(super) fn player_race(g: &Game, player: u8) -> usize {
    let races = &g.players.races;
    races
        .get(usize::from(player))
        .map_or(0, |&r| usize::from(r).min(2))
}

/// The player's used supply of their own race, in halves (`events` module docs).
pub(super) fn player_supply(g: &Game, player: u8) -> u16 {
    let supply = &g.players.all.supply[player_race(g, player)];
    let used = supply.get(usize::from(player)).copied().unwrap_or(0);
    used.clamp(0, i32::from(u16::MAX)) as u16
}

/// The center of a building of type `ty` placed at tile `(x, y)`.
pub(crate) fn building_center(ty: UnitId, x: i16, y: i16) -> Point {
    let [w, h] = units::PLACEBOX_SIZE
        .get(ty.index())
        .copied()
        .unwrap_or([0, 0]);
    let at = |tile: i16, size: i16| (i32::from(tile) * 32 + i32::from(size) / 2) as i16;
    Point::new(at(x, w), at(y, h))
}

impl Game {
    pub(super) fn push_event(&mut self, event: Event) {
        let frame = self.frame;
        if let Some(log) = self.events.as_deref_mut() {
            log.push(frame, event);
        }
    }

    /// `do_weapon_damage` is about to apply a hit of `weapon` that took `shields` of shields.
    pub(crate) fn event_hit(&mut self, weapon: u8, shields: u32) {
        if let Some(log) = self.events.as_deref_mut() {
            log.pending_hit = Some((weapon, shields));
        }
    }

    /// `damage_unit(t, d, attacker, player)` on a live unit, for `cause`.
    pub(crate) fn event_damage(
        &mut self,
        t: Slot,
        d: u32,
        attacker: Slot,
        player: u8,
        cause: DamageCause,
    ) {
        if self.events.is_some() {
            self.log_damage(t, d, attacker, player, cause);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_damage(&mut self, t: Slot, d: u32, attacker: Slot, player: u8, cause: DamageCause) {
        let unit = self.event_ref(t);
        let attacker = self.event_ref(attacker);
        let hp = self.units[t].flingy.hp;
        let hp_left = if (d as i32) < hp { hp - d as i32 } else { 0 };
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        let hit = log.pending_hit.take();
        if unit.is_none() {
            return;
        }
        log.push(
            frame,
            Event::Damage {
                unit,
                attacker,
                attacker_player: (player < 12).then_some(player),
                cause,
                weapon: hit.map(|h| h.0),
                hp: d,
                shields: hit.map_or(0, |h| h.1),
                hp_left,
            },
        );
    }

    /// The unit fires `weapon` at its order target, or lands a melee blow with it.
    pub(crate) fn event_attack(&mut self, unit: Slot, weapon: u8) {
        if self.events.is_some() {
            self.log_attack(unit, weapon);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_attack(&mut self, unit: Slot, weapon: u8) {
        let detail = self.events.as_deref().is_some_and(|l| l.options.detail);
        if HARVEST_WEAPONS.contains(&weapon) && !detail {
            return;
        }
        let attacker = self.event_ref(unit);
        let target = self.event_ref(self.units[unit].order_target.unit);
        if !attacker.is_none() {
            self.push_event(Event::Attack {
                unit: attacker,
                target,
                weapon,
            });
        }
    }

    /// Recall brings `unit` from `from` to `caster`, where it is by now.
    pub(crate) fn event_recalled(&mut self, unit: Slot, caster: Slot, from: Point) {
        if self.events.is_some() {
            let (unit, caster) = (self.event_ref(unit), self.event_ref(caster));
            if !unit.is_none() {
                self.push_event(Event::SpellHit {
                    unit: UnitRef {
                        x: from.x,
                        y: from.y,
                        ..unit
                    },
                    caster,
                    spell: Spell::Tech(RECALL),
                });
            }
        }
    }

    /// The unit's order casts `spell`.
    pub(crate) fn event_spell(&mut self, unit: Slot, spell: Spell) {
        if self.events.is_some() {
            self.log_spell(unit, spell);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_spell(&mut self, u: Slot, spell: Spell) {
        let r = &self.units[u];
        let t = r.order_target;
        let (unit, target) = (self.event_ref(u), self.event_ref(t.unit));
        self.push_event(Event::SpellCast {
            unit,
            spell,
            target,
            target_x: t.pos.x,
            target_y: t.pos.y,
        });
    }

    /// The spell `bullet` carries lands on `unit`.
    pub(crate) fn event_spell_hit(&mut self, unit: Slot, bullet: Slot) {
        if self.events.is_some() {
            let b = &self.bullets[bullet];
            let (caster, spell) = (b.parent, Spell::Weapon(b.weapon.0));
            self.event_tech_hit(unit, caster, spell);
        }
    }

    /// `spell`, which `caster` applies itself, lands on `unit`.
    pub(crate) fn event_tech_hit(&mut self, unit: Slot, caster: Slot, spell: Spell) {
        if self.events.is_some() {
            let (unit, caster) = (self.event_ref(unit), self.event_ref(caster));
            if !unit.is_none() {
                self.push_event(Event::SpellHit {
                    unit,
                    caster,
                    spell,
                });
            }
        }
    }

    pub(crate) fn event_production_queued(&mut self, producer: Slot, ty: UnitId) {
        if self.events.is_some() {
            let unit = self.event_ref(producer);
            self.push_event(Event::ProductionQueued { unit, item: ty.0 });
        }
    }

    /// The queue's head, or a Zerg building's next tier, cannot begin for `reason`; reported
    /// once until it begins or is canceled.
    pub(crate) fn event_production_stalled(&mut self, producer: Slot, ty: UnitId, reason: Refusal) {
        let unit = self.event_ref(producer);
        let frame = self.frame;
        if let Some(log) = self.events.as_deref_mut() {
            let t = &mut log.units[producer.index()];
            if !t.stalled {
                t.stalled = true;
                let item = ty.0;
                log.push(frame, Event::ProductionStalled { unit, item, reason });
            }
        }
    }

    /// `ty` left the producer's queue before it began.
    pub(crate) fn event_production_canceled(&mut self, producer: Slot, ty: u16, head: bool) {
        if self.events.is_some() {
            let unit = self.event_ref(producer);
            if let Some(log) = self.events.as_deref_mut()
                && head
            {
                log.units[producer.index()].stalled = false;
            }
            self.push_event(Event::ProductionCanceled { unit, item: ty });
        }
    }

    pub(crate) fn event_research_started(&mut self, unit: Slot, tech: u8) {
        if self.events.is_some() {
            let building = self.event_ref(unit);
            let player = self.units[unit].player;
            let supply = player_supply(self, player);
            let p = usize::from(player).min(7);
            if let Some(log) = self.events.as_deref_mut()
                && tech < 64
            {
                log.research_units[p][usize::from(tech)] = building;
                log.researching[p] |= 1 << tech;
            }
            self.push_event(Event::Research {
                unit: building,
                player,
                tech,
                stage: Stage::Started,
                supply,
            });
        }
    }

    pub(crate) fn event_upgrade_started(&mut self, unit: Slot, upgrade: u8, level: u8) {
        if self.events.is_some() {
            let building = self.event_ref(unit);
            let player = self.units[unit].player;
            let supply = player_supply(self, player);
            let p = usize::from(player).min(7);
            if let Some(log) = self.events.as_deref_mut()
                && upgrade < 64
            {
                log.upgrade_units[p][usize::from(upgrade)] = (building, level);
                log.upgrading[p] |= 1 << upgrade;
            }
            self.push_event(Event::Upgrade {
                unit: building,
                player,
                upgrade,
                level,
                stage: Stage::Started,
                supply,
            });
        }
    }

    /// Detail: a worker hands in `amount` of minerals or gas.
    pub(crate) fn event_delivered(&mut self, worker: Slot, gas: bool, amount: u8) {
        if self.events.as_deref().is_some_and(|l| l.options.detail) {
            let unit = self.event_ref(worker);
            self.push_event(Event::ResourcesDelivered { unit, gas, amount });
        }
    }

    pub(crate) fn event_inexact(&mut self, reason: Inexact) {
        self.push_event(Event::Inexact { reason });
    }
}
