//! The end-of-frame comparison: orders, statuses, owners, sightings, research and upgrade ends
//! and the players' results, against what the log saw at the end of the frame before.

use super::hooks::player_supply;
use super::lifecycle::unit_ref;
use super::{Event, EventLog, NO_UNIT, Stage, Status};
use crate::game::Game;
use crate::list::Slot;
use crate::unit::{Unit, status};
use broodling_rules::generated::units;
use broodling_rules::special_ability;

/// The workers' gathering loop, reported only as detail: Harvest 2 to Return Minerals and the
/// interrupted harvest.
const GATHER_LOOP: core::ops::RangeInclusive<u8> = 0x50..=0x5b;
/// Orders no reader wants: Die (the death is its own event) and the two Reset Collisions.
const INTERNAL: [u8; 3] = [0x00, 0x96, 0x97];
/// A player slot's kind once its player left (`ownership.rs`).
const LEFT: [u8; 2] = [0x0a, 0x0b];

/// The statuses a unit has now, as [`Status`] bits.
fn statuses(r: &Unit) -> u32 {
    let f = r.status_flags;
    let e = &r.effects;
    let building = units::SPECIAL_ABILITY_FLAGS[r.unit_id.index()] & special_ability::BUILDING;
    [
        (Status::Burrowed, f & status::BURROWED != 0),
        (Status::Cloaked, f & status::CLOAKED != 0),
        (
            Status::Loaded,
            f & (status::LOADED | status::IN_BUNKER) != 0,
        ),
        (Status::Lifted, building != 0 && f & status::FLYING != 0),
        (Status::Disabled, f & status::DISABLED != 0),
        (Status::Hallucination, f & status::HALLUCINATION != 0),
        (Status::Stimmed, r.stim_timer != 0),
        (Status::Stasis, e.stasis != 0),
        (Status::Lockdown, e.lockdown != 0),
        (Status::Irradiated, e.irradiate != 0),
        (Status::Plagued, e.plague != 0),
        (Status::Ensnared, r.ensnare_timer != 0),
        (Status::Maelstrom, e.maelstrom != 0),
        (Status::DefensiveMatrix, e.matrix != 0),
        (Status::AcidSpores, e.acid_spore_count != 0),
        (Status::Blinded, r.blind != 0),
        (Status::Parasited, r.parasites != 0),
    ]
    .iter()
    .fold(0, |bits, &(s, on)| if on { bits | s.bit() } else { bits })
}

impl Game {
    /// The end of a frame: the comparison, if there is a log.
    pub(crate) fn events_end_frame(&mut self) {
        if let Some(mut log) = self.events.take() {
            log.end_frame(self);
            self.events = Some(log);
        }
    }
}

impl EventLog {
    fn end_frame(&mut self, g: &Game) {
        let frame = g.frame;
        for (list, on_map) in [(g.units.active, true), (g.units.hidden, false)] {
            for u in g.units.walk(list) {
                self.compare_unit(g, u, on_map, frame);
            }
        }
        self.compare_players(g, frame);
        self.flush_pending();
    }

    fn compare_unit(&mut self, g: &Game, u: Slot, on_map: bool, frame: u32) {
        let i = u.index();
        let unit = self.ids[i];
        if unit == NO_UNIT || !self.units[i].live {
            return;
        }
        let r = &g.units[u];
        let owner = r.player;
        let before = self.units[i];
        let this = unit_ref(g, self, u);
        if before.owner != owner {
            self.units[i].owner = owner;
            self.push(
                frame,
                Event::OwnerChanged {
                    unit: this,
                    from: before.owner,
                },
            );
        }
        // Neutral units (resources, critters) have no orders, statuses or sightings anyone wants.
        if owner >= 8 {
            return;
        }
        let order = r.order.0;
        let target = self.id(r.order_target.unit);
        if before.order != order || before.target != target {
            self.units[i].order = order;
            self.units[i].target = target;
            let gathering = GATHER_LOOP.contains(&order);
            if !INTERNAL.contains(&order) && (!gathering || self.options.detail) {
                let p = r.order_target.pos;
                let target = unit_ref(g, self, r.order_target.unit);
                self.push(
                    frame,
                    Event::OrderChanged {
                        unit: this,
                        order,
                        target,
                        target_x: p.x,
                        target_y: p.y,
                    },
                );
            }
        }
        let now = statuses(r);
        let changed = now ^ before.status;
        if changed != 0 {
            self.units[i].status = now;
            for s in Status::ALL {
                if changed & s.bit() != 0 {
                    let on = now & s.bit() != 0;
                    self.push(
                        frame,
                        Event::StatusChanged {
                            unit: this,
                            status: s,
                            on,
                        },
                    );
                }
            }
        }
        let sprite = r.flingy.sprite;
        if !on_map || sprite.is_none() {
            return;
        }
        let others = g.sprites[sprite].visibility & !(1u8 << (owner & 7));
        let new = others & !before.seen;
        if new != 0 {
            self.units[i].seen |= new;
            for by in 0..8 {
                if new & (1 << by) != 0 {
                    self.push(frame, Event::Seen { unit: this, by });
                }
            }
        }
        if others != before.visible {
            self.units[i].visible = others;
            if self.options.detail {
                self.push(
                    frame,
                    Event::VisionChanged {
                        unit: this,
                        seen_by: others,
                    },
                );
            }
        }
    }

    fn compare_players(&mut self, g: &Game, frame: u32) {
        let pl = &g.players;
        for p in 0..8 {
            let player = p as u8;
            let supply = player_supply(g, player);
            let kind = pl.kinds[p];
            if kind != self.kinds[p] {
                self.kinds[p] = kind;
                if LEFT.contains(&kind) {
                    self.push(frame, Event::PlayerLeft { player });
                }
            }
            let result = g.triggers.results[p];
            if result != self.results[p] {
                self.results[p] = result;
                self.push(frame, Event::PlayerResult { player, result });
            }
            let ended = self.researching[p] & !pl.researching[p];
            self.researching[p] = pl.researching[p];
            for tech in bits(ended) {
                let stage = if pl.tech_researched[p].get(usize::from(tech)) == Some(&0) {
                    Stage::Canceled
                } else {
                    Stage::Finished
                };
                let unit = self.research_units[p][usize::from(tech)];
                self.push(
                    frame,
                    Event::Research {
                        unit,
                        player,
                        tech,
                        stage,
                        supply,
                    },
                );
            }
            let ended = self.upgrading[p] & !pl.upgrading[p];
            self.upgrading[p] = pl.upgrading[p];
            for upgrade in bits(ended) {
                let (unit, level) = self.upgrade_units[p][usize::from(upgrade)];
                let now = pl.upgrade_level[p].get(usize::from(upgrade)).copied();
                let stage = if now.is_some_and(|l| l >= level) {
                    Stage::Finished
                } else {
                    Stage::Canceled
                };
                self.push(
                    frame,
                    Event::Upgrade {
                        unit,
                        player,
                        upgrade,
                        level,
                        stage,
                        supply,
                    },
                );
            }
        }
    }
}

/// The set bits of `mask`, lowest first.
fn bits(mask: u64) -> impl Iterator<Item = u8> {
    (0..64u8).filter(move |b| mask & (1 << b) != 0)
}
