//! The calls the simulation makes where an event happens. Each tests for a log and otherwise
//! returns at once; the work is out of line, so a game without a log pays one branch.

use super::{Event, NO_UNIT, Phase, Refusal, Stage, Tracked};
use crate::game::{Game, Inexact};
use crate::list::Slot;
use broodling_rules::UnitId;

/// The harvest beams: the second Fusion Cutter, Spines and Particle Beam rows, which a worker's
/// gathering script fires at its resource.
const HARVEST_WEAPONS: [u8; 3] = [0x0e, 0x2c, 0x3f];

/// The player's own race, as the supply counters index races.
fn player_race(g: &Game, player: u8) -> usize {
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

/// Whether the unit is a subunit (a turret), which the log names by its base unit.
fn is_subunit(g: &Game, u: Slot) -> bool {
    crate::collision::is_subunit_type(g.units[u].unit_id)
}

impl Game {
    /// The unit a subunit belongs to; any other unit itself.
    fn event_base(&self, u: Slot) -> Slot {
        if u.is_some() && is_subunit(self, u) {
            self.units[u].subunit
        } else {
            u
        }
    }

    fn push_event(&mut self, event: Event) {
        let frame = self.frame;
        if let Some(log) = self.events.as_deref_mut() {
            log.push(frame, event);
        }
    }

    pub(crate) fn event_unit_created(&mut self, u: Slot) {
        if self.events.is_some() {
            self.log_unit_created(u);
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn log_unit_created(&mut self, u: Slot) {
        if is_subunit(self, u) {
            return;
        }
        let r = &self.units[u];
        let (unit_type, player, pos, order) = (r.unit_id.0, r.player, r.flingy.position, r.order.0);
        let tag = self.units.pool.tag_of(u).raw();
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        let unit = log.next_id;
        log.next_id += 1;
        log.ids[u.index()] = unit;
        log.units[u.index()] = Tracked {
            live: true,
            owner: player,
            order,
            ..Tracked::default()
        };
        log.push(
            frame,
            Event::UnitCreated {
                unit,
                tag,
                unit_type,
                player,
                x: pos.x,
                y: pos.y,
            },
        );
    }

    pub(crate) fn event_unit_completed(&mut self, u: Slot) {
        if self.events.is_some() {
            self.log_unit_completed(u);
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn log_unit_completed(&mut self, u: Slot) {
        let unit = self.event_id(u);
        if unit != NO_UNIT {
            let r = &self.units[u];
            let (unit_type, player) = (r.unit_id.0, r.player);
            self.push_event(Event::UnitCompleted {
                unit,
                unit_type,
                player,
            });
        }
    }

    /// Before `transform_unit` turns `u` into `to`.
    pub(crate) fn event_unit_morphed(&mut self, u: Slot, to: UnitId) {
        if self.events.is_some() {
            self.log_unit_morphed(u, to);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_unit_morphed(&mut self, u: Slot, to: UnitId) {
        let unit = self.event_id(u);
        let from = self.units[u].unit_id.0;
        if unit != NO_UNIT && from != to.0 {
            self.push_event(Event::UnitMorphed {
                unit,
                from,
                to: to.0,
            });
        }
    }

    /// A hit is about to kill `u`: remember who for its death.
    pub(crate) fn event_killed_by(&mut self, u: Slot, attacker: Slot, player: u8) {
        if self.events.is_some() {
            let killer = self.event_id(self.event_base(attacker));
            if let Some(log) = self.events.as_deref_mut() {
                let t = &mut log.units[u.index()];
                t.killer = killer;
                t.killer_player = (player < 12).then_some(player);
            }
        }
    }

    /// `unit_death_cleanup`: the unit is dead or removed.
    pub(crate) fn event_unit_died(&mut self, u: Slot) {
        if self.events.is_some() {
            self.log_unit_died(u);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_unit_died(&mut self, u: Slot) {
        let unit = self.event_id(u);
        if unit == NO_UNIT {
            return;
        }
        let r = &self.units[u];
        let (unit_type, player, pos) = (r.unit_id.0, r.player, r.flingy.position);
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        let t = &mut log.units[u.index()];
        if !t.live {
            return;
        }
        let (killer, killer_player) = (t.killer, t.killer_player);
        *t = Tracked::default();
        log.push(
            frame,
            Event::UnitDied {
                unit,
                unit_type,
                player,
                x: pos.x,
                y: pos.y,
                killer,
                killer_player,
            },
        );
    }

    /// `do_weapon_damage` is about to apply a hit of `weapon` that took `shields` of shields.
    pub(crate) fn event_hit(&mut self, weapon: u8, shields: u32) {
        if let Some(log) = self.events.as_deref_mut() {
            log.pending_hit = Some((weapon, shields));
        }
    }

    /// `damage_unit(t, d, attacker, player)` on a live unit.
    pub(crate) fn event_damage(&mut self, t: Slot, d: u32, attacker: Slot, player: u8) {
        if self.events.is_some() {
            self.log_damage(t, d, attacker, player);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_damage(&mut self, t: Slot, d: u32, attacker: Slot, player: u8) {
        let unit = self.event_id(t);
        let attacker = self.event_id(self.event_base(attacker));
        let hp = self.units[t].flingy.hp;
        let hp_left = if (d as i32) < hp { hp - d as i32 } else { 0 };
        let frame = self.frame;
        let Some(log) = self.events.as_deref_mut() else {
            return;
        };
        let hit = log.pending_hit.take();
        if unit == NO_UNIT {
            return;
        }
        log.push(
            frame,
            Event::Damage {
                unit,
                attacker,
                player: (player < 12).then_some(player),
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
        let attacker = self.event_id(self.event_base(unit));
        let target = self.event_id(self.units[unit].order_target.unit);
        if attacker != NO_UNIT {
            self.push_event(Event::Attack {
                unit: attacker,
                target,
                weapon,
            });
        }
    }

    /// A spell with a weapon goes off.
    pub(crate) fn event_spell(&mut self, unit: Slot) {
        if self.events.is_some() {
            self.log_spell(unit);
        }
    }

    #[cold]
    #[inline(never)]
    fn log_spell(&mut self, u: Slot) {
        let unit = self.event_id(u);
        let r = &self.units[u];
        let (order, t) = (r.order.0, r.order_target);
        let target = self.event_id(t.unit);
        self.push_event(Event::SpellCast {
            unit,
            order,
            target,
            x: t.pos.x,
            y: t.pos.y,
        });
    }

    /// The spell `bullet` carries lands on `unit`.
    pub(crate) fn event_spell_hit(&mut self, unit: Slot, bullet: Slot) {
        if self.events.is_some() {
            let b = &self.bullets[bullet];
            let (parent, weapon) = (b.parent, b.weapon.0);
            let caster = self.event_id(self.event_base(parent));
            let unit = self.event_id(unit);
            if unit != NO_UNIT {
                self.push_event(Event::SpellHit {
                    unit,
                    caster,
                    weapon,
                });
            }
        }
    }

    /// Why `check_unit_resources_and_supply(player, ty, supply)` fails, in its order.
    pub(crate) fn afford_refusal(&self, player: u8, ty: UnitId, supply: bool) -> Refusal {
        let p = usize::from(player);
        if ty.0 >= crate::production::NO_UNIT {
            return Refusal::Requirements;
        }
        if self.players.minerals[p] < u32::from(self.unit_minerals(ty.index())) {
            Refusal::Minerals
        } else if self.players.gas[p] < u32::from(self.unit_gas(ty.index())) {
            Refusal::Gas
        } else if supply && !self.check_unit_supply(player, ty) {
            Refusal::Supply
        } else {
            Refusal::Requirements
        }
    }

    /// The game declined to make `ty` with `unit`.
    pub(crate) fn event_refused(&mut self, unit: Slot, ty: UnitId, phase: Phase, reason: Refusal) {
        if self.events.is_some() {
            let id = self.event_id(unit);
            self.push_event(Event::Refused {
                unit: id,
                unit_type: ty.0,
                phase,
                reason,
            });
        }
    }

    /// [`Self::event_refused`] for a failed cost check, with its reason.
    pub(crate) fn event_unaffordable(&mut self, unit: Slot, ty: UnitId, phase: Phase) {
        if self.events.is_some() {
            let player = self.units[unit].player;
            let reason = self.afford_refusal(player, ty, true);
            self.event_refused(unit, ty, phase, reason);
        }
    }

    /// `builder` started `building` of type `ty`, paid for. A Drone, its own building, is
    /// reported before it becomes one, while its supply still counts.
    pub(crate) fn event_construction(&mut self, builder: Slot, building: Slot, ty: UnitId) {
        if self.events.is_some() {
            let player = self.units[builder].player;
            let supply = player_supply(self, player);
            let (builder, building) = (self.event_id(builder), self.event_id(building));
            self.push_event(Event::ConstructionStarted {
                builder,
                building,
                unit_type: ty.0,
                player,
                supply,
            });
        }
    }

    pub(crate) fn event_production_queued(&mut self, producer: Slot, ty: UnitId) {
        if self.events.is_some() {
            let producer = self.event_id(producer);
            self.push_event(Event::ProductionQueued {
                producer,
                unit_type: ty.0,
            });
        }
    }

    /// `order_train` began the queue's head as `child`, which the supply counters already hold.
    pub(crate) fn event_production_started(&mut self, producer: Slot, child: Slot) {
        if self.events.is_some() {
            let (ty, player) = (self.units[child].unit_id, self.units[child].player);
            let own = if crate::production::race(ty) == Some(player_race(self, player)) {
                self.counted_supply(child)
            } else {
                0
            };
            let supply = (i32::from(player_supply(self, player)) - own).max(0) as u16;
            if let Some(log) = self.events.as_deref_mut() {
                log.units[producer.index()].stalled = false;
            }
            self.log_production_started(producer, child, ty, supply);
        }
    }

    /// A Zerg morph of `unit` into `ty` begins, paid for, before the unit changes type.
    pub(crate) fn event_morph_started(&mut self, unit: Slot, ty: UnitId) {
        if self.events.is_some() {
            let supply = player_supply(self, self.units[unit].player);
            self.log_production_started(unit, unit, ty, supply);
        }
    }

    fn log_production_started(&mut self, producer: Slot, child: Slot, ty: UnitId, supply: u16) {
        let player = self.units[producer].player;
        let (producer, unit) = (self.event_id(producer), self.event_id(child));
        self.push_event(Event::ProductionStarted {
            producer,
            unit,
            unit_type: ty.0,
            player,
            supply,
        });
    }

    /// The queue's head cannot begin for want of supply; reported once until it begins or is
    /// canceled.
    pub(crate) fn event_production_stalled(&mut self, producer: Slot, ty: UnitId) {
        let id = self.event_id(producer);
        let frame = self.frame;
        if let Some(log) = self.events.as_deref_mut() {
            let t = &mut log.units[producer.index()];
            if !t.stalled {
                t.stalled = true;
                log.push(
                    frame,
                    Event::ProductionStalled {
                        producer: id,
                        unit_type: ty.0,
                    },
                );
            }
        }
    }

    pub(crate) fn event_production_canceled(&mut self, producer: Slot, ty: u16, head: bool) {
        if self.events.is_some() {
            let id = self.event_id(producer);
            if let Some(log) = self.events.as_deref_mut()
                && head
            {
                log.units[producer.index()].stalled = false;
            }
            self.push_event(Event::ProductionCanceled {
                producer: id,
                unit_type: ty,
            });
        }
    }

    pub(crate) fn event_research_started(&mut self, unit: Slot, tech: u8) {
        if self.events.is_some() {
            let id = self.event_id(unit);
            let player = self.units[unit].player;
            let supply = player_supply(self, player);
            let p = usize::from(player).min(7);
            if let Some(log) = self.events.as_deref_mut()
                && tech < 64
            {
                log.research_units[p][usize::from(tech)] = id;
                log.researching[p] |= 1 << tech;
            }
            self.push_event(Event::Research {
                unit: id,
                player,
                tech,
                stage: Stage::Started,
                supply,
            });
        }
    }

    pub(crate) fn event_upgrade_started(&mut self, unit: Slot, upgrade: u8, level: u8) {
        if self.events.is_some() {
            let id = self.event_id(unit);
            let player = self.units[unit].player;
            let supply = player_supply(self, player);
            let p = usize::from(player).min(7);
            if let Some(log) = self.events.as_deref_mut()
                && upgrade < 64
            {
                log.upgrade_units[p][usize::from(upgrade)] = (id, level);
                log.upgrading[p] |= 1 << upgrade;
            }
            self.push_event(Event::Upgrade {
                unit: id,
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
            let unit = self.event_id(worker);
            let player = self.units[worker].player;
            self.push_event(Event::ResourcesDelivered {
                unit,
                player,
                gas,
                amount,
            });
        }
    }

    pub(crate) fn event_inexact(&mut self, reason: Inexact) {
        self.push_event(Event::Inexact { reason });
    }
}
