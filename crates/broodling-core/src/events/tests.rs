use super::*;
use crate::command::{Command, PlayerCommand};
use crate::orders::NO_FOW;
use broodling_rules::{OrderId, UnitId};

const MARINE: u16 = 0x00;
const ZERGLING: u16 = 0x25;
const COMMAND_CENTER: u16 = 0x6a;
const SCV: u16 = 0x07;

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
fn units_present_at_the_start_are_announced_and_ids_are_never_reused() {
    let mut g = crate::testkit::game();
    let a = unit(&mut g, MARINE, 500, 0);
    g.enable_events(EventOptions::default());
    let tag = g.units.pool.tag_of(a).raw();
    assert_eq!(
        events(&mut g),
        vec![
            Event::UnitCreated {
                unit: 1,
                tag,
                unit_type: MARINE,
                player: 0,
                x: 500,
                y: 500,
            },
            Event::UnitCompleted {
                unit: 1,
                unit_type: MARINE,
                player: 0,
            },
        ]
    );
    let b = unit(&mut g, MARINE, 600, 0);
    assert_eq!(id(&g, b), 2);
    assert!(matches!(
        events(&mut g)[..],
        [
            Event::UnitCreated { unit: 2, .. },
            Event::UnitCompleted { unit: 2, .. }
        ]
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
    assert!(all.contains(&Event::Damage {
        unit: z,
        attacker: m,
        player: Some(0),
        weapon: None,
        hp: hp as u32,
        shields: 0,
        hp_left: 0,
    }));
    let died = all
        .iter()
        .find(|e| matches!(e, Event::UnitDied { unit, .. } if *unit == z));
    assert!(
        matches!(
            died,
            Some(Event::UnitDied {
                killer,
                killer_player: Some(0),
                unit_type: ZERGLING,
                ..
            }) if *killer == m
        ),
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
        all.iter().any(
            |e| matches!(e, Event::OrderChanged { unit, order: 0x06, x: 900, .. } if *unit == z)
        ),
        "{all:?}"
    );
    assert!(all.contains(&Event::StatusChanged {
        unit: z,
        status: Status::Ensnared,
        on: true,
    }));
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
            unit: id(&g, cc),
            unit_type: SCV,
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
    let started = all
        .iter()
        .find(|e| matches!(e, Event::ProductionStarted { .. }));
    assert!(
        matches!(
            started,
            Some(&Event::ProductionStarted {
                unit_type: SCV,
                player: 0,
                supply: 4,
                ..
            })
        ),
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
    assert_eq!(g.drain_events().count(), 2);
}
