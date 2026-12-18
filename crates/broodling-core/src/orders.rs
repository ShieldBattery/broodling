//! The order framework (orders spec 1.1 to 1.4): the order pool, each unit's queue, issuing an
//! order and activating the next one. Order bodies are not here.
//!
//! Which pool slot an order takes is not observable (kernel spec 4), so the pool is an
//! [`Arena`]: only the count against the `LMTS` limit is reproduced.

pub(crate) mod addon;
mod arbiter;
mod archon;
mod battery;
mod build;
mod burrow;
mod carrier;
mod cast;
mod dark_archon;
mod doodad;
mod follow;
mod gas;
mod gather;
mod gather_state;
mod hallucination;
pub(crate) mod hangar;
pub(crate) mod idle;
mod infest;
mod instant;
mod land;
mod lift;
mod matrix;
mod medic;
mod mine;
mod neutral;
mod nuke;
mod nydus;
mod powerup;
mod reaver;
mod repair;
mod scanner;
mod siege;
pub(crate) mod step;
#[cfg(test)]
mod tests;
mod transport;
mod trap;
mod warp;

pub(crate) use build::position_in_range;
pub(crate) use hangar::uses_hangar;

use crate::arena::Arena;
use crate::flingy::Target;
use crate::game::{Game, Inexact};
use crate::geom::Point;
use crate::list::{Link, List, Slot};
use crate::ruleset::{LogicFix, QueueLimitExemption};
use crate::unit::status;
use broodling_rules::OrderId;
use broodling_rules::generated::{orders, units};
use broodling_rules::special_ability;

/// The "no unit type" value of an order's fow unit.
pub const NO_FOW: u16 = 0xe4;

/// Order ids the framework names.
pub mod id {
    use broodling_rules::OrderId;
    pub const DIE: OrderId = OrderId(0x00);
    pub const NOTHING: OrderId = OrderId(0x17);
    pub const RESET_COLLISION: OrderId = OrderId(0x96);
    pub const RESET_HARVEST_COLLISION: OrderId = OrderId(0x97);
    pub const BUILD: OrderId = OrderId(0x21);
    pub const CLOAK: OrderId = OrderId(0x6d);
    pub const FATAL: OrderId = OrderId(0xbc);
    pub const RESCUABLE: OrderId = OrderId(0xa1);
    pub const NEUTRAL: OrderId = OrderId(0xa2);
}

/// The rules column "a subunit inherits this order" (orders.dat column 4).
fn subunit_inherits(order: OrderId) -> bool {
    orders::UNKNOWN_4[order.index()] == 1
}

/// One queued order (orders spec 1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueuedOrder {
    pub order: OrderId,
    /// The unit type a build order places; [`NO_FOW`] for none.
    pub fow: u16,
    pub target: Target,
}

impl Default for QueuedOrder {
    fn default() -> Self {
        Self {
            order: id::NOTHING,
            fow: NO_FOW,
            target: Target::default(),
        }
    }
}

/// The order pool and the links of every unit's queue.
#[derive(Clone, Debug)]
pub struct Orders {
    pub(crate) arena: Arena<QueuedOrder>,
    pub(crate) links: Box<[Link]>,
    capacity: u32,
}

impl Orders {
    pub fn new(capacity: u32) -> Self {
        Self {
            arena: Arena::new(capacity),
            links: vec![Link::UNLINKED; capacity as usize].into_boxed_slice(),
            capacity,
        }
    }

    /// Orders in use.
    pub fn used(&self) -> u32 {
        self.arena.count().used()
    }

    /// `order_pool_supply_is_low` (spec 1.1): `used >= capacity - capacity / 10`.
    pub fn is_low(&self) -> bool {
        self.used() >= self.capacity - self.capacity / 10
    }

    /// A queue's orders, front first.
    pub fn queue(&self, queue: List) -> impl Iterator<Item = QueuedOrder> + '_ {
        queue.iter(&self.links).map(|o| self.arena[o])
    }
}

/// Whether an order counts toward the highlight count.
fn highlighted(order: OrderId) -> bool {
    orders::HIGHLIGHT[order.index()] != 0xffff
}

impl Game {
    /// `append_order` (spec 1.2) at the tail. An empty pool changes nothing.
    pub(crate) fn append_order(&mut self, unit: Slot, o: QueuedOrder) {
        let tail = self.units[unit].order_queue.tail();
        self.append_order_after(unit, o, tail);
    }

    /// `append_order` with its `after` argument: behind that queued order, or at the head of an
    /// empty queue.
    pub(crate) fn append_order_after(&mut self, unit: Slot, o: QueuedOrder, after: Slot) {
        self.wake_unit(unit);
        let Some(slot) = self.orders.arena.alloc() else {
            return;
        };
        self.orders.arena[slot] = o;
        let u = &mut self.units[unit];
        if highlighted(o.order) {
            u.order_queue_count = u.order_queue_count.wrapping_add(1);
        }
        if after.is_none() {
            u.order_queue.push_head(&mut self.orders.links, slot);
        } else {
            u.order_queue
                .insert_after(&mut self.orders.links, after, slot);
        }
        self.units.queued_unit_targets[unit.index()] += u16::from(o.target.unit.is_some());
        self.units.note_ref(o.target.unit);
    }

    /// A command's queued order (`append_order_targeting_unit` and friends): appended at the
    /// tail, nothing activated. The caller has made the limit tests.
    pub(crate) fn append_queued_order(
        &mut self,
        unit: Slot,
        order: OrderId,
        target: Target,
        fow: u16,
    ) {
        self.append_order(unit, QueuedOrder { order, fow, target });
    }

    /// `prepend_order_*` (spec 1.2): before the head, or into an empty queue. No pool-low test;
    /// `insert_order_before` refuses a unit with AI above 8 highlighted orders.
    pub(crate) fn prepend_order(&mut self, unit: Slot, order: OrderId, target: Target) {
        self.prepend_order_fow(unit, order, target, NO_FOW);
    }

    /// [`Game::prepend_order`] with the order's fog unit type (`insert_order_before`
    /// takes one; the `prepend_order_*` wrappers pass 0xE4).
    pub(crate) fn prepend_order_fow(
        &mut self,
        unit: Slot,
        order: OrderId,
        target: Target,
        fow: u16,
    ) {
        self.wake_unit(unit);
        let o = QueuedOrder { order, fow, target };
        let head = self.units[unit].order_queue.head();
        if head.is_none() {
            return self.append_order(unit, o);
        }
        let u = &self.units[unit];
        if u.ai != crate::ai::UnitAi::None && u.order_queue_count > 8 {
            // Read from the binary; not confirmed against a dump.
            return self.mark_inexact(Inexact::Unsupported(
                "an AI unit's order insertion past 8 highlighted orders",
            ));
        }
        let Some(slot) = self.orders.arena.alloc() else {
            return;
        };
        self.orders.arena[slot] = o;
        let u = &mut self.units[unit];
        if highlighted(order) {
            u.order_queue_count = u.order_queue_count.wrapping_add(1);
        }
        u.order_queue
            .insert_before(&mut self.orders.links, head, slot);
        self.units.queued_unit_targets[unit.index()] += u16::from(o.target.unit.is_some());
        self.units.note_ref(o.target.unit);
    }

    /// `remove_first_queued_order_by_id`: the first match from the head.
    pub(crate) fn remove_first_queued(&mut self, unit: Slot, order: OrderId) {
        let found = self.units[unit]
            .order_queue
            .iter(&self.orders.links)
            .find(|&o| self.orders.arena[o].order == order);
        if let Some(o) = found {
            self.remove_queued_order(unit, o);
        }
    }

    /// The order at the head of the queue, if any.
    pub(crate) fn first_queued(&self, unit: Slot) -> Option<OrderId> {
        let head = self.units[unit].order_queue.head().get()?;
        Some(self.orders.arena[head].order)
    }

    /// `issue_order_*` (spec 1.3): `prepare_issue_order` without activation.
    pub(crate) fn issue_order_without_target(&mut self, unit: Slot, order: OrderId, clear: bool) {
        self.prepare_issue_order(unit, order, Target::default(), NO_FOW, clear);
    }

    /// `clear_order_queue`: remove every order from the head.
    pub(crate) fn clear_order_queue(&mut self, unit: Slot) {
        while let Some(head) = self.units[unit].order_queue.head().get() {
            self.remove_queued_order(unit, head);
        }
    }

    /// `remove_queued_order`: unlink, adjust the highlight count, free the slot.
    pub(crate) fn remove_queued_order(&mut self, unit: Slot, slot: Slot) -> QueuedOrder {
        let o = self.orders.arena[slot];
        let u = &mut self.units[unit];
        u.order_queue.unlink(&mut self.orders.links, slot);
        if highlighted(o.order) {
            u.order_queue_count = u.order_queue_count.wrapping_sub(1);
            if u.order_queue_count == 0xff {
                u.order_queue_count = 0;
            }
        }
        self.orders.arena.free(slot);
        self.units.queued_unit_targets[unit.index()] -= u16::from(o.target.unit.is_some());
        o
    }

    /// `active_order_can_bypass_queue_limits` (spec 1.3), on the unit's current order.
    fn bypasses_queue_limits(&self, unit: Slot) -> bool {
        let current = self.units[unit].order;
        match self.ruleset.queue_limit_exemption {
            QueueLimitExemption::AllOrders => true,
            QueueLimitExemption::DieOnly => current == id::DIE,
            QueueLimitExemption::DieAndHarvesterCollisionReset => {
                current == id::DIE || current == id::RESET_HARVEST_COLLISION
            }
        }
    }

    /// `prepare_issue_order` (spec 1.3): trim the queue's tail, then append the order.
    pub fn prepare_issue_order(
        &mut self,
        unit: Slot,
        order: OrderId,
        target: Target,
        fow: u16,
        clear: bool,
    ) {
        if self.units[unit].order == id::DIE {
            return;
        }
        let shieldbattery_limits = self.logic_fix(LogicFix::OrderQueueLimits);
        while let Some(tail) = self.units[unit].order_queue.tail().get() {
            let t = self.orders.arena[tail].order;
            let remove = if clear {
                orders::INTERRUPTIBLE[t.index()] == 1 || t == order
            } else {
                t == order
            };
            if !remove {
                break;
            }
            self.remove_queued_order(unit, tail);
        }
        let new = QueuedOrder { order, fow, target };
        if shieldbattery_limits {
            // ShieldBattery's `prepare_issue_order` and `can_allocate_order`
            // (`bw_scr/game.rs`): Die always fits; an order a command issued needs fewer than 12
            // queued and the pool not low; one the game inserts, fewer than 20. No flying-SCV
            // exception, and Cloak is queued like any other order.
            let queued = self.units[unit].order_queue.len(&self.orders.links);
            let fits = order == id::DIE
                || if self.processing_commands {
                    queued < 12 && !self.orders.is_low()
                } else {
                    queued < 20
                };
            if fits {
                self.append_order(unit, new);
            }
            return;
        }
        if self.units[unit].order == id::BUILD
            && order == id::RESET_COLLISION
            && self.units[unit].order_queue_count >= 8
        {
            self.append_order(unit, new);
        }
        let limited = self.orders.is_low() || self.units[unit].order_queue_count >= 8;
        if limited && !self.bypasses_queue_limits(unit) {
            return;
        }
        if order == id::CLOAK {
            // The current order goes back in front of the queue, Cloak before it,
            // and the unit takes the head at once; the caller's activation then takes the
            // current order again, so nothing cloaks.
            let u = &self.units[unit];
            let (current, at, fow) = (u.order, u.order_target, u.order_fow_unit);
            self.prepend_order_fow(unit, current, at, fow);
            self.prepend_order_fow(unit, id::CLOAK, target, NO_FOW);
            self.units[unit].status_flags &= !crate::unit::status::ORDER_NOT_INTERRUPTIBLE;
            return self.begin_next_queued_or_idle_order(unit);
        }
        self.append_order(unit, new);
    }

    /// `issue_immediate_order_*` (spec 1.3): order flag 1, a replacing issue, then activation.
    pub fn issue_immediate_order(&mut self, unit: Slot, order: OrderId, target: Target, fow: u16) {
        self.units[unit].order_flags |= 1;
        self.prepare_issue_order(unit, order, target, fow, true);
        self.do_next_queued_order(unit);
    }

    /// `issue_immediate_order_without_target`.
    pub fn issue_immediate_order_without_target(&mut self, unit: Slot, order: OrderId) {
        self.issue_immediate_order(unit, order, Target::default(), NO_FOW);
    }

    /// `do_next_queued_order` (spec 1.4): activate the head of the queue, then ShieldBattery's
    /// `RestartStalledWalk` where it applies.
    pub fn do_next_queued_order(&mut self, unit: Slot) {
        self.do_next_queued_order_body(unit);
        self.restart_stalled_walk(unit);
    }

    fn do_next_queued_order_body(&mut self, unit: Slot) {
        let u = &self.units[unit];
        let Some(head) = u.order_queue.head().get() else {
            return;
        };
        // A burrowed unit with AI unburrows first for any order but Die, Burrowed, Unburrow
        // and Computer AI (a Spider Mine never; a Lurker not for Guard or Attack Fixed Range):
        // Unburrow goes in before the head, at the unit's position, and the clearing call
        // starts it.
        let next = self.orders.arena[head].order.0;
        if u.ai != crate::ai::UnitAi::None
            && u.status_flags & status::BURROWED != 0
            && !matches!(next, 0 | 0x75 | 0x76 | 0x9c)
            && u.unit_id.0 != 0x0d
            && !(u.unit_id.0 == 0x67 && matches!(next, 0x02 | 0x0b))
        {
            let pos = self.unit_pos(unit);
            let target = Target {
                pos,
                unit: Slot::NONE,
            };
            self.prepend_order(unit, OrderId(0x76), target);
            return self.begin_next_clearing(unit);
        }
        let not_interruptible =
            u.status_flags & (status::ORDER_NOT_INTERRUPTIBLE | status::NO_BREAK) != 0;
        if not_interruptible && self.orders.arena[head].order != id::DIE {
            return;
        }
        // Woken before its order wait and move-target timer are written, so a deep-sleeping
        // unit is brought up to date first and the writes are not aged by its sleep.
        self.wake_unit(unit);
        let o = self.remove_queued_order(unit, head);
        let u = &mut self.units[unit];
        if orders::INTERRUPTIBLE[o.order.index()] == 0 {
            u.status_flags |= status::ORDER_NOT_INTERRUPTIBLE;
        } else {
            u.status_flags &= !status::ORDER_NOT_INTERRUPTIBLE;
        }
        u.status_flags &= !(0x8 | 0x0800_0000);
        u.order_flags &= !1;
        u.order_wait.0 = 0;
        u.move_target_update_timer.0 = 0;
        self.set_order(unit, o);
        // A unit with no AI forgets its previous attacker.
        if self.units[unit].ai == crate::ai::UnitAi::None {
            self.units[unit].previous_attacker = Slot::NONE;
        }
        self.reset_unbreakable_iscript(unit);
        self.order_turret(unit, o);
    }

    /// `set_object_order_*` (spec 1.4 step 7): state 0, and the target from the order.
    fn set_order(&mut self, unit: Slot, o: QueuedOrder) {
        self.wake_unit(unit);
        let target = match o.target.unit.get() {
            Some(t) => {
                let s = self.units[t].flingy.sprite;
                let pos = if s.is_some() {
                    self.sprites[s].pos
                } else {
                    Point::default()
                };
                (Target { pos, unit: t }, NO_FOW)
            }
            None => (
                Target {
                    pos: o.target.pos,
                    unit: Slot::NONE,
                },
                o.fow,
            ),
        };
        let u = &mut self.units[unit];
        u.order = o.order;
        u.order_state = 0;
        u.order_target = target.0;
        u.order_fow_unit = target.1;
        self.units.note_ref(target.0.unit);
    }

    /// Spec 1.4 step 10: hand the order to a turret through the parent's rules row.
    fn order_turret(&mut self, unit: Slot, o: QueuedOrder) {
        let u = &self.units[unit];
        let sub = u.subunit;
        if sub.is_none()
            || units::SPECIAL_ABILITY_FLAGS[u.unit_id.index()] & special_ability::SUBUNIT != 0
            || units::SPECIAL_ABILITY_FLAGS[self.units[sub].unit_id.index()]
                & special_ability::SUBUNIT
                == 0
        {
            return;
        }
        let (p, s) = (u.unit_id.index(), self.units[sub].unit_id.index());
        let order = o.order.0;
        let mapped = if order == units::RETURN_TO_IDLE[p] {
            OrderId(units::RETURN_TO_IDLE[s])
        } else if order == units::ATTACK_UNIT[p] {
            OrderId(units::ATTACK_UNIT[s])
        } else if order == units::ATTACK_MOVE[p] {
            OrderId(units::ATTACK_MOVE[s])
        } else if subunit_inherits(o.order) {
            o.order
        } else {
            return;
        };
        if o.target.unit.is_some() {
            self.units[sub].order_flags |= 1;
            self.prepare_issue_order(sub, mapped, o.target, NO_FOW, true);
            self.do_next_queued_order(sub);
        } else {
            let target = Target {
                pos: o.target.pos,
                unit: Slot::NONE,
            };
            self.issue_immediate_order(sub, mapped, target, o.fow);
        }
    }
}

impl crate::recopy::Recopy for Orders {
    fn recopy(&mut self, src: &Self) {
        let Self {
            arena,
            links,
            capacity,
        } = self;
        arena.recopy(&src.arena);
        links.recopy(&src.links);
        capacity.clone_from(&src.capacity);
    }

    fn reserve_like(&mut self, src: &Self) {
        self.arena.reserve_like(&src.arena);
    }
}
