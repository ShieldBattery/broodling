//! The critter order and the hallucination secondary order (`death.md` 1.1, 1.3), and the
//! idle order of rescuable units.

use crate::finder::Rect;
use crate::game::{Game, Inexact};
use crate::geom::{DIRECTION_VECTORS, Point};
use crate::list::Slot;
use crate::setup::player_kind;
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::units;

const KAKARU: u16 = 0x5e;

/// Critter state 0's target offset: `(dirvec[d] * length) >> 8` per axis, 32-bit signed.
pub(crate) fn critter_offset(direction: u8, length: i32) -> (i32, i32) {
    let (vx, vy) = DIRECTION_VECTORS[usize::from(direction)];
    (vx.wrapping_mul(length) >> 8, vy.wrapping_mul(length) >> 8)
}

/// `clamp_unit_type_position_to_map_bounds` with extents `[l, t, r, b]` on a map
/// of `w` by `h` pixels, signed comparisons.
pub(crate) fn clamp_critter_target(p: (i32, i32), e: [i32; 4], w: i32, h: i32) -> (i32, i32) {
    let [l, t, r, b] = e;
    let x = if p.0 < l {
        l
    } else if p.0 >= w - r {
        w - r - 1
    } else {
        p.0
    };
    let y = if p.1 < t {
        t
    } else if p.1 >= h - b - 32 {
        h - b - 33
    } else {
        p.1
    };
    (x, y)
}

/// Junk Yard Dog, the order `junkyard_dog` gives a computer's units.
const JUNK_YARD_DOG: OrderId = OrderId(0xbb);
/// Unit flag 0x04000000.
const INVINCIBLE: u32 = 0x0400_0000;

impl Game {
    /// Junk Yard Dog (0xBB, `order_junk_yard_dog`), gated. State 0 wanders as a
    /// critter does, 0x400 to 0x800 pixels away, sets the spell cooldown to 255 and goes on as
    /// state 1 in the same step. State 1: a
    /// previous attacker not allied to it, shown, not invincible and not unseen cloaked is
    /// attacked; else every 15 frames, at the move target (or, on the ground, with the spell
    /// cooldown run out) it wanders again, or attacks what auto-targeting picks. An attack
    /// queues the order again behind it.
    pub(super) fn order_junk_yard_dog(&mut self, unit: Slot) {
        if self.units[unit].order_state == 0 {
            let d = self.rng.draw_range(0, 255) as u8;
            let length = self.rng.draw_range(0x400, 0x800);
            let pos = self.unit_pos(unit);
            let (dx, dy) = critter_offset(d, length);
            let raw = (
                i32::from((i32::from(pos.x) + dx) as i16),
                i32::from((i32::from(pos.y) + dy) as i16),
            );
            let e = units::BOUNDS[self.units[unit].unit_id.index()].map(i32::from);
            let (mw, mh) = self.map_size_i32();
            let (x, y) = clamp_critter_target(raw, e, mw, mh);
            let target = Point::new(x as i16, y as i16);
            self.units[unit].order_target.pos = target;
            self.update_move_target_position(unit, target);
            let u = &mut self.units[unit];
            u.order_state = 1;
            u.cooldowns[2] = 0xff;
            // Then on into state 1 in the same step.
        }
        let pa = self.units[unit].previous_attacker;
        if pa.is_some() && self.junk_yard_dog_retaliates(unit, pa) {
            self.junk_yard_dog_attack(unit, pa);
            self.units[unit].previous_attacker = Slot::NONE;
            return;
        }
        let u = &mut self.units[unit];
        if u.order_timer != 0 {
            return;
        }
        u.order_timer = 15;
        if self.reached(unit) != 0
            || (self.units[unit].cooldowns[2] == 0
                && self.units[unit].status_flags & status::FLYING == 0)
        {
            self.units[unit].order_state = 0;
            return;
        }
        if let Some(t) = self.pick_auto_target(unit) {
            self.junk_yard_dog_attack(unit, t);
        }
    }

    /// Whether the dog turns on its previous attacker (player 11's by its sprite's owner).
    fn junk_yard_dog_retaliates(&self, unit: Slot, pa: Slot) -> bool {
        let a = &self.units[pa];
        let mut owner = a.player;
        if owner == 11 && a.flingy.sprite.is_some() {
            owner = self.sprites[a.flingy.sprite].player;
        }
        let me = self.units[unit].player;
        let allied = self
            .players
            .alliances
            .get(usize::from(me))
            .and_then(|row| row.get(usize::from(owner)))
            .is_some_and(|&v| v != 0);
        !allied
            && !self.unit_hidden(pa)
            && a.status_flags & INVINCIBLE == 0
            && (a.status_flags & status::INVISIBILITY == 0
                || a.detection_status >> (u32::from(me) % 32) & 1 != 0)
    }

    /// The dog's attack: its type's attack order at the target, Junk Yard Dog queued behind,
    /// and the auto-attack flag.
    fn junk_yard_dog_attack(&mut self, unit: Slot, t: Slot) {
        let order = OrderId(units::ATTACK_UNIT[self.units[unit].unit_id.index()]);
        self.issue_immediate_order_targeting(unit, order, t);
        let queued = crate::orders::QueuedOrder {
            order: JUNK_YARD_DOG,
            fow: crate::orders::NO_FOW,
            target: crate::flingy::Target::default(),
        };
        self.append_order_after(unit, queued, Slot::NONE);
        self.flag_auto_attack(unit);
    }

    /// Critter (0xA6), every frame (`order_critter`).
    pub(super) fn order_critter(&mut self, unit: Slot) {
        let kakaru = self.units[unit].unit_id.0 == KAKARU;
        match self.units[unit].order_state {
            0 => {
                let d = self.rng.draw_range(0, 255) as u8;
                let length = if kakaru {
                    self.rng.draw_range(160, 640)
                } else {
                    32
                };
                let pos = self.unit_pos(unit);
                let (dx, dy) = critter_offset(d, length);
                let raw = (
                    i32::from((i32::from(pos.x) + dx) as i16),
                    i32::from((i32::from(pos.y) + dy) as i16),
                );
                let e = units::BOUNDS[self.units[unit].unit_id.index()].map(i32::from);
                let (mw, mh) = self.map_size_i32();
                let (x, y) = clamp_critter_target(raw, e, mw, mh);
                let target = Point::new(x as i16, y as i16);
                self.units[unit].order_target.pos = target;
                self.update_move_target_position(unit, target);
                self.units[unit].order_state = 1;
            }
            1 => {
                if !self.at_move_target(unit) {
                    return;
                }
                if kakaru {
                    self.units[unit].order_state = 0;
                } else if self.units[unit].status_flags & status::IMMOVABLE != 0 {
                    let u = &mut self.units[unit];
                    u.order_timer = 75;
                    u.order_state = 2;
                } else {
                    let t = self.rng.draw_range(0, 75) as u8;
                    let u = &mut self.units[unit];
                    u.order_timer = if t > 15 { t } else { 0 };
                    u.order_state = 2;
                }
            }
            2 if self.units[unit].order_timer == 0 => self.units[unit].order_state = 0,
            _ => {}
        }
    }

    /// Secondary Hallucination (0x95, `order_hallucinated`): any revealing effect
    /// but acid spores kills a hallucination.
    pub(super) fn order_hallucinated(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let e = &u.effects;
        let affected = e.matrix_absorb != 0
            || u.stim_timer != 0
            || u.ensnare_timer != 0
            || e.lockdown != 0
            || e.irradiate != 0
            || e.stasis != 0
            || u.parasites != 0
            || e.storm != 0
            || e.plague != 0
            || u.blind != 0
            || e.maelstrom != 0;
        if affected {
            self.kill_unit(unit);
        }
    }

    /// Rescue Passive (0xA1), `order_rescuable_idle`: once its order timer has run
    /// out (it is reset to 1), the first unit of the border query within ±0x40 that a human
    /// player owns rescues it. The rescue itself is not built.
    pub(super) fn order_rescuable_idle(&mut self, unit: Slot) {
        if self.units[unit].order_timer != 0 {
            return;
        }
        self.units[unit].order_timer = 1;
        let p = self.unit_pos(unit);
        let rect = Rect::new(
            p.x.wrapping_sub(0x40),
            p.y.wrapping_sub(0x40),
            p.x.wrapping_add(0x40),
            p.y.wrapping_add(0x40),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let rescuer = found.iter().any(|&c| {
            let owner = usize::from(self.units[c].player);
            self.players.kinds.get(owner) == Some(&player_kind::HUMAN)
        });
        found.clear();
        self.query.give(found);
        if rescuer {
            self.mark_inexact(Inexact::Unsupported("a rescue"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critter_targets_from_the_real_game() {
        // Direction 64 is due right, 0 due up; the vectors are 256 long.
        let (dx, dy) = critter_offset(64, 160);
        assert_eq!((dx, dy), (160, 0));
        let (dx, dy) = critter_offset(0, 640);
        assert_eq!((dx, dy), (0, -640));
    }

    #[test]
    fn the_clamp_keeps_the_box_on_the_map() {
        let e = [8, 8, 7, 7];
        assert_eq!(clamp_critter_target((2, 3), e, 4096, 4096), (8, 8));
        assert_eq!(
            clamp_critter_target((4089, 4057), e, 4096, 4096),
            (4088, 4056)
        );
        assert_eq!(
            clamp_critter_target((4088, 4056), e, 4096, 4096),
            (4088, 4056)
        );
        assert_eq!(clamp_critter_target((100, 100), e, 4096, 4096), (100, 100));
    }
}
