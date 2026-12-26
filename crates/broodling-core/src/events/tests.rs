use super::*;
use crate::command::{Command, PlayerCommand};
use crate::orders::NO_FOW;
use broodling_rules::{OrderId, UnitId};

const MARINE: u16 = 0x00;
const ZERGLING: u16 = 0x25;
const COMMAND_CENTER: u16 = 0x6a;
const SCV: u16 = 0x07;
const BARRACKS: u16 = 0x6f;
const ENGINEERING_BAY: u16 = 0x7a;
const MEDIC: u16 = 0x22;
const DARK_ARCHON: u16 = 0x3f;
const ARBITER: u16 = 0x47;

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
        parent: NO_UNIT,
    }
}

/// The player selects `units` and gives `command`; the events of that frame and `after` more.
fn give(g: &mut Game, units: &[Slot], command: Command, after: u32) -> Vec<Event> {
    let tags = units.iter().map(|&u| g.units.pool.tag_of(u)).collect();
    let commands =
        [Command::Select { tags }, command].map(|command| PlayerCommand { player: 0, command });
    g.step_frame(&commands);
    for _ in 0..after {
        g.step_frame(&[]);
    }
    events(g)
}

/// Every refusal among `all`: the unit's id, what it was for, when and why.
fn refusals(all: &[Event]) -> Vec<(u32, Action, Phase, Refusal)> {
    all.iter()
        .filter_map(|e| match *e {
            Event::Refused {
                unit,
                action,
                phase,
                reason,
                ..
            } => Some((unit.id, action, phase, reason)),
            _ => None,
        })
        .collect()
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
    g.damage_unit(ling, hp as u32, marine, 0, true, DamageCause::Weapon);
    for _ in 0..4 {
        g.step_frame(&[]);
    }
    let all = events(&mut g);
    let (marine, ling) = (named(m, MARINE, 0, 500), named(z, ZERGLING, 1, 520));
    assert!(all.contains(&Event::Damage {
        unit: ling,
        attacker: marine,
        attacker_player: Some(0),
        cause: DamageCause::Weapon,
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
fn a_command_names_only_the_units_it_reaches() {
    let mut g = crate::testkit::game();
    let mine = unit(&mut g, MARINE, 500, 0);
    let theirs = unit(&mut g, MARINE, 540, 1);
    g.enable_events(EventOptions::default());
    let (m, t) = (id(&g, mine), id(&g, theirs));
    // From logic version 9 a command passes over the selection's units of other players.
    // (A selection keeps another player's unit only behind one of theirs.)
    for (version, reached) in [(8, vec![t, m]), (9, vec![m])] {
        g.play.logic.version = version;
        let all = give(&mut g, &[theirs, mine], Command::Stop { queued: false }, 0);
        let i = all
            .iter()
            .position(|e| matches!(e, Event::Command(c) if c.kind == CommandKind::Stop))
            .expect("a stop command");
        let units: Vec<u32> = all[i + 1..]
            .iter()
            .map_while(|e| match *e {
                Event::CommandUnit { unit } => Some(unit),
                _ => None,
            })
            .collect();
        assert_eq!(units, reached, "version {version}: {all:?}");
    }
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
            action: Action::Train(SCV),
            target: UnitRef::NONE,
            at: None,
            phase: Phase::Command,
            reason: Refusal::Minerals,
        }),
        "{all:?}"
    );
}

#[test]
fn a_full_queue_is_the_reason_once_it_is_full() {
    let mut g = crate::testkit::game();
    g.players.minerals[0] = 1000;
    let cc = unit(&mut g, COMMAND_CENTER, 800, 0);
    g.enable_events(EventOptions::default());
    let train = Command::Train {
        unit_type: UnitId(SCV),
    };
    let mut all = Vec::new();
    for _ in 0..6 {
        all.extend(give(&mut g, &[cc], train.clone(), 0));
    }
    let full = (
        id(&g, cc),
        Action::Train(SCV),
        Phase::Command,
        Refusal::QueueFull,
    );
    assert_eq!(refusals(&all), [full], "{all:?}");
}

#[test]
fn an_upgrade_says_what_it_lacks() {
    // Terran Infantry Weapons: 100 minerals and 100 gas.
    const WEAPONS: u8 = 7;
    let mut g = crate::testkit::game();
    g.players.upgrade_max[0][usize::from(WEAPONS)] = 3;
    let bay = unit(&mut g, ENGINEERING_BAY, 800, 0);
    g.enable_events(EventOptions::default());
    let b = id(&g, bay);
    let mut reasons = Vec::new();
    for (minerals, gas) in [(0, 0), (100, 0), (100, 100), (500, 500)] {
        g.players.minerals[0] = minerals;
        g.players.gas[0] = gas;
        let command = Command::Upgrade {
            upgrade: broodling_rules::UpgradeId(WEAPONS),
        };
        let all = give(&mut g, &[bay], command, 0);
        for (unit, action, phase, reason) in refusals(&all) {
            assert_eq!(
                (unit, action, phase),
                (b, Action::Upgrade(WEAPONS), Phase::Command)
            );
            reasons.push(reason);
        }
    }
    let expected = [Refusal::Minerals, Refusal::Gas, Refusal::InProgress];
    assert_eq!(reasons, expected);
}

#[test]
fn a_group_command_passes_over_the_units_it_is_not_for() {
    const STIM_PACKS: u8 = 0;
    let mut g = crate::testkit::game();
    g.players.tech_available[0][usize::from(STIM_PACKS)] = 1;
    g.players.tech_researched[0][usize::from(STIM_PACKS)] = 0;
    let marine = unit(&mut g, MARINE, 500, 0);
    let medic = unit(&mut g, MEDIC, 540, 0);
    g.enable_events(EventOptions::default());
    let m = id(&g, marine);
    let stim = Action::Use(STIM_PACKS);
    let all = give(&mut g, &[marine, medic], Command::Stim, 0);
    let unresearched = (m, stim, Phase::Command, Refusal::NotResearched);
    assert_eq!(refusals(&all), [unresearched], "{all:?}");
    g.players.tech_researched[0][usize::from(STIM_PACKS)] = 1;
    g.units[marine].flingy.hp = 0xa00;
    let all = give(&mut g, &[marine, medic], Command::Stim, 0);
    let too_hurt = (m, stim, Phase::Command, Refusal::HitPoints);
    assert_eq!(refusals(&all), [too_hurt], "{all:?}");
}

#[test]
fn a_spell_is_refused_for_energy_or_cast_and_lands() {
    const MIND_CONTROL: u8 = 0x1b;
    let mut g = crate::testkit::game();
    let archon = unit(&mut g, DARK_ARCHON, 500, 0);
    let marine = unit(&mut g, MARINE, 560, 1);
    g.enable_events(EventOptions::default());
    let a = id(&g, archon);
    let at = named(id(&g, marine), MARINE, 1, 560);
    let cast = |g: &mut Game, energy: u16| {
        g.units[archon].energy = energy;
        events(g);
        g.issue_immediate_order_targeting(archon, OrderId(0xb6), marine);
        for _ in 0..40 {
            // Every player sees the whole map.
            g.world.vision.reveal_all_visible();
            g.vision_stamps.touch_all();
            g.step_frame(&[]);
        }
        events(g)
    };
    let all = cast(&mut g, 0);
    let lacking = (a, Action::Use(MIND_CONTROL), Phase::Order, Refusal::Energy);
    assert_eq!(refusals(&all), [lacking], "{all:?}");
    let all = cast(&mut g, 200 << 8);
    let spell = Spell::Tech(MIND_CONTROL);
    let i = all
        .iter()
        .position(|e| {
            matches!(e, Event::SpellCast { unit, spell: s, target, .. }
                if unit.id == a && *s == spell && *target == at)
        })
        .unwrap_or_else(|| panic!("no cast: {all:?}"));
    // The unit as the spell found it, still its old owner's.
    assert!(
        matches!(all[i + 1], Event::SpellHit { unit, caster, spell: s }
            if unit == at && caster.id == a && s == spell),
        "{all:?}"
    );
    assert!(refusals(&all).is_empty(), "{all:?}");
}

#[test]
fn recall_lands_on_units_where_it_found_them() {
    let mut g = crate::testkit::game();
    let arbiter = unit(&mut g, ARBITER, 500, 0);
    let near = unit(&mut g, MARINE, 1000, 0);
    unit(&mut g, MARINE, 1200, 0);
    g.units[arbiter].energy = 200 << 8;
    g.enable_events(EventOptions::default());
    events(&mut g);
    let (a, n) = (id(&g, arbiter), id(&g, near));
    let target = crate::flingy::Target {
        pos: crate::geom::Point::new(1000, 500),
        unit: Slot::NONE,
    };
    g.issue_immediate_order(arbiter, OrderId(0x89), target, NO_FOW);
    for _ in 0..60 {
        g.step_frame(&[]);
    }
    let all = events(&mut g);
    let hits: Vec<_> = all
        .iter()
        .filter_map(|e| match *e {
            Event::SpellHit { unit, caster, .. } => Some((unit, caster.id)),
            _ => None,
        })
        .collect();
    assert_eq!(hits, [(named(n, MARINE, 0, 1000), a)], "{all:?}");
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

#[test]
fn a_hit_power_overwhelming_cancels_is_logged_as_no_damage() {
    let mut g = crate::testkit::game();
    let marine = unit(&mut g, MARINE, 500, 0);
    let ling = unit(&mut g, ZERGLING, 520, 1);
    g.players.kinds[0] = crate::setup::player_kind::HUMAN;
    g.players.kinds[1] = crate::setup::player_kind::COMPUTER;
    g.players.cheat_flags = crate::cheats::bit::POWER_OVERWHELMING;
    g.enable_events(EventOptions::default());
    events(&mut g);
    let hp = g.units[marine].flingy.hp;
    g.damage_unit(marine, 0x80, ling, 1, true, DamageCause::Weapon);
    let hits: Vec<_> = events(&mut g)
        .into_iter()
        .filter_map(|e| match e {
            Event::Damage { hp: d, hp_left, .. } => Some((d, hp_left)),
            _ => None,
        })
        .collect();
    assert_eq!(g.units[marine].flingy.hp, hp);
    assert_eq!(hits, [(0, hp)]);
}

#[test]
fn a_burning_building_takes_damage_from_its_fire() {
    let mut g = crate::testkit::game();
    let barracks = unit(&mut g, BARRACKS, 600, 0);
    g.units[barracks].flingy.hp /= 4;
    g.enable_events(EventOptions::default());
    events(&mut g);
    for _ in 0..48 {
        g.step_frame(&[]);
    }
    let b = id(&g, barracks);
    let burns: Vec<_> = events(&mut g)
        .into_iter()
        .filter_map(|e| match e {
            Event::Damage {
                unit,
                attacker,
                cause,
                weapon,
                ..
            } if unit.id == b => Some((attacker.is_none(), cause, weapon)),
            _ => None,
        })
        .collect();
    assert!(!burns.is_empty());
    assert!(
        burns
            .iter()
            .all(|&hit| hit == (true, DamageCause::Burning, None)),
        "{burns:?}"
    );
}
