//! Gathering state (`gathering.md` 1.5, 2.1, 2.3, 2.4): claiming a resource and its waiting
//! list, the patch and depot searches, extraction and deposit.

mod search;

use super::gather::gid;
use crate::flingy::Target;
use crate::game::Game;
use crate::list::Slot;
use crate::sprite::{Placement, image_flags};
#[cfg(test)]
use crate::terrain::flags::bit;
use crate::timers::is_disabled;
use broodling_rules::ImageId;
use broodling_rules::iscript::Animation;
use broodling_rules::special_ability;

/// The amount animation of a mineral field (`map-init.md` 3.8 thresholds).
pub(crate) const fn mineral_animation(amount: u16) -> u8 {
    if amount >= 750 {
        0x14
    } else if amount >= 500 {
        0x0f
    } else if amount >= 250 {
        0x0e
    } else {
        0x0d
    }
}

/// What extraction takes from a resource holding `amount`: the amount left, the cargo, and
/// whether the resource is used up (a mineral field dies).
pub(crate) const fn extraction(amount: u16, mineral: bool) -> (u16, u8, bool) {
    if amount >= 8 {
        (amount - 8, 8, mineral && amount == 8)
    } else if mineral {
        (amount, amount as u8, true)
    } else {
        (0, 2, false)
    }
}

impl Game {
    /// `resume_waiting_worker_gathering_if_resource_idle(W)`, as a disable ends: a
    /// worker waiting at a resource no one holds (its holder left while the waiter was disabled,
    /// which `release_resource` skips) leaves the queue, drops its queued 0x59 and takes it.
    pub(crate) fn resume_waiting_worker(&mut self, w: Slot) {
        let u = &self.units[w];
        let r = u.worker.harvest_target;
        if crate::timers::is_disabled(u)
            || r.is_none()
            || broodling_rules::generated::units::SPECIAL_ABILITY_FLAGS
                [self.units[r].unit_id.index()]
                & special_ability::RESOURCE_CONTAINER
                == 0
            || u.worker.is_harvesting != 0
            || self.units[r].resource.has_awaiting_workers != 0
            || !matches!(u.order.0, 0x52 | 0x56)
            || u.order_state != 2
        {
            return;
        }
        self.unlink_waiter(r, w);
        self.remove_first_queued(w, broodling_rules::OrderId(0x59));
        self.try_begin_gathering(w, r);
    }

    /// `try_begin_resource_gathering(W, R)`.
    fn try_begin_gathering(&mut self, w: Slot, r: Slot) -> bool {
        if self.units[r].resource.has_awaiting_workers != 0 {
            return false;
        }
        self.units[r].resource.has_awaiting_workers = 1;
        let wu = &mut self.units[w];
        wu.worker.is_harvesting = 1;
        wu.worker.harvest_target = r;
        let wait_gas = wu.order == gid::WAIT_FOR_GAS;
        self.units.note_ref(r);
        if wait_gas {
            self.prepend_targeting_resource(w, gid::IN_GAS_BUILDING, r);
        } else {
            self.prepend_order(w, gid::MINING_INTERRUPTED, Target::default());
            self.prepend_targeting_resource(w, gid::MINING, r);
        }
        self.begin_next_queued_or_idle_order(w);
        true
    }

    fn prepend_targeting_resource(&mut self, w: Slot, o: broodling_rules::OrderId, r: Slot) {
        let pos = self.unit_pos(r);
        self.prepend_order(w, o, Target { pos, unit: r });
    }

    /// `begin_resource_gathering_or_wait(W, R)`.
    pub(crate) fn begin_gathering_or_wait(&mut self, w: Slot, r: Slot) {
        let u = &mut self.units[w];
        u.order_wait.0 = 0;
        u.order_state = 2;
        if self.try_begin_gathering(w, r) {
            return;
        }
        if self.units[w].worker.harvest_target.is_none() {
            let head = self.units[r].resource.first_awaiting_worker;
            let wk = &mut self.units[w].worker;
            wk.harvest_target = r;
            wk.next_awaiting = head;
            wk.prev_awaiting = Slot::NONE;
            self.units.note_ref(r);
            if head.is_some() {
                self.units[head].worker.prev_awaiting = w;
            }
            self.units[r].resource.first_awaiting_worker = w;
        }
        self.prepend_order(w, gid::WAITING_INTERRUPTED, Target::default());
    }

    /// Unlink a worker from a resource's waiting list (no membership test) and zero its three
    /// waiting fields.
    pub(crate) fn unlink_waiter(&mut self, r: Slot, w: Slot) {
        let (prev, next) = {
            let k = &self.units[w].worker;
            (k.prev_awaiting, k.next_awaiting)
        };
        if prev.is_some() {
            self.units[prev].worker.next_awaiting = next;
        } else {
            self.units[r].resource.first_awaiting_worker = next;
        }
        if next.is_some() {
            self.units[next].worker.prev_awaiting = prev;
        }
        let k = &mut self.units[w].worker;
        k.prev_awaiting = Slot::NONE;
        k.next_awaiting = Slot::NONE;
        k.harvest_target = Slot::NONE;
    }

    /// `release_resource_gathering_and_wake_waiter(W, R)`.
    pub(crate) fn release_resource(&mut self, w: Slot, r: Slot) {
        let k = &mut self.units[w].worker;
        k.is_harvesting = 0;
        k.harvest_target = Slot::NONE;
        if r.is_none() {
            return;
        }
        let res = &mut self.units[r].resource;
        res.has_awaiting_workers = res.has_awaiting_workers.wrapping_sub(1);
        let mut cur = res.first_awaiting_worker;
        let mut oldest = Slot::NONE;
        while cur.is_some() {
            let c = &self.units[cur];
            if !is_disabled(c) && matches!(c.order, gid::WAIT_FOR_GAS | gid::WAIT_FOR_MINERALS) {
                oldest = cur;
            }
            cur = c.worker.next_awaiting;
        }
        if oldest.is_none() {
            return;
        }
        self.unlink_waiter(r, oldest);
        self.remove_first_queued(oldest, gid::WAITING_INTERRUPTED);
        self.try_begin_gathering(oldest, r);
    }

    /// `extract_resource_into_worker_cargo(R, W)`.
    pub(crate) fn extract_resource(&mut self, r: Slot, w: Slot) {
        let id = self.units[r].unit_id.0;
        let mineral = crate::command::is_mineral_field(id);
        if !mineral && !matches!(id, 0x9d | 0x95 | 0x6e) {
            return;
        }
        let (left, n, used_up) = extraction(self.units[r].resource.amount, mineral);
        self.units[r].resource.amount = left;
        if used_up {
            self.kill_unit(r);
        } else if mineral {
            let anim = mineral_animation(left);
            if anim != self.units[r].resource.iscript_anim {
                self.units[r].resource.iscript_anim = anim;
                let a = match anim {
                    0x14 => Animation::WorkingToIdle,
                    0x0f => Animation::AlmostBuilt,
                    0x0e => Animation::SpecialState2,
                    _ => Animation::SpecialState1,
                };
                self.unit_set_animation(r, a, true);
            }
        }
        if n == 0 {
            return;
        }
        if self.units[w].worker.cargo_flags & 0x3 != 0 {
            self.remove_cargo_overlays(w);
            self.units[w].worker.cargo_flags = 0;
        }
        let base: u16 = match id {
            0x9d => 0x18f,
            0x95 => 0x191,
            0x6e => 0x193,
            _ => 0x18d,
        };
        let image = ImageId(if n >= 8 { base } else { base + 1 });
        self.set_cargo_if_empty(w, image, n, mineral);
    }

    /// `set_worker_resource_cargo_if_empty`: only for a worker carrying nothing:
    /// the cargo flag, the cargo image directly before the main image (Init inline, direction
    /// index 0, none of the iscript overlay fix-ups), its special offset, and the count, which
    /// is set even if the image was not created.
    fn set_cargo_if_empty(&mut self, w: Slot, image: ImageId, n: u8, mineral: bool) {
        if self.units[w].worker.cargo_flags != 0 {
            return;
        }
        self.units[w].worker.cargo_flags |= if mineral { 2 } else { 1 };
        let sprite = self.units[w].flingy.sprite;
        if let Some(created) = self.add_overlay_above_main_image(sprite, image)
            && self.images[created].flags & image_flags::SPECIAL_OFFSET == 0
        {
            self.images[created].flags |= image_flags::SPECIAL_OFFSET;
            self.update_special_offset(created);
        }
        self.units[w].worker.carried_resources = n;
    }

    /// `sprite_add_overlay_above_main_image` (`sprite_add_image_relative`): at
    /// offset (0, 0) directly before the main image, then direction index 0.
    pub(super) fn add_overlay_above_main_image(
        &mut self,
        sprite: Slot,
        image: ImageId,
    ) -> Option<Slot> {
        let main = self.sprites[sprite].main_image;
        let created = self.create_image(sprite, image, (0, 0), Placement::Before(main))?;
        if !self.images.is_live(created) {
            return None;
        }
        self.image_set_direction_index(created, 0);
        Some(created)
    }

    /// `remove_worker_cargo_overlays`: the first cargo shadow (0x195..=0x1A2),
    /// then the first cargo image (0x188..=0x194, else 0x3BE..=0x3BF), each freed.
    pub(super) fn remove_cargo_overlays(&mut self, w: Slot) {
        let sprite = self.units[w].flingy.sprite;
        if let Some(shadow) = self.first_image_in_range(sprite, 0x195, 0x1a2) {
            self.end_image(shadow);
        }
        if let Some(cargo) = self.carried_image(sprite) {
            self.end_image(cargo);
        }
    }

    /// `deposit_worker_resource_cargo(W)`.
    pub(crate) fn deposit_cargo(&mut self, w: Slot) {
        self.remove_cargo_overlays(w);
        let k = self.units[w].worker;
        let p = usize::from(self.units[w].player);
        let n = u32::from(k.carried_resources);
        if k.cargo_flags & 0x3 != 0 {
            self.event_delivered(w, k.cargo_flags & 0x2 == 0, k.carried_resources);
        }
        let pl = &mut self.players;
        if k.cargo_flags & 0x2 != 0 {
            pl.minerals[p] = pl.minerals[p].wrapping_add(n);
            pl.cumulative_minerals[p] = pl.cumulative_minerals[p].wrapping_add(n);
        } else if k.cargo_flags & 0x1 != 0 {
            pl.gas[p] = pl.gas[p].wrapping_add(n);
            pl.cumulative_gas[p] = pl.cumulative_gas[p].wrapping_add(n);
        }
        // `add_ai_available_resources`: the deposit joins this turn's AI budget,
        // whoever the player.
        if let Some(a) = self.ai.as_deref_mut().and_then(|a| a.players.get_mut(p)) {
            if k.cargo_flags & 0x2 != 0 {
                a.minerals_available = a.minerals_available.wrapping_add(n);
            } else if k.cargo_flags & 0x1 != 0 {
                a.gas_available = a.gas_available.wrapping_add(n);
            }
        }
        let k = &mut self.units[w].worker;
        k.cargo_flags = 0;
        k.carried_resources = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extraction_takes_eight_then_the_rest() {
        assert_eq!(extraction(1500, true), (1492, 8, false));
        assert_eq!(
            extraction(8, true),
            (0, 8, true),
            "the last 8 kill the field"
        );
        assert_eq!(extraction(5, true), (5, 5, true));
        assert_eq!(extraction(0, true), (0, 0, true));
        assert_eq!(
            extraction(5, false),
            (0, 2, false),
            "a depleted geyser gives 2"
        );
    }

    #[test]
    fn mineral_animation_thresholds() {
        assert_eq!(mineral_animation(1500), 0x14);
        assert_eq!(mineral_animation(750), 0x14);
        assert_eq!(mineral_animation(749), 0x0f);
        assert_eq!(mineral_animation(250), 0x0e);
        assert_eq!(mineral_animation(16), 0x0d);
    }

    fn worker(g: &mut Game) -> Slot {
        let w = g
            .create_unit(broodling_rules::UnitId(7), 600, 600, 0)
            .expect("created");
        g.units[w].order = gid::WAIT_FOR_MINERALS;
        w
    }

    #[test]
    fn waiters_queue_newest_first_and_wake_oldest_first() {
        let mut g = crate::testkit::game();
        let field = g
            .create_unit(broodling_rules::UnitId(0xb0), 500, 500, 11)
            .expect("created");
        let (a, b, c) = (worker(&mut g), worker(&mut g), worker(&mut g));
        for w in [a, b, c] {
            g.begin_gathering_or_wait(w, field);
        }
        let queue = |g: &Game, w: Slot| g.order_queue(w).map(|o| o.order.0).collect::<Vec<_>>();
        assert_eq!(g.units[a].order, gid::MINING, "the first claims");
        assert_eq!(queue(&g, a), vec![0x58]);
        assert_eq!(g.units[a].order_wait.0, 0);
        assert_eq!(
            g.units[field].resource.first_awaiting_worker, c,
            "newest first"
        );
        assert_eq!(g.units[c].worker.next_awaiting, b);
        assert_eq!((g.units[b].order_state, queue(&g, b)), (2, vec![0x59]));
        g.release_resource(a, field);
        assert_eq!(g.units[b].order, gid::MINING, "the oldest waiter is woken");
        assert_eq!(g.units[b].worker.harvest_target, field);
        assert_eq!(g.units[field].resource.first_awaiting_worker, c);
        assert_eq!(g.units[c].worker.next_awaiting, Slot::NONE);
        assert_eq!(g.units[field].resource.has_awaiting_workers, 1);
    }

    #[test]
    fn a_field_is_boxed_in_only_when_both_tiles_above_and_below_are_occupied() {
        let mut g = crate::testkit::game();
        // 64 by 32 at (96, 304), box 64..=127 x 288..=319: two tiles wide and one high, so
        // the samples are columns 2 and 3 of rows 8 and 10, and row 9 of columns 1 and 4. The
        // counts are the inclusive sizes over 32 (`unit_collision_width`), not `(R - L) / 32`.
        let field = g
            .create_unit(broodling_rules::UnitId(0xb0), 96, 304, 11)
            .expect("created");
        let w = usize::from(g.world.width());
        let b = g.unit_box(field);
        assert_eq!((b.left, b.top, b.right, b.bottom), (64, 288, 127, 319));
        let samples = [(2, 8), (3, 8), (2, 10), (3, 10), (1, 9), (4, 9)];
        for (i, &(x, y)) in samples.iter().enumerate() {
            assert!(!g.border_fully_occupied(field), "{i} of 6 occupied");
            g.world.flags[y * w + x] |= bit::OCCUPIED;
        }
        assert!(g.border_fully_occupied(field));
    }

    #[test]
    fn deposit_adds_the_cargo_to_both_counters() {
        let mut g = crate::testkit::game();
        let w = worker(&mut g);
        g.units[w].worker.cargo_flags = 2;
        g.units[w].worker.carried_resources = 8;
        g.deposit_cargo(w);
        assert_eq!(
            (g.players.minerals[0], g.players.cumulative_minerals[0]),
            (8, 8)
        );
        assert_eq!(g.units[w].worker.cargo_flags, 0);
        assert_eq!(g.units[w].worker.carried_resources, 0);
    }

    #[test]
    fn a_field_is_surrounded_only_with_its_sides_occupied_too() {
        // A field at (96, 304) with fields on the tiles above and below is still found by the
        // free-field search.
        let mut g = crate::testkit::game();
        let field = g
            .create_unit(broodling_rules::UnitId(0xb0), 96, 304, 11)
            .expect("created");
        let w = usize::from(g.world.width());
        g.world.flags.iter_mut().for_each(|f| *f &= !bit::OCCUPIED);
        let mut occupy = |x: usize, y: usize| g.world.flags[y * w + x] |= bit::OCCUPIED;
        for x in 2..=3 {
            occupy(x, 8);
            occupy(x, 10);
        }
        assert!(!g.border_fully_occupied(field));
        g.world.flags[9 * w + 1] |= bit::OCCUPIED;
        g.world.flags[9 * w + 4] |= bit::OCCUPIED;
        assert!(g.border_fully_occupied(field));
    }
}
