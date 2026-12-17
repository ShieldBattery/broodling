use super::*;
use crate::command::{Command, PlayerCommand};
use crate::orders::NO_FOW;
use broodling_rules::{OrderId, UnitId};

const MARINE: u16 = 0x00;
const ZERGLING: u16 = 0x25;
const COMMAND_CENTER: u16 = 0x6a;
const SCV: u16 = 0x07;
const BARRACKS: u16 = 0x6f;

fn unit(g: &mut Game, id: u16, x: i16, player: u8) -> Slot {
    let u = g.create_unit(UnitId(id), x, 500, player).expect("created");
    g.complete_unit_without_placement(u);
    u
}

fn events(g: &mut Game) -> Vec<Event> {
    g.drain_events().map(|r| r.event).collect()
}

fn id(g: &Game, u: Slot) -> u32 {
    g.event_unit_id(u).expect("followed")
}

fn named(id: u32, unit_type: u16, player: u8, x: i16) -> UnitRef {
    UnitRef {
        id,
        unit_type,
        player,
        x,
        y: 500,
    }
}

#[test]
fn a_game_without_a_log_records_nothing() {
    let mut g = crate::testkit::game();
    let u = unit(&mut g, MARINE, 500, 0);
    g.step_frame(&[]);
    assert!(!g.events_enabled());
    assert_eq!(g.drain_events().count(), 0);
    assert_eq!(g.event_unit_id(u), None);
}

#[test]
fn units_are_announced_complete_and_ids_are_never_reused() {
    let mut g = crate::testkit::game();
    let a = unit(&mut g, MARINE, 500, 0);
    g.enable_events(EventOptions::default());
    let tag = g.units.pool.tag_of(a).raw();
    assert_eq!(
        events(&mut g),
        vec![Event::UnitCreated {
            unit: named(1, MARINE, 0, 500),
            tag,
            source: UnitRef::NONE,
        }]
    );
    let b = unit(&mut g, MARINE, 600, 0);
    assert_eq!(id(&g, b), 2);
    assert!(matches!(
        events(&mut g)[..],
        [Event::UnitCreated {
            unit: UnitRef { id: 2, .. },
            ..
        }]
    ));
}

#[test]
fn a_kill_is_credited_to_the_attacker_when_the_death_is_recorded() {
    let mut g = crate::testkit::game();
    let marine = unit(&mut g, MARINE, 500, 0);
    let ling = unit(&mut g, ZERGLING, 520, 1);
    g.enable_events(EventOptions::default());
    events(&mut g);
    let (m, z) = (id(&g, marine), id(&g, ling));
    let hp = g.units[ling].flingy.hp;
    g.damage_unit(ling, hp as u32, marine, 0, true);
    for _ in 0..4 {
        g.step_frame(&[]);
    }
    let all = events(&mut g);
    let (marine, ling) = (named(m, MARINE, 0, 500), named(z, ZERGLING, 1, 520));
    assert!(all.contains(&Event::Damage {
        unit: ling,
        attacker: marine,
        attacker_player: Some(0),
        weapon: None,
        hp: hp as u32,
        shields: 0,
        hp_left: 0,
    }));
    let died = all
        .iter()
        .find(|e| matches!(e, Event::UnitDied { unit, .. } if unit.id == z));
    assert_eq!(
        died,
        Some(&Event::UnitDied {
            unit: ling,
            cause: Cause::Killed,
            killer: marine,
            killer_player: Some(0),
        }),
        "{all:?}"
    );
}

#[test]
fn order_and_status_changes_show_at_the_end_of_the_frame() {
    let mut g = crate::testkit::game();
    let ling = unit(&mut g, ZERGLING, 500, 1);
    g.enable_events(EventOptions::default());
    g.step_frame(&[]);
    events(&mut g);
    let z = id(&g, ling);
    let target = crate::flingy::Target {
        pos: crate::geom::Point::new(900, 500),
        unit: Slot::NONE,
    };
    // 0x06 Move.
    g.issue_immediate_order(ling, OrderId(0x06), target, NO_FOW);
    g.units[ling].ensnare_timer = 10;
    g.step_frame(&[]);
    let all = events(&mut g);
    assert!(
        all.iter().any(|e| matches!(
            e,
            Event::OrderChanged { unit, order: 0x06, target_x: 900, .. } if unit.id == z
        )),
        "{all:?}"
    );
    assert!(all.iter().any(|e| matches!(
        e,
        Event::StatusChanged {
            unit: UnitRef { id, unit_type: ZERGLING, player: 1, .. },
            status: Status::Ensnared,
            on: true,
        } if *id == z
    )));
}

#[test]
fn a_command_carries_the_units_it_acts_on() {
    let mut g = crate::testkit::game();
    let a = unit(&mut g, MARINE, 500, 0);
    let b = unit(&mut g, MARINE, 540, 0);
    g.enable_events(EventOptions::default());
    events(&mut g);
    let tags = vec![g.units.pool.tag_of(a), g.units.pool.tag_of(b)];
    let select = PlayerCommand {
        player: 0,
        command: Command::Select { tags },
    };
    g.step_frame(&[select]);
    let all = events(&mut g);
    let (ia, ib) = (id(&g, a), id(&g, b));
    let i = all
        .iter()
        .position(|e| matches!(e, Event::Command(c) if c.kind == CommandKind::Select))
        .expect("a select command");
    assert_eq!(
        all[i + 1..i + 3],
        [
            Event::CommandUnit { unit: ia },
            Event::CommandUnit { unit: ib }
        ]
    );
}

#[test]
fn a_train_without_minerals_is_refused_for_minerals() {
    let mut g = crate::testkit::game();
    let cc = unit(&mut g, COMMAND_CENTER, 800, 0);
    g.players.minerals[0] = 0;
    g.enable_events(EventOptions::default());
    events(&mut g);
    let tag = g.units.pool.tag_of(cc);
    let commands = [
        PlayerCommand {
            player: 0,
            command: Command::Select { tags: vec![tag] },
        },
        PlayerCommand {
            player: 0,
            command: Command::Train {
                unit_type: UnitId(SCV),
            },
        },
    ];
    g.step_frame(&commands);
    let all = events(&mut g);
    assert!(
        all.contains(&Event::Refused {
            unit: named(id(&g, cc), COMMAND_CENTER, 0, 800),
            item: SCV,
            site: None,
            phase: Phase::Command,
            reason: Refusal::Minerals,
        }),
        "{all:?}"
    );
}

#[test]
fn a_trained_unit_begins_at_the_supply_before_it() {
    let mut g = crate::testkit::game();
    // Terran: the race whose supply the player's counts are.
    g.players.races[0] = 1;
    g.players.minerals[0] = 500;
    let cc = unit(&mut g, COMMAND_CENTER, 800, 0);
    unit(&mut g, SCV, 500, 0);
    unit(&mut g, SCV, 540, 0);
    g.enable_events(EventOptions::default());
    events(&mut g);
    let tag = g.units.pool.tag_of(cc);
    let commands = [
        PlayerCommand {
            player: 0,
            command: Command::Select { tags: vec![tag] },
        },
        PlayerCommand {
            player: 0,
            command: Command::Train {
                unit_type: UnitId(SCV),
            },
        },
    ];
    g.step_frame(&commands);
    g.step_frame(&[]);
    let all = events(&mut g);
    let c = id(&g, cc);
    let started = all.iter().find(|e| matches!(e, Event::UnitStarted { .. }));
    assert!(
        matches!(
            started,
            Some(&Event::UnitStarted {
                unit: UnitRef { unit_type: SCV, player: 0, .. },
                producer: UnitRef { id, unit_type: COMMAND_CENTER, .. },
                supply: 4,
                ..
            }) if id == c
        ),
        "{all:?}"
    );
    // The unit started is the SCV's announcement: there is no creation besides.
    assert!(
        !all.iter().any(|e| matches!(e, Event::UnitCreated { .. })),
        "{all:?}"
    );
}

#[test]
fn a_canceled_building_is_reported_once() {
    let mut g = crate::testkit::game();
    let barracks = g
        .create_unit(UnitId(BARRACKS), 800, 500, 0)
        .expect("created");
    g.enable_events(EventOptions::default());
    events(&mut g);
    let b = id(&g, barracks);
    assert!(g.cancel_unit(barracks));
    for _ in 0..4 {
        g.step_frame(&[]);
    }
    let all = events(&mut g);
    let about: Vec<&Event> = all
        .iter()
        .filter(|e| {
            matches!(e, Event::BuildingCanceled { unit, .. }
            | Event::BuildingDestroyed { unit, .. } if unit.id == b)
        })
        .collect();
    assert_eq!(
        about,
        [&Event::BuildingCanceled {
            unit: named(b, BARRACKS, 0, 800),
            reverts_to: None,
        }],
        "{all:?}"
    );
}

#[test]
fn a_copy_of_the_game_leaves_the_log_alone() {
    let mut g = crate::testkit::game();
    unit(&mut g, MARINE, 500, 0);
    let plain = g.copy_buffer();
    g.enable_events(EventOptions::default());
    g.copy_from(&plain);
    assert!(g.events_enabled());
    assert_eq!(g.drain_events().count(), 1);
}
