//! Powerups and capture the flag (`special-units.md` 1.13): a powerup's pickup, its drop and the
//! flag's return timer, and the flag beacon's orders.

use crate::finder::Rect;
use crate::game::Game;
use crate::geom::Point;
use crate::list::Slot;
use crate::sprite::{DrawParam, draw, image_flags};
use crate::terrain::flags::bit;
use crate::unit::status;
use broodling_rules::generated::units;
use broodling_rules::special_ability;
use broodling_rules::{ImageId, OrderId, UnitId};

/// The game second a capture-the-flag beacon makes its flag at.
const CTF_START_SECONDS: u32 = 600;
/// The beacon's flag, which its own player cannot pick up.
pub(crate) const FLAG: u16 = 0xd7;
/// Gated runs a flag dropped in the field waits before it goes home.
const FLAG_RETURN_TIME: u16 = 0x151;
/// The beacon's card once it has made its flag or moved.
const BEACON_CARD: u16 = 0xe4;

const NOTHING: OrderId = OrderId(0x17);
const POWERUP: OrderId = OrderId(0x61);
const FLAG_DROPPED: OrderId = OrderId(0x11);
const COP_INIT: OrderId = OrderId(0x99);
const COP_IDLE: OrderId = OrderId(0x9a);

/// The carried image for a powerup type (`order_powerup`): the Uraj and Khalis
/// crystals have their own, every other powerup the image 0xB1 past its id.
const fn carried_image(id: u16) -> u16 {
    match id {
        0x80 => 0x3be,
        0x81 => 0x3bf,
        _ => id.wrapping_add(0xb1),
    }
}

impl Game {
    /// `unit_carried_powerup`: a worker's powerup, if any.
    fn carried_powerup(&self, u: Slot) -> Slot {
        let v = &self.units[u];
        if units::SPECIAL_ABILITY_FLAGS[v.unit_id.index()] & special_ability::WORKER != 0 {
            v.worker.powerup
        } else {
            Slot::NONE
        }
    }

    /// `unit_carries_flag`.
    pub(crate) fn carries_flag(&self, u: Slot) -> bool {
        let p = self.carried_powerup(u);
        p.is_some() && self.units[p].unit_id.0 == FLAG
    }

    /// `unit_or_transport_carries_flag`: a worker carrying a flag, or a transport
    /// with one aboard.
    pub(crate) fn carries_flag_or_transports_one(&self, u: Slot) -> bool {
        if units::SPECIAL_ABILITY_FLAGS[self.units[u].unit_id.index()] & special_ability::WORKER
            != 0
        {
            return self.carries_flag(u);
        }
        self.can_transport_units(u)
            && (0..8).any(|i| {
                let p = self.passenger(u, i);
                p.is_some() && self.carries_flag(p)
            })
    }

    /// Powerup (0x61), `order_powerup`, gated and on the hidden step.
    pub(super) fn order_powerup(&mut self, unit: Slot) {
        self.try_pickup(unit);
    }

    /// The pickup both 0x61 and 0x11 begin with: a hidden powerup shows itself, then the first
    /// unit of the border query within ±0x18 that an unnamed callback accepts picks it up. A
    /// worker's minerals or gas are lost (the count is left as it was).
    fn try_pickup(&mut self, p: Slot) {
        self.show_unit(p);
        let Some(w) = self.powerup_taker(p) else {
            return;
        };
        if self.units[w].worker.cargo_flags != 0 {
            self.remove_cargo_overlays(w);
            self.units[w].worker.cargo_flags = 0;
        }
        let (id, player) = (self.units[p].unit_id.0, self.units[p].player);
        self.hide_unit(p);
        self.issue_immediate_order_without_target(p, NOTHING);
        self.units[p].powerup.carrier = w;
        let sprite = self.units[w].flingy.sprite;
        if let Some(i) = self.add_overlay_above_main_image(sprite, ImageId(carried_image(id))) {
            if self.images[i].draw_function == draw::PLAYER_COLOR {
                self.images[i].draw_param = DrawParam {
                    level: player,
                    timer: 0,
                };
            }
            if self.images[i].flags & image_flags::SPECIAL_OFFSET == 0 {
                self.images[i].flags |= image_flags::SPECIAL_OFFSET;
                self.update_special_offset(i);
            }
        }
        let k = &mut self.units[w].worker;
        k.cargo_flags |= 4;
        k.powerup = p;
    }

    /// `find_unit_in_adjacent_square` with an unnamed callback: a completed
    /// worker, not burrowed, not a hallucination, carrying no powerup, and for a flag not its
    /// own player's.
    fn powerup_taker(&mut self, p: Slot) -> Option<Slot> {
        let pos = self.unit_pos(p);
        let rect = Rect::new(
            pos.x.wrapping_sub(0x18),
            pos.y.wrapping_sub(0x18),
            pos.x.wrapping_add(0x18),
            pos.y.wrapping_add(0x18),
        );
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let flag_of = (self.units[p].unit_id.0 == FLAG).then_some(self.units[p].player);
        let taker = found.iter().copied().find(|&c| {
            let u = &self.units[c];
            units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::WORKER != 0
                && u.status_flags & status::COMPLETED != 0
                && u.status_flags & (status::BURROWED | status::HALLUCINATION) == 0
                && self.carried_powerup(c).is_none()
                && flag_of != Some(u.player)
        });
        found.clear();
        self.query.give(found);
        taker
    }

    /// Flag dropped (0x11, `order_power_up_unknown`), gated and every frame while
    /// hidden: the pickup, then, whatever it did, the return timer: 0x151 runs, then the flag
    /// goes home and becomes a plain powerup again. A pickup here leaves the timer written on
    /// the carried flag.
    pub(super) fn order_flag_dropped(&mut self, p: Slot) {
        self.try_pickup(p);
        let u = &mut self.units[p];
        if u.order_state == 0 {
            u.order_state = 1;
            u.remaining_build_time = FLAG_RETURN_TIME;
            return;
        }
        if u.remaining_build_time != 0 {
            u.remaining_build_time -= 1;
            return;
        }
        let home = u.powerup.origin;
        self.move_unit(p, home);
        self.issue_immediate_order_without_target(p, POWERUP);
    }

    /// `drop_powerup`: a worker carrying a powerup puts it down where it stands if
    /// its tile is unoccupied and the powerup fits there, else at the powerup's home; the
    /// placement search near that point keeps the point when it fails. A flag put down where the
    /// worker stood starts its return timer. The powerup stays hidden until its order shows it.
    pub(crate) fn drop_powerup(&mut self, w: Slot) {
        let f = self.units[w].worker.cargo_flags;
        let p = self.units[w].worker.powerup;
        if f == 0 || f & 3 != 0 || p.is_none() {
            return;
        }
        self.remove_cargo_overlays(w);
        let id = self.units[p].unit_id;
        let mut at = self.unit_pos(w);
        let here = self.tile_unoccupied(at) && self.unit_type_fits_at(id, at.x, at.y);
        if !here {
            at = self.units[p].powerup.origin;
        }
        let (mw, mh) = self.map_size_i32();
        let map = Rect::new(0, 0, mw as i16, mh as i16);
        let to = self
            .find_placement_near_point_in(p, at, Some(map), false)
            .unwrap_or(at);
        self.move_unit(p, to);
        let order = if id.0 == FLAG && here {
            FLAG_DROPPED
        } else {
            POWERUP
        };
        self.issue_immediate_order_without_target(p, order);
        self.units[p].powerup.carrier = Slot::NONE;
        let k = &mut self.units[w].worker;
        k.cargo_flags = 0;
        k.powerup = Slot::NONE;
    }

    /// `pixel_tile_matches_flag_masks(x, y, !0, OCCUPIED)`: the tile has some
    /// flag and is not occupied.
    fn tile_unoccupied(&self, at: Point) -> bool {
        let (tx, ty) = (i32::from(at.x) / 32, i32::from(at.y) / 32);
        let w = i32::from(self.world.width());
        let f = usize::try_from(ty * w + tx)
            .ok()
            .and_then(|i| self.world.flags.get(i))
            .copied()
            .unwrap_or(0);
        f != 0 && f & bit::OCCUPIED == 0
    }

    /// `unit_remove_cargo_and_carrier_state`: the cargo images go and a carried
    /// powerup dies without its death animation. The powerup's carrier and the worker's
    /// resource count are left as they were.
    pub(crate) fn remove_cargo_and_carrier_state(&mut self, w: Slot) {
        if self.units[w].worker.cargo_flags == 0 {
            return;
        }
        self.remove_cargo_overlays(w);
        let p = self.units[w].worker.powerup;
        if p.is_some() {
            self.kill_without_death_animation(p);
        }
        let k = &mut self.units[w].worker;
        k.cargo_flags = 0;
        k.powerup = Slot::NONE;
    }

    /// CTF COP Init (0x99, `order_ctf_cop_init`), gated: at 600 game seconds the
    /// beacon takes card 0xE4 and makes its flag on itself; it then idles on 0x9A. If the flag
    /// cannot be made, it tries again on its next run.
    pub(super) fn order_ctf_cop_init(&mut self, beacon: Slot) {
        if self.triggers.elapsed_seconds < CTF_START_SECONDS {
            return;
        }
        self.set_buttons(beacon, BEACON_CARD);
        let (pos, player) = (self.unit_pos(beacon), self.units[beacon].player);
        let Some(flag) = self.create_unit(UnitId(FLAG), pos.x, pos.y, player) else {
            return;
        };
        self.show_unit(flag);
        self.complete_unit_without_placement(flag);
        self.issue_immediate_order_without_target(beacon, COP_IDLE);
    }

    /// CTF COP Idle (0x9A, `order_ctf_cop_idle`), gated: every unit of the border
    /// query over the beacon's box, in order (`update_carried_flag_ownership`
    /// always answers no): another player's flag lying there dies without its death animation;
    /// the beacon's own player's worker carrying a flag delivers it (the flag dies). Then the
    /// beacon waits 15.
    pub(super) fn order_ctf_cop_idle(&mut self, beacon: Slot) {
        let b = self.unit_box(beacon);
        let rect = Rect::new(b.left as i16, b.top as i16, b.right as i16, b.bottom as i16);
        let mut found = self.query.take();
        self.finder.border_query(rect, &mut found);
        let owner = self.units[beacon].player;
        for &c in &found {
            if self.units[c].player != owner {
                if self.units[c].unit_id.0 == FLAG {
                    self.kill_without_death_animation(c);
                }
            } else if self.carries_flag(c) {
                self.remove_cargo_and_carrier_state(c);
            }
        }
        found.clear();
        self.query.give(found);
        self.units[beacon].order_wait = 15;
    }

    /// CTF COP Idle 2 (0x9B, `order_ctf_cop_idle2`), every frame: a beacon moved by
    /// the Build command goes to its target if the spot still takes it, invisible units
    /// included, and takes card 0xE4; either way it goes back to 0x99.
    pub(super) fn order_ctf_cop_move(&mut self, beacon: Slot) {
        let u = &self.units[beacon];
        let (t, id, player) = (u.order_target.pos, u.unit_id, u.player);
        let [pw, ph] = units::PLACEBOX_SIZE[id.index()].map(i32::from);
        let tx = (i32::from(t.x) - pw / 2) / 32;
        let ty = (i32::from(t.y) - ph / 2) / 32;
        if self.placement_state(beacon, player, tx as i16, ty as i16, id, true) == 0 {
            self.end_collision_tracking(beacon);
            self.move_unit(beacon, t);
            self.begin_collision_tracking(beacon);
            self.set_buttons(beacon, BEACON_CARD);
        }
        self.issue_immediate_order_without_target(beacon, COP_INIT);
    }
}

#[cfg(test)]
mod tests {
    use super::carried_image;

    #[test]
    fn carried_images_follow_the_powerup_id() {
        assert_eq!(carried_image(0x80), 0x3be);
        assert_eq!(carried_image(0x81), 0x3bf);
        assert_eq!(carried_image(0xd7), 0x188);
        assert_eq!(carried_image(0xe3), 0x194);
    }
}
