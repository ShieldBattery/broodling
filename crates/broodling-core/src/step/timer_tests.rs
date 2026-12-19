//! Pass 9 with two quiet Supply Depots. Model each timer one step at a time, including
//! steps the body walk skips entirely (kernel spec 7).

use super::*;
use crate::unit::is_parked_body;
use broodling_rules::UnitId;
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
struct Timers {
    order: u8,
    wait: u8,
    movement: u8,
    cycle: u8,
    disabled: bool,
}

impl Timers {
    fn tick(&mut self) {
        self.order = self.order.saturating_sub(1);
        self.movement = self.movement.saturating_sub(1);
        self.cycle = (self.cycle + 1) % 8;
        if self.disabled {
            if self.order == 0 {
                self.order = 15;
            }
        } else if self.wait == 0 {
            self.wait = 8;
        } else {
            self.wait -= 1;
        }
    }

    fn check(self, g: &Game, u: Slot) {
        let expected = [self.order, self.wait, self.movement, self.cycle];
        let copy = g.unit(u);
        assert_eq!(
            [
                copy.order_timer.get(),
                copy.order_wait.get(),
                copy.move_target_update_timer.get(),
                copy.effects.cycle.get(),
            ],
            expected,
            "settled copy of {u:?}"
        );
        assert_eq!(
            [
                g.unit_order_timer(u),
                g.unit_order_wait(u),
                g.unit_move_target_update_timer(u),
                g.unit_status_cycle(u),
            ],
            expected,
            "accessors for {u:?}"
        );
    }
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Tick(u16),
    Restagger,
    Toggle(usize),
    Reset(usize, u8, u8),
    Wake,
    Swap,
}

struct Pair {
    game: Game,
    slots: [Slot; 2],
    model: [Timers; 2],
}

impl Pair {
    fn new() -> Self {
        let mut game = crate::testkit::game_with(crate::limits::PoolLimits::LEGACY);
        let slots = [400, 600].map(|x| {
            let u = game.create_unit(UnitId(0x6d), x, 400, 0).unwrap();
            game.complete_unit_without_placement(u);
            u
        });
        let model = [false, true].map(|disabled| Timers {
            order: if disabled { 1 } else { 255 },
            wait: if disabled { 255 } else { 8 },
            movement: 254,
            cycle: 7,
            disabled,
        });
        for (u, t) in slots.into_iter().zip(model) {
            let r = &mut game.units[u];
            r.order_timer.0 = t.order;
            r.order_wait.0 = t.wait;
            r.move_target_update_timer.0 = t.movement;
            r.effects.cycle.0 = t.cycle;
            if t.disabled {
                r.status_flags |= status::DISABLED;
            }
        }
        let mut pair = Self { game, slots, model };
        pair.run(Op::Tick(12));
        for u in slots {
            assert!(is_parked_body(pair.game.units.body_state[u.index()]));
        }
        pair
    }

    fn restore(&mut self, start: &Self) {
        self.game.copy_from(&start.game);
        self.slots = start.slots;
        self.model = start.model;
    }

    fn run(&mut self, op: Op) {
        let g = &mut self.game;
        match op {
            Op::Tick(n) => {
                for _ in 0..n {
                    g.frame += 1;
                    g.step_pass9_body();
                    for t in &mut self.model {
                        t.tick();
                    }
                }
            }
            Op::Restagger => {
                g.restagger_main_order();
                self.model[0].wait = 0;
                self.model[1].wait = 1;
            }
            Op::Toggle(i) => {
                let u = self.slots[i];
                g.wake_unit(u);
                g.units[u].status_flags ^= status::DISABLED;
                self.model[i].disabled ^= true;
            }
            Op::Reset(i, order, movement) => {
                let u = self.slots[i];
                g.wake_unit(u);
                g.units[u].order_timer.0 = order;
                g.units[u].move_target_update_timer.0 = movement;
                self.model[i].order = order;
                self.model[i].movement = movement;
            }
            Op::Wake => g.wake_player_units(0),
            Op::Swap => {
                let head = self.slots[0];
                g.units.active_unlink(head);
                g.activate_unit_second(head);
                self.slots.swap(0, 1);
                self.model.swap(0, 1);
            }
        }
        let units = &g.units;
        let active = units.active_body.iter(&units.body_links);
        let awake = self
            .slots
            .into_iter()
            .filter(|u| !is_parked_body(units.body_state[u.index()]));
        assert!(active.eq(awake), "active body order after {op:?}");
        for (u, t) in self.slots.into_iter().zip(self.model) {
            t.check(g, u);
        }
    }
}

/// The sprite sleeps at most 4095 walks. Cross both its expiry and the byte-sized
/// countdown boundary with a restagger and a wake in between.
#[test]
fn timers_survive_sprite_sleep_expiry() {
    let mut pair = Pair::new();
    for op in [
        Op::Tick(256),
        Op::Restagger,
        Op::Tick(4096),
        Op::Wake,
        Op::Tick(3),
    ] {
        pair.run(op);
    }
}

#[test]
fn short_timer_histories() {
    let ops = [
        Op::Tick(3),
        Op::Restagger,
        Op::Toggle(0),
        Op::Reset(1, 1, 2),
        Op::Wake,
        Op::Swap,
    ];
    let start = Pair::new();
    let mut pair = Pair::new();
    for len in 0..=3 {
        for mut code in 0..ops.len().pow(len) {
            pair.restore(&start);
            for _ in 0..len {
                pair.run(ops[code % ops.len()]);
                code /= ops.len();
            }
        }
    }
}

// Always advance time. Mix the full vocabulary with subsets of the five other operations.
fn histories() -> impl Strategy<Value = Vec<Op>> {
    prop_oneof![Just(0x1fu8), prop::bits::u8::sampled(2..5, 0..5)].prop_flat_map(|mask| {
        let reset = (0..2usize, any::<u8>(), any::<u8>()).prop_map(|(i, a, b)| Op::Reset(i, a, b));
        let op = prop_oneof![
            4 => prop_oneof![1u16..20, 253u16..=257].prop_map(Op::Tick),
            u32::from(mask & 1 != 0) => Just(Op::Restagger),
            u32::from(mask & 2 != 0) => (0..2usize).prop_map(Op::Toggle),
            u32::from(mask & 4 != 0) => reset,
            u32::from(mask & 8 != 0) => Just(Op::Wake),
            u32::from(mask & 16 != 0) => Just(Op::Swap),
        ];
        prop::collection::vec(op, 5..=32)
    })
}

#[test]
fn deferred_timers_match_every_body_step() {
    let start = Pair::new();
    let buffer = std::cell::RefCell::new(Pair::new());
    proptest!(|(ops in histories())| {
        let mut pair = buffer.borrow_mut();
        pair.restore(&start);
        for op in ops {
            pair.run(op);
        }
    });
}
