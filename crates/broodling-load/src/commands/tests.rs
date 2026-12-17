//! Unit tests over hand-built bytes, and tests over real replays that skip when absent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use broodling_core::command::{Command, HotkeyAction, Point, split_tag, tag_shift};
use broodling_core::unit_pool::UnitTag;
use broodling_rules::{OrderId, TechId, UnitId, UpgradeId};

use super::*;
use crate::{LoadedReplay, game_setup_from_replay};

fn tag(raw: u32) -> UnitTag {
    UnitTag::from_raw(raw)
}

fn pt(x: i16, y: i16) -> Point {
    Point { x, y }
}

/// One record: frame tag, size, then the commands.
fn record(frame: u32, body: &[u8]) -> Vec<u8> {
    let mut v = frame.to_le_bytes().to_vec();
    v.push(u8::try_from(body.len()).unwrap());
    v.extend_from_slice(body);
    v
}

fn one(frame: u32, body: &[u8]) -> Result<Vec<FrameCommands>, CommandError> {
    decode_commands(&record(frame, body), &UserMap::identity(8))
}

fn single(body: &[u8]) -> Command {
    let mut batches = one(5, body).unwrap();
    assert_eq!(batches.len(), 1);
    let mut commands = batches.remove(0).commands;
    assert_eq!(commands.len(), 1, "{body:02x?}");
    commands.remove(0).command
}

#[test]
fn select_legacy_and_extended() {
    // Player 2 selects two units: legacy tags are 16 bits, extended 32.
    assert_eq!(
        single(&[2, 0x09, 2, 0x35, 0x08, 0x36, 0x08]),
        Command::Select {
            tags: vec![tag(0x0835), tag(0x0836)]
        }
    );
    assert_eq!(
        single(&[2, 0x63, 2, 0x35, 0x20, 0, 0, 0x36, 0x20, 0, 0]),
        Command::Select {
            tags: vec![tag(0x2035), tag(0x2036)]
        }
    );
    // A tag that needs more than 16 bits survives, which broodrep cannot do.
    let big = (1u32 << 13) | 3146;
    let mut body = vec![0, 0x64, 1];
    body.extend_from_slice(&big.to_le_bytes());
    let Command::SelectAdd { tags } = single(&body) else {
        panic!("not a shift select");
    };
    assert_eq!(tags, vec![tag(big)]);
    assert_eq!(split_tag(tags[0], tag_shift(3400)).slot, Some(3145));
    assert_eq!(
        single(&[0, 0x0b, 1, 1, 0]),
        Command::SelectRemove { tags: vec![tag(1)] }
    );
    assert_eq!(
        single(&[0, 0x65, 1, 1, 0, 0, 0]),
        Command::SelectRemove { tags: vec![tag(1)] }
    );
}

#[test]
fn select_counts_are_not_limited_here() {
    let mut body = vec![0, 0x09, 13];
    body.extend(std::iter::repeat_n(1u8, 26));
    let Command::Select { tags } = single(&body) else {
        panic!();
    };
    assert_eq!(tags.len(), 13);
    // Zero units is a valid empty select.
    assert_eq!(single(&[0, 0x09, 0]), Command::Select { tags: vec![] });
    assert_eq!(single(&[0, 0x63, 0]), Command::Select { tags: vec![] });
}

#[test]
fn build() {
    // Order 0x1e, tile (10, 20), unit type 0x6f.
    assert_eq!(
        single(&[1, 0x0c, 0x1e, 10, 0, 20, 0, 0x6f, 0]),
        Command::Build {
            order: OrderId(0x1e),
            tile: pt(10, 20),
            unit_type: UnitId(0x6f)
        }
    );
}

#[test]
fn right_click_both_forms() {
    assert_eq!(
        single(&[1, 0x14, 0x10, 0, 0x20, 0, 0x35, 0x08, 0xe4, 0, 1]),
        Command::RightClick {
            pos: pt(16, 32),
            target: tag(0x0835),
            fow_type: UnitId(0xe4),
            queued: true
        }
    );
    let mut ext = vec![1, 0x60, 0x10, 0, 0x20, 0];
    ext.extend_from_slice(&((1u32 << 13) | 7).to_le_bytes());
    ext.extend_from_slice(&[0xe4, 0, 0]);
    assert_eq!(
        single(&ext),
        Command::RightClick {
            pos: pt(16, 32),
            target: tag((1 << 13) | 7),
            fow_type: UnitId(0xe4),
            queued: false
        }
    );
    // Coordinates keep their bits: 0xffff is -1 as a signed pair.
    let Command::RightClick { pos, .. } = single(&[1, 0x14, 0xff, 0xff, 0, 0x80, 0, 0, 0, 0, 0])
    else {
        panic!();
    };
    assert_eq!(pos, pt(-1, i16::MIN));
}

#[test]
fn targeted_order_both_forms() {
    assert_eq!(
        single(&[1, 0x15, 1, 0, 2, 0, 3, 0, 0xe4, 0, 0x0a, 1]),
        Command::TargetedOrder {
            pos: pt(1, 2),
            target: tag(3),
            fow_type: UnitId(0xe4),
            order: OrderId(0x0a),
            queued: true
        }
    );
    let mut ext = vec![1, 0x61, 1, 0, 2, 0];
    ext.extend_from_slice(&0x0001_2003u32.to_le_bytes());
    ext.extend_from_slice(&[0xe4, 0, 0x0a, 0]);
    assert_eq!(
        single(&ext),
        Command::TargetedOrder {
            pos: pt(1, 2),
            target: tag(0x0001_2003),
            fow_type: UnitId(0xe4),
            order: OrderId(0x0a),
            queued: false
        }
    );
}

#[test]
fn small_commands() {
    assert_eq!(
        single(&[0, 0x13, 1, 4]),
        Command::Hotkey {
            action: HotkeyAction::Recall,
            group: 4
        }
    );
    assert_eq!(
        single(&[0, 0x13, 9, 4]),
        Command::Hotkey {
            action: HotkeyAction::Other(9),
            group: 4
        }
    );
    assert_eq!(
        single(&[0, 0x1f, 0x40, 0]),
        Command::Train {
            unit_type: UnitId(0x40)
        }
    );
    assert_eq!(
        single(&[0, 0x20, 0xfe, 0]),
        Command::CancelTrain { slot: 0xfe }
    );
    assert_eq!(single(&[0, 0x1a, 1]), Command::Stop { queued: true });
    assert_eq!(
        single(&[0, 0x2b, 0]),
        Command::HoldPosition { queued: false }
    );
    assert_eq!(
        single(&[0, 0x2f, 0xff, 0xff, 5, 0]),
        Command::LiftOff { pos: pt(-1, 5) }
    );
    assert_eq!(single(&[0, 0x30, 7]), Command::Research { tech: TechId(7) });
    assert_eq!(
        single(&[0, 0x32, 8]),
        Command::Upgrade {
            upgrade: UpgradeId(8)
        }
    );
    assert_eq!(
        single(&[0, 0x35, 0x82, 0]),
        Command::BuildingMorph {
            unit_type: UnitId(0x82)
        }
    );
    assert_eq!(single(&[0, 0x36]), Command::Stim);
    assert_eq!(single(&[0, 0x0f, 6]), Command::GameSpeed { speed: 6 });
    assert_eq!(single(&[0, 0x57, 1]), Command::LeaveGame { reason: 1 });
    assert_eq!(
        single(&[0, 0x29, 0x35, 0x08]),
        Command::Unload {
            passenger: tag(0x0835)
        }
    );
    assert_eq!(
        single(&[0, 0x62, 0x35, 0x20, 0, 0]),
        Command::Unload {
            passenger: tag(0x2035)
        }
    );
    assert_eq!(single(&[0, 0x05]), Command::NoEffect { id: 0x05 });
    // 0x24 has a length (1) but no handler.
    assert_eq!(single(&[0, 0x24]), Command::NoEffect { id: 0x24 });
}

#[test]
fn fixed_length_no_effect_commands_are_skipped_by_length() {
    let mut chat = vec![0, 0x5c, 0];
    chat.extend_from_slice(&[b'x'; 80]);
    let mut save = vec![0, 0x06];
    save.extend_from_slice(&[0; 32]);
    let mut body = chat;
    body.extend_from_slice(&save);
    body.extend_from_slice(&[0, 0x56, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    body.extend_from_slice(&[0, 0x58, 1, 2, 3, 4]);
    body.extend_from_slice(&[0, 0x55, 3]);
    body.extend_from_slice(&[0, 0x18]);
    let batches = one(1, &body).unwrap();
    let ids: Vec<_> = batches[0]
        .commands
        .iter()
        .map(|c| c.command.clone())
        .collect();
    assert_eq!(
        ids,
        vec![
            Command::NoEffect { id: 0x5c },
            Command::NoEffect { id: 0x06 },
            Command::NoEffect { id: 0x56 },
            Command::NoEffect { id: 0x58 },
            Command::NoEffect { id: 0x55 },
            Command::CancelConstruction,
        ]
    );
}

#[test]
fn unknown_users_are_skipped_but_still_read() {
    let users = UserMap::identity(2);
    let body = [0, 0x1d, 7, 0x09, 1, 1, 0, 1, 0x1d];
    let batches = decode_commands(&record(3, &body), &users).unwrap();
    let players: Vec<_> = batches[0].commands.iter().map(|c| c.player).collect();
    assert_eq!(players, vec![0, 1]);
}

#[test]
fn user_map_takes_the_first_matching_slot() {
    let slot = |slot_id, network_id| Player {
        slot_id,
        network_id,
        player_type: broodrep::PlayerType::Human,
        race: broodrep::Race::Terran,
        team: 0,
        name: String::new(),
    };
    let map = UserMap::from_slots(&[slot(3, 1), slot(5, 1), slot(6, 128), slot(0, 255)]);
    assert_eq!(map.player(1), Some(3));
    assert_eq!(map.player(128), Some(6));
    assert_eq!(map.player(2), None);
}

#[test]
fn batches_merge_only_consecutive_records() {
    let mut data = record(4, &[0, 0x1d]);
    data.extend(record(4, &[0, 0x1d]));
    data.extend(record(9, &[]));
    data.extend(record(4, &[0, 0x1d]));
    let batches = decode_commands(&data, &UserMap::identity(1)).unwrap();
    let shape: Vec<_> = batches
        .iter()
        .map(|b| (b.frame, b.commands.len()))
        .collect();
    assert_eq!(shape, vec![(4, 2), (9, 0), (4, 1)]);
}

/// Two records of 28 Builds each (448 data bytes, 56 commands), then `last`.
fn big_batch(frame: u32, user: u8, last: &[u8]) -> Vec<u8> {
    let build = [user, 0x0c, 0x1e, 1, 0, 2, 0, 0x6a, 0];
    let full: Vec<u8> = build.iter().copied().cycle().take(9 * 28).collect();
    let mut data = record(frame, &full);
    data.extend(record(frame, &full));
    data.extend(record(frame, last));
    data
}

#[test]
fn a_held_batch_past_512_bytes_runs_from_the_static_buffers() {
    let users = UserMap::identity(2);
    let stops: Vec<u8> = [1, 0x1a, 1].iter().copied().cycle().take(3 * 22).collect();
    // Frame 1 leaves a Stop as the 57th length and at data offset 448; frame 3's third record
    // takes it past 512 bytes, so held on step 2 it runs that Stop as its 57th command, as
    // player 1, and nothing after it (the lengths past it are still zero).
    let mut data = big_batch(1, 0, &[0, 0x1a, 0]);
    data.extend(big_batch(3, 1, &stops));
    let batches = decode_commands(&data, &users).unwrap();
    assert_eq!(batches[0].commands.len(), 57);
    let held = &batches[1].commands;
    assert_eq!(held.len(), 57);
    assert_eq!(
        held[56],
        PlayerCommand {
            player: 1,
            command: Command::Stop { queued: false }
        }
    );
    // Run on the step it is read (tag 2), the same batch runs whole from the heap copy.
    let mut whole = big_batch(1, 0, &[0, 0x1a, 0]);
    whole.extend(big_batch(2, 1, &stops));
    let whole = decode_commands(&whole, &users).unwrap();
    assert_eq!(whole[1].commands.len(), 56 + 22);
    // ShieldBattery's reader keeps no static buffers: held, it runs that same whole batch.
    let shieldbattery = decode_commands_with(&data, &users, Reader::ShieldBattery).unwrap();
    assert_eq!(shieldbattery[1].commands, whole[1].commands);
}

#[test]
fn shieldbattery_playback_never_refuses_a_held_batch() {
    let users = UserMap::identity(1);
    // A held batch past 512 bytes with more commands than the user table and the buffers past it
    // can follow: what SC:R's reader runs cannot be known, ShieldBattery's runs it whole.
    let stops: Vec<u8> = [0, 0x1a, 0].iter().copied().cycle().take(3 * 84).collect();
    let mut data = record(1, &[0, 0x1a, 0]);
    for _ in 0..37 {
        data.extend(record(3, &stops));
    }
    assert!(matches!(
        decode_commands(&data, &users),
        Err(CommandError::StaleBatch { frame: 3 })
    ));
    let batches = decode_commands_with(&data, &users, Reader::ShieldBattery).unwrap();
    assert_eq!(batches[1].commands.len(), 37 * 84);
}

#[test]
fn malformed_streams_error_cleanly() {
    let users = UserMap::identity(1);
    // Ids with no game length.
    for id in [
        0x00u8, 0x04, 0x16, 0x38, 0x54, 0x59, 0x5b, 0x5e, 0x67, 0x6a, 0xff,
    ] {
        assert!(matches!(
            one(1, &[0, id, 0, 0, 0, 0]),
            Err(CommandError::UnwritableId { .. })
        ));
    }
    // Never recorded.
    for id in [0x37u8, 0x5d, 0x5f, 0x66] {
        assert!(matches!(
            one(1, &[0, id, 0, 0, 0, 0, 0, 0]),
            Err(CommandError::UnwritableId { .. })
        ));
    }
    // A command running past its record, a lone user byte, a select with no count.
    assert!(matches!(
        one(1, &[0, 0x14, 0, 0]),
        Err(CommandError::Truncated { .. })
    ));
    assert!(matches!(one(1, &[0]), Err(CommandError::Truncated { .. })));
    assert!(matches!(
        one(1, &[0, 0x09]),
        Err(CommandError::Truncated { .. })
    ));
    assert!(matches!(
        one(1, &[0, 0x63, 2, 0, 0, 0, 0]),
        Err(CommandError::Truncated { .. })
    ));
    // A record longer than the data, and stray bytes at the end.
    let mut data = record(1, &[0, 0x1d]);
    data.pop();
    assert!(matches!(
        decode_commands(&data, &users),
        Err(CommandError::Truncated { .. })
    ));
    let mut data = record(1, &[0, 0x1d]);
    data.extend_from_slice(&[1, 2]);
    assert!(matches!(
        decode_commands(&data, &users),
        Err(CommandError::TrailingBytes { left: 2, .. })
    ));
    assert_eq!(decode_commands(&[], &users).unwrap(), vec![]);
}

#[test]
fn a_trailing_fragment_is_inert_only_at_the_replays_end() {
    let users = UserMap::identity(8);
    // A record at frame 452, then three bytes of a LeaveGame with no record header.
    let mut data = record(452, &[0, 0x57, 3]);
    data.extend_from_slice(&[1, 0x57, 3]);
    let batches = crate::decode_replay_commands(&data, &users, 452, Reader::Stock).unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].frame, 452);
    assert!(matches!(
        crate::decode_replay_commands(&data, &users, 460, Reader::Stock),
        Err(CommandError::TrailingBytes { left: 3, .. })
    ));
    // ShieldBattery's reader never runs a fragment.
    let batches = crate::decode_replay_commands(&data, &users, 460, Reader::ShieldBattery).unwrap();
    assert_eq!(batches.len(), 1);
}

#[test]
fn never_panics_on_noise() {
    // A cheap deterministic scramble over many lengths and seeds.
    let users = UserMap::identity(8);
    let mut state = 0x1234_5678u32;
    for len in 0..300 {
        let mut data = Vec::new();
        for _ in 0..len {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            data.push((state >> 24) as u8);
        }
        let _ = decode_commands(&data, &users);
    }
}

// ---- Real replays ----

fn replay_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata")
}

fn replay_files() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for folder in ["replays", "games"] {
        let dir = replay_dir().join(folder);
        let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        let before = paths.len();
        paths.extend(
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "rep")),
        );
        assert!(paths.len() > before, "no replays in {}", dir.display());
    }
    paths.sort();
    paths
}

fn load(path: &Path) -> Option<LoadedReplay> {
    let bytes = std::fs::read(path).ok()?;
    game_setup_from_replay(&bytes).ok()
}

/// The id a command was read from, with the extended forms folded into the legacy ones.
fn canonical_id(command: &Command) -> u8 {
    match command {
        Command::Select { .. } => 0x09,
        Command::SelectAdd { .. } => 0x0a,
        Command::SelectRemove { .. } => 0x0b,
        Command::Build { .. } => 0x0c,
        Command::SharedVision { .. } => 0x0d,
        Command::Alliance { .. } => 0x0e,
        Command::GameSpeed { .. } => 0x0f,
        Command::Cheat { .. } => 0x12,
        Command::Hotkey { .. } => 0x13,
        Command::RightClick { .. } => 0x14,
        Command::TargetedOrder { .. } => 0x15,
        Command::CancelConstruction => 0x18,
        Command::CancelMorph => 0x19,
        Command::Stop { .. } => 0x1a,
        Command::CarrierStop => 0x1b,
        Command::ReaverStop => 0x1c,
        Command::OrderNothing => 0x1d,
        Command::ReturnCargo { .. } => 0x1e,
        Command::Train { .. } => 0x1f,
        Command::CancelTrain { .. } => 0x20,
        Command::Cloak { .. } => 0x21,
        Command::Decloak { .. } => 0x22,
        Command::UnitMorph { .. } => 0x23,
        Command::Unsiege { .. } => 0x25,
        Command::Siege { .. } => 0x26,
        Command::TrainFighter => 0x27,
        Command::UnloadAll { .. } => 0x28,
        Command::Unload { .. } => 0x29,
        Command::MergeArchon => 0x2a,
        Command::HoldPosition { .. } => 0x2b,
        Command::Burrow { .. } => 0x2c,
        Command::Unburrow { .. } => 0x2d,
        Command::CancelNuke => 0x2e,
        Command::LiftOff { .. } => 0x2f,
        Command::Research { .. } => 0x30,
        Command::CancelResearch => 0x31,
        Command::Upgrade { .. } => 0x32,
        Command::CancelUpgrade => 0x33,
        Command::CancelAddon => 0x34,
        Command::BuildingMorph { .. } => 0x35,
        Command::Stim => 0x36,
        Command::LeaveGame { .. } => 0x57,
        Command::MergeDarkArchon => 0x5a,
        Command::NoEffect { id } => *id,
    }
}

fn broodrep_canonical_id(id: u8) -> u8 {
    match id {
        0x63..=0x65 => id - 0x63 + 0x09,
        0x60 => 0x14,
        0x61 => 0x15,
        0x62 => 0x29,
        id => id,
    }
}

fn tags_of(command: &Command) -> Vec<u32> {
    match command {
        Command::Select { tags } | Command::SelectAdd { tags } | Command::SelectRemove { tags } => {
            tags.iter().map(|t| t.raw()).collect()
        }
        Command::RightClick { target, .. } | Command::TargetedOrder { target, .. } => {
            vec![target.raw()]
        }
        Command::Unload { passenger } => vec![passenger.raw()],
        _ => Vec::new(),
    }
}

const POLE_STAR: &str = "games/TvP-1v1-Pole_Star_1.1-1775940490.rep";

#[test]
fn pole_star_opening() {
    let path = replay_dir().join(POLE_STAR);
    let mut replay = load(&path).unwrap_or_else(|| panic!("{} does not load", path.display()));
    assert_eq!(replay.setup.limits.units, 3400);
    let shift = tag_shift(replay.setup.limits.units);
    assert_eq!(shift, 13);
    for (i, slot) in replay.replay.slots().iter().enumerate() {
        eprintln!(
            "slot {i}: slot_id {} network_id {} {:?} {:?}",
            slot.slot_id, slot.network_id, slot.player_type, slot.race
        );
    }
    let batches = replay
        .commands(replay.setup.dispatch)
        .expect("the whole stream decodes");
    let total: usize = batches.iter().map(|b| b.commands.len()).sum();
    eprintln!("pole star: {} batches, {total} commands", batches.len());

    let range = |player: u8| match player {
        0 => 3141..=3145u32,
        3 => 3146..=3150u32,
        other => panic!("unexpected player {other}"),
    };
    let mut printed: BTreeMap<u8, usize> = BTreeMap::new();
    let mut outside = Vec::new();
    for batch in &batches {
        for pc in &batch.commands {
            let n = printed.entry(pc.player).or_default();
            if *n < 20 {
                *n += 1;
                eprintln!("  f{:>5} p{} {:?}", batch.frame, pc.player, pc.command);
            }
            if batch.frame >= 100 {
                continue;
            }
            if let Command::Select { tags }
            | Command::SelectAdd { tags }
            | Command::SelectRemove { tags } = &pc.command
            {
                for t in tags {
                    let parts = split_tag(*t, shift);
                    let slot = parts.slot.expect("a tag with a slot");
                    assert_eq!(parts.use_counter, 1, "frame {}", batch.frame);
                    if !range(pc.player).contains(&slot) {
                        // Slot 0 of a selection takes any unit (spec 3.2): player 3 clicks a
                        // mineral field at frame 35. Past slot 0 only own units are admitted.
                        assert!(
                            tags.len() == 1,
                            "frame {} player {}",
                            batch.frame,
                            pc.player
                        );
                        outside.push((batch.frame, pc.player, slot));
                    }
                }
            }
        }
    }
    assert_eq!(outside, vec![(35, 3, 3256)]);
    assert_eq!(printed.len(), 2, "both players issue commands: {printed:?}");
}

#[test]
fn every_replay_decodes_or_fails_cleanly() {
    for path in replay_files() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let Some(mut replay) = load(&path) else {
            eprintln!("{name}: not loadable as a game");
            continue;
        };
        match replay.commands(replay.setup.dispatch) {
            Err(e) => eprintln!("{name}: frames {}: ERROR {e}", replay.frames),
            Ok(batches) => {
                let mut by_id: BTreeMap<u8, usize> = BTreeMap::new();
                for pc in batches.iter().flat_map(|b| &b.commands) {
                    *by_id.entry(canonical_id(&pc.command)).or_default() += 1;
                }
                let total: usize = by_id.values().sum();
                let skipped = skipped_users(&mut replay);
                let ids: Vec<_> = by_id.iter().map(|(k, v)| format!("{k:02x}:{v}")).collect();
                eprintln!(
                    "{name}: frames {} batches {} commands {total} unmapped-user {skipped}\n  {}",
                    replay.frames,
                    batches.len(),
                    ids.join(" ")
                );
            }
        }
    }
}

/// How many commands the user map dropped, counted with broodrep's own reader.
fn skipped_users(replay: &mut LoadedReplay) -> usize {
    let users = UserMap::from_slots(replay.replay.slots());
    let Ok(Some(commands)) = replay
        .replay
        .read_commands_with_config(broodrep::CommandParseConfig::unlimited())
    else {
        return 0;
    };
    commands
        .iter()
        .filter(|c| users.player(c.player_id).is_none())
        .count()
}

#[test]
fn agrees_with_broodrep_where_it_should() {
    for path in replay_files() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let Some(mut replay) = load(&path) else {
            continue;
        };
        let Ok(batches) = replay.commands(replay.setup.dispatch) else {
            continue;
        };
        let users = UserMap::from_slots(replay.replay.slots());
        let Ok(Some(theirs)) = replay
            .replay
            .read_commands_with_config(broodrep::CommandParseConfig::unlimited())
        else {
            continue;
        };
        let theirs: Vec<_> = theirs
            .iter()
            .filter(|c| users.player(c.player_id).is_some())
            .collect();
        let ours: Vec<_> = batches
            .iter()
            .flat_map(|b| b.commands.iter().map(move |c| (b.frame, c)))
            .collect();
        let mut diffs: BTreeMap<String, usize> = BTreeMap::new();
        let mut bump = |key: String| *diffs.entry(key).or_default() += 1;
        if theirs.len() != ours.len() {
            bump(format!("count {} vs {}", theirs.len(), ours.len()));
        }
        for (t, (frame, o)) in theirs.iter().zip(&ours) {
            let tid = broodrep_canonical_id(t.command.type_id());
            let oid = canonical_id(&o.command);
            if t.frame != *frame || tid != oid || users.player(t.player_id) != Some(o.player) {
                bump(format!(
                    "sequence broke at theirs {tid:#04x} ours {oid:#04x}"
                ));
                break;
            }
            if matches!(tid, 0x09..=0x0b | 0x14 | 0x15 | 0x29) {
                let wide = tags_of(&o.command).iter().any(|&t| t > 0xffff);
                if wide {
                    bump(format!("{tid:#04x}: tag wider than 16 bits"));
                }
            }
        }
        eprintln!("{name}: broodrep disagreements: {diffs:?}");
    }
}
