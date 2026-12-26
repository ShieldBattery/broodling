//! The iscript context the unit walks leave behind (`kernel.md` 3.2, 7).

use crate::events::DamageCause;
use crate::game::{Game, Program};
use crate::list::Slot;
use broodling_rules::UnitId;
use broodling_rules::generated::{flingy, images, sprites, units};
use broodling_rules::iscript::{Animation, Instr};

const MARINE: u16 = 0x00;
const MINERAL: u16 = 0xb0;
const PYLON: u16 = 0x9c;
const GATEWAY: u16 = 0xa0;

/// The stock program with the Gateway's Disable entry replaced by one that sets bit 1 of the
/// context flingy's order signal before its first wait.
fn signaling_disable() -> Program {
    let stock = Program::STOCK;
    let sprite = flingy::SPRITE[usize::from(units::FLINGY[usize::from(GATEWAY)])];
    let script = images::ISCRIPT[usize::from(sprites::IMAGE[usize::from(sprite)])];
    let base = u16::try_from(stock.instrs.len()).expect("fits");
    let mut instrs = stock.instrs.to_vec();
    instrs.extend([Instr::SignalOrder(1), Instr::Wait(1), Instr::Goto(base + 1)]);
    let mut scripts = stock.scripts.to_vec();
    let s = scripts
        .iter_mut()
        .find(|s| u32::from(s.id) == script)
        .expect("the Gateway's script");
    s.anims[Animation::Disable as usize] = Some(base);
    s.zeros &= !(1 << Animation::Disable as u32);
    Program {
        instrs: Vec::leak(instrs),
        scripts: Vec::leak(scripts),
    }
}

fn place(g: &mut Game, id: u16, x: i16, y: i16, player: u8) -> Slot {
    let u = g.create_unit(UnitId(id), x, y, player).expect("created");
    g.complete_unit_without_placement(u);
    u
}

/// A Marine at the head of the active list, a mineral field at its tail and a powered Gateway
/// between them, stepped until the field and the Gateway sleep deep, with no hidden unit: Pass 9
/// stops iterating before the field, while the game's walk ends on it.
fn sleeping_tail() -> (Game, Slot, Slot, Slot) {
    let mut g = crate::testkit::game().with_program(signaling_disable());
    g.ai = None;
    g.players.kinds[11] = crate::setup::player_kind::NEUTRAL;
    place(&mut g, MARINE, 400, 400, 0);
    let field = place(&mut g, MINERAL, 900, 400, 11);
    let pylon = place(&mut g, PYLON, 600, 600, 0);
    let gateway = place(&mut g, GATEWAY, 700, 600, 0);
    assert_eq!(g.units.active.tail(), field, "the field is the tail");
    for _ in 0..80 {
        g.step_frame(&[]);
    }
    let parked = |u: Slot| g.units.dormant[u.index()] == crate::dormant::dormancy::PARKED;
    assert!(
        parked(field) && parked(gateway),
        "the field and the Gateway sleep deep"
    );
    assert!(g.units.hidden.is_empty(), "no hidden unit");
    assert_eq!(
        g.units[gateway].status_flags & crate::unit::status::DISABLED,
        0,
        "powered"
    );
    (g, field, pylon, gateway)
}

/// A step's power update disables the Gateway once its Pylon is gone, and its Disable script
/// signals the context flingy: the unit the body walk left there, which is the active list's
/// tail when the walk ends on deep sleepers. A game whose units never sleep reaches the same.
#[test]
fn a_disable_after_the_body_walk_signals_the_walks_last_unit() {
    let (mut a, field, pylon, gateway) = sleeping_tail();
    let mut b = a.clone();
    for g in [&mut a, &mut b] {
        g.damage_unit(
            pylon,
            0x7fff_ffff,
            Slot::NONE,
            1,
            false,
            DamageCause::Weapon,
        );
    }
    for frame in 0..3 {
        a.step_frame(&[]);
        b.materialize_all_deep_sleepers();
        b.units.dormant.fill(0);
        b.step_frame(&[]);
        let signals = |g: &Game| {
            g.units
                .walk(g.units.active)
                .map(|u| (u, g.units[u].flingy.order_signal))
                .collect::<Vec<_>>()
        };
        assert_eq!(signals(&a), signals(&b), "frame {frame}");
    }
    assert_ne!(
        a.units[gateway].status_flags & crate::unit::status::DISABLED,
        0,
        "unpowered"
    );
    assert_eq!(
        a.units[field].flingy.order_signal & 1,
        1,
        "the field signaled"
    );
}
