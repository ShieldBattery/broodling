use super::ids::*;
use super::*;
use broodling_core::command::{Command, decode_command};

fn actor(unit_type: u16) -> ActorInfo {
    ActorInfo {
        tag: 0x0801,
        unit_type,
        pos: (320, 240),
        is_cloaked: false,
        is_burrowed: false,
    }
}

fn target(unit_type: u16) -> TargetInfo {
    TargetInfo {
        tag: 0x0802,
        unit_type,
        pos: (400, 300),
    }
}

#[test]
fn encodes_and_decodes_move_build_train_and_spells() {
    let mut buf = Vec::new();
    assert!(encode_unit_command(
        UnitCmd {
            kind: kind::MOVE,
            x: 512,
            y: 256,
            extra: 1,
        },
        actor(0),
        None,
        (128, 128),
        &mut buf,
    ));
    assert_eq!(buf[0], CMD_SELECT_EXT);
    assert_eq!(buf[6], CMD_TARGETED_ORDER_EXT);
    match decode_command(&buf[6..]) {
        Command::TargetedOrder {
            pos, order, queued, ..
        } => {
            assert_eq!((pos.x, pos.y), (512, 256));
            assert_eq!(order.0, ORDER_MOVE);
            assert!(queued);
        }
        other => panic!("unexpected {other:?}"),
    }

    buf.clear();
    assert!(encode_unit_command(
        UnitCmd {
            kind: kind::BUILD,
            x: 10,
            y: 20,
            extra: 156, // Protoss Pylon
        },
        actor(64),
        None,
        (128, 128),
        &mut buf,
    ));
    match decode_command(&buf[6..]) {
        Command::Build {
            order,
            tile,
            unit_type,
        } => {
            assert_eq!(order.0, ORDER_PLACE_PROTOSS_BUILDING);
            assert_eq!((tile.x, tile.y), (10, 20));
            assert_eq!(unit_type.0, 156);
        }
        other => panic!("unexpected {other:?}"),
    }

    buf.clear();
    assert!(encode_unit_command(
        UnitCmd {
            kind: kind::USE_TECH_POSITION,
            x: 600,
            y: 700,
            extra: 19, // Psionic Storm
        },
        actor(67),
        None,
        (128, 128),
        &mut buf,
    ));
    match decode_command(&buf[6..]) {
        Command::TargetedOrder { order, .. } => {
            assert_eq!(order.0, ORDER_CAST_PSIONIC_STORM);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn archon_warp_selects_both_templars() {
    let mut buf = Vec::new();
    assert!(encode_unit_command(
        UnitCmd {
            kind: kind::USE_TECH_UNIT,
            x: 0,
            y: 0,
            extra: TECH_ARCHON_WARP,
        },
        actor(67),
        Some(target(67)),
        (128, 128),
        &mut buf,
    ));
    // 0x63 + count(2) + 2*4 bytes = 10 bytes, then 0x2a
    assert_eq!(buf.len(), 11);
    assert_eq!(buf[0], CMD_SELECT_EXT);
    assert_eq!(buf[1], 2);
    assert_eq!(buf[10], CMD_MERGE_ARCHON);
}

#[test]
fn encodes_addon_from_factory_position() {
    let mut buf = Vec::new();
    let mut f = actor(113); // Factory: 128x96 (4x3 tiles)
    f.pos = (12 * 32 + 64, 34 * 32 + 48);
    assert!(encode_unit_command(
        UnitCmd {
            kind: kind::BUILD_ADDON,
            x: 0,
            y: 0,
            extra: 120, // Machine Shop
        },
        f,
        None,
        (128, 96),
        &mut buf,
    ));
    match decode_command(&buf[6..]) {
        Command::Build {
            order,
            tile,
            unit_type,
        } => {
            assert_eq!(order.0, ORDER_PLACE_ADDON);
            assert_eq!((tile.x, tile.y), (16, 35));
            assert_eq!(unit_type.0, 120);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn encodes_cancel_train_and_slots() {
    let mut buf = Vec::new();
    assert!(encode_unit_command(
        UnitCmd {
            kind: kind::CANCEL_TRAIN,
            x: 32_000,
            y: 32_032,
            extra: -2,
        },
        actor(160), // Protoss Gateway
        None,
        (128, 128),
        &mut buf,
    ));
    assert_eq!(&buf[6..], &[CMD_CANCEL_TRAIN, 0xfe, 0]);
    for slot in 0..=4 {
        buf.clear();
        assert!(encode_unit_command(
            UnitCmd {
                kind: kind::CANCEL_TRAIN_SLOT,
                x: 0,
                y: 0,
                extra: slot,
            },
            actor(160),
            None,
            (128, 128),
            &mut buf,
        ));
        assert_eq!(&buf[6..], &[CMD_CANCEL_TRAIN, slot as u8, 0]);
    }
    for invalid in [-2, -1, 5, 254] {
        buf.clear();
        assert!(!encode_unit_command(
            UnitCmd {
                kind: kind::CANCEL_TRAIN_SLOT,
                x: 0,
                y: 0,
                extra: invalid,
            },
            actor(160),
            None,
            (128, 128),
            &mut buf,
        ));
        assert!(buf.is_empty());
    }
}

#[test]
fn encodes_lift_land_and_spider_mines() {
    let mut buf = Vec::new();
    for flying in [106u16, 111, 113, 114, 116, 122, 130] {
        for (x, y) in [(0, 0), (32_000, 32_032)] {
            buf.clear();
            assert!(encode_unit_command(
                UnitCmd {
                    kind: kind::LIFT,
                    x,
                    y,
                    extra: 0,
                },
                actor(flying),
                None,
                (128, 96),
                &mut buf,
            ));
            assert_eq!(buf[6], CMD_LIFT_OFF);
        }
        buf.clear();
        assert!(encode_unit_command(
            UnitCmd {
                kind: kind::LAND,
                x: 127,
                y: 95,
                extra: 0,
            },
            actor(flying),
            None,
            (128, 96),
            &mut buf,
        ));
        match decode_command(&buf[6..]) {
            Command::Build {
                order,
                tile,
                unit_type,
            } => {
                assert_eq!(order.0, ORDER_BUILDING_LAND);
                assert_eq!((tile.x, tile.y), (127, 95));
                assert_eq!(unit_type.0, flying);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    // Non-flying buildings and units cannot lift or land.
    for non_flying in [7u16, 107, 120, 131] {
        buf.clear();
        assert!(!encode_unit_command(
            UnitCmd {
                kind: kind::LIFT,
                x: 0,
                y: 0,
                extra: 0,
            },
            actor(non_flying),
            None,
            (128, 96),
            &mut buf,
        ));
        assert!(!encode_unit_command(
            UnitCmd {
                kind: kind::LAND,
                x: 10,
                y: 10,
                extra: 0,
            },
            actor(non_flying),
            None,
            (128, 96),
            &mut buf,
        ));
    }

    // Vulture Spider Mines at a map pixel position.
    buf.clear();
    assert!(encode_unit_command(
        UnitCmd {
            kind: kind::USE_TECH_POSITION,
            x: 3503,
            y: 2831,
            extra: 3, // Spider_Mines
        },
        actor(2), // Terran Vulture
        None,
        (128, 96),
        &mut buf,
    ));
    match decode_command(&buf[6..]) {
        Command::TargetedOrder { pos, order, .. } => {
            assert_eq!((pos.x, pos.y), (3503, 2831));
            assert_eq!(order.0, ORDER_PLACE_MINE);
        }
        other => panic!("unexpected {other:?}"),
    }
}
