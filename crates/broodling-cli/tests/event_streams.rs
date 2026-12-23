//! The streams `broodling events` writes: every game under `testdata/games` is played into one
//! with everything in it, which must read back as a header, events numbered without a gap and
//! snapshots, and name every type, reason and status it holds: an event the writer has no name
//! for would show as `UNSPECIFIED` or a bare number, and only an Interceptor or a Scarab may name
//! a parent, a Carrier or Reaver named before. Each game is also written with the default
//! filters and without, and the two must differ by exactly what the filters name.
//!
//! `BROODLING_REPLAY=<name>` (a file stem) checks one game. A debug build plays the first 2000
//! frames of each (`check_frames`).

use broodling_cli::{ReplayFile, Session, check_frames, games_to_check};
use broodling_core::events::EventOptions;
use broodling_event_schema::{FILE_DESCRIPTOR_SET, Frames, Reader, v1 as pb};
use broodling_events::{Writer, filter};
use prost_reflect::{DescriptorPool, DynamicMessage, ReflectMessage, Value};

/// The neutral player.
const NEUTRAL: u32 = 11;

/// The commands the selections filter leaves out.
const SELECTIONS: [pb::CommandKind; 7] = [
    pb::CommandKind::Select,
    pb::CommandKind::SelectAdd,
    pb::CommandKind::SelectRemove,
    pb::CommandKind::HotkeyAssign,
    pb::CommandKind::HotkeyRecall,
    pb::CommandKind::HotkeyAdd,
    pb::CommandKind::HotkeyOther,
];

/// The orders the Zerg lifecycle filter leaves out.
const LIFECYCLE_ORDERS: [pb::OrderType; 3] = [
    pb::OrderType::Larva,
    pb::OrderType::UnitMorph,
    pb::OrderType::ZergBirth,
];

/// One play of the game written as a stream with everything in it, once for each set of filters.
fn play(r: &ReplayFile, filters: &[Vec<String>]) -> Result<Vec<Vec<u8>>, String> {
    let mut s = Session::load(&r.path)?;
    s.game.enable_events(EventOptions { detail: true });
    let header = |filters: &[String]| pb::Header {
        options: Some(pb::Options {
            events: true,
            detail: true,
            summary_interval: 240,
            units: true,
            filters: filters.to_vec(),
        }),
        ..pb::Header::default()
    };
    let mut write = || -> std::io::Result<Vec<Vec<u8>>> {
        let mut outs = filters
            .iter()
            .map(|f| Writer::new(Vec::new(), header(f)))
            .collect::<std::io::Result<Vec<_>>>()?;
        loop {
            for e in s.game.drain_events() {
                for out in &mut outs {
                    out.event(&e)?;
                }
            }
            if s.game.frame % 240 == 0 {
                for out in &mut outs {
                    out.snapshot(&s.game)?;
                }
            }
            if s.done() || s.game.frame >= check_frames() {
                return outs.into_iter().map(Writer::finish).collect();
            }
            s.step();
        }
    };
    write().map_err(|e| e.to_string())
}

/// An enum value in `message` that says nothing, if there is one.
fn unnamed(message: &DynamicMessage) -> Option<String> {
    for field in message.descriptor().fields() {
        if field.supports_presence() && !message.has_field(&field) {
            continue;
        }
        let value = message.get_field(&field);
        let values = match &*value {
            Value::List(list) => &list[..],
            one => std::slice::from_ref(one),
        };
        for v in values {
            if let Some(found) = v.as_message().and_then(unnamed) {
                return Some(found);
            }
            let kind = field.kind();
            if let (Some(e), Some(n)) = (kind.as_enum(), v.as_enum_number())
                && e.get_value(n)
                    .is_none_or(|v| v.name().ends_with("_UNSPECIFIED"))
            {
                return Some(format!("{} is {n}", field.full_name()));
            }
        }
    }
    None
}

/// Every unit `message` names, at any depth.
fn units_named(message: &DynamicMessage, out: &mut Vec<pb::Unit>) {
    if message.descriptor().full_name() == "broodling.events.v1.Unit" {
        if let Ok(u) = message.transcode_to() {
            out.push(u);
        }
        return;
    }
    for (_, value) in message.fields() {
        let values = match value {
            Value::List(list) => &list[..],
            one => std::slice::from_ref(one),
        };
        for m in values.iter().filter_map(Value::as_message) {
            units_named(m, out);
        }
    }
}

/// Whether a unit type is a Carrier or a Reaver, heroes included.
fn hangar_type(t: i32) -> bool {
    pb::UnitType::try_from(t).is_ok_and(|t| {
        let name = t.as_str_name();
        ["CARRIER", "REAVER", "GANTRITHOR", "WARBRINGER"]
            .iter()
            .any(|n| name.contains(n))
    })
}

fn check(r: &ReplayFile) -> Result<String, String> {
    let bytes = play(r, &[Vec::new()])?.remove(0);
    // The type each unit was last named as, and the children named with and without a parent.
    let mut types = std::collections::HashMap::new();
    let (mut parented, mut orphans) = (0, 0);
    let pool = DescriptorPool::decode(FILE_DESCRIPTOR_SET).map_err(|e| e.to_string())?;
    let record = pool
        .get_message_by_name("broodling.events.v1.Record")
        .ok_or("no Record")?;
    let mut frames = Frames::new(&bytes[..]);
    let (mut records, mut events) = (0, 0);
    while let Some(frame) = frames.next_frame().map_err(|e| e.to_string())? {
        let message = DynamicMessage::decode(record.clone(), frame).map_err(|e| e.to_string())?;
        let typed: pb::Record = message.transcode_to().map_err(|e| e.to_string())?;
        let is_header = matches!(typed.kind, Some(pb::record::Kind::Header(_)));
        if is_header != (records == 0) {
            return Err(format!("record {records}: {typed:?}"));
        }
        if let Some(pb::record::Kind::Event(e)) = &typed.kind {
            if e.seq != events {
                return Err(format!("event {events} is numbered {}", e.seq));
            }
            events += 1;
        }
        if let Some(found) = unnamed(&message) {
            return Err(format!("{found}: {typed:?}"));
        }
        let mut units = Vec::new();
        units_named(&message, &mut units);
        for u in &units {
            types.insert(u.id, u.r#type);
        }
        for u in &units {
            let child = [
                pb::UnitType::ProtossInterceptor,
                pb::UnitType::ProtossScarab,
            ]
            .map(|t| t as i32)
            .contains(&u.r#type);
            match u.parent {
                Some(p) if !child || !types.get(&p).is_some_and(|&t| hangar_type(t)) => {
                    return Err(format!("{u:?} names parent {p}: {typed:?}"));
                }
                Some(_) => parented += 1,
                None if child => orphans += 1,
                None => {}
            }
        }
        records += 1;
    }
    Ok(format!(
        "{records} records, {events} events, {parented} Interceptors and Scarabs named with \
         their parent and {orphans} without"
    ))
}

#[test]
fn streams_read_back_whole_and_named() {
    let replays = games_to_check();
    let results: Vec<_> = std::thread::scope(|s| {
        let handles: Vec<_> = replays.iter().map(|r| s.spawn(|| check(r))).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("panicked".to_string())))
            .collect()
    });
    let mut failed = 0;
    for (r, result) in replays.iter().zip(&results) {
        match result {
            Ok(line) => println!("{}: {line}", r.name),
            Err(e) => {
                failed += 1;
                println!("{}: FAILED: {e}", r.name);
            }
        }
    }
    assert_eq!(failed, 0, "{failed} games failed");
}

/// Whether the default filters leave `record` of the unfiltered stream out, given when each
/// player who left did (player, frame).
fn filtered_out(record: &pb::Record, left: &[(u32, u32)]) -> bool {
    let neutral = |u: &Option<pb::Unit>| u.as_ref().is_some_and(|u| u.player == NEUTRAL);
    let hangar_child = |u: &Option<pb::Unit>| {
        u.as_ref().is_some_and(|u| {
            u.r#type == pb::UnitType::ProtossInterceptor as i32
                || u.r#type == pb::UnitType::ProtossScarab as i32
        })
    };
    match &record.kind {
        Some(pb::record::Kind::Unit(u)) => neutral(&u.unit),
        Some(pb::record::Kind::Event(e)) => match &e.kind {
            Some(pb::event::Kind::UnitCreated(c)) => neutral(&c.unit),
            Some(pb::event::Kind::Command(c)) => SELECTIONS.contains(&c.kind()),
            Some(pb::event::Kind::OrderChanged(o)) => {
                LIFECYCLE_ORDERS.contains(&o.order()) || hangar_child(&o.unit)
            }
            Some(pb::event::Kind::Damage(d)) => d.cause() == pb::DamageCause::Burning,
            _ => false,
        },
        Some(pb::record::Kind::Summary(s)) => left
            .iter()
            .any(|&(player, frame)| player == s.player && s.frame >= frame),
        _ => false,
    }
}

/// A record with its event number taken out, since leaving events out numbers the rest anew.
fn unnumbered(mut record: pb::Record) -> pb::Record {
    if let Some(pb::record::Kind::Event(e)) = &mut record.kind {
        e.seq = 0;
    }
    record
}

/// The game written with the default filters and without: the filtered stream must be the
/// unfiltered one less what the filters name, its events numbered without a gap.
fn check_filters(r: &ReplayFile) -> Result<(usize, usize), String> {
    let defaults = filter::DEFAULTS.map(String::from).to_vec();
    let streams = play(r, &[Vec::new(), defaults])?;
    let read = |bytes: &[u8]| -> Result<Vec<pb::Record>, String> {
        Reader::new(bytes)
            .collect::<std::io::Result<_>>()
            .map_err(|e| e.to_string())
    };
    let (unfiltered, filtered) = (read(&streams[0])?, read(&streams[1])?);
    let left: Vec<(u32, u32)> = unfiltered
        .iter()
        .filter_map(|r| match &r.kind {
            Some(pb::record::Kind::Event(e)) => match &e.kind {
                Some(pb::event::Kind::PlayerLeft(l)) => Some((l.player, e.frame)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let mut seq = 0;
    for r in &filtered {
        if let Some(pb::record::Kind::Event(e)) = &r.kind {
            if e.seq != seq {
                return Err(format!("filtered event {seq} is numbered {}", e.seq));
            }
            seq += 1;
        }
    }
    // The headers differ in their filters alone.
    let expected: Vec<pb::Record> = unfiltered[1..]
        .iter()
        .filter(|r| !filtered_out(r, &left))
        .cloned()
        .map(unnumbered)
        .collect();
    let got: Vec<pb::Record> = filtered[1..].iter().cloned().map(unnumbered).collect();
    if let Some(i) = (0..expected.len().max(got.len())).find(|&i| expected.get(i) != got.get(i)) {
        return Err(format!(
            "record {}: expected {:?}, got {:?}",
            i + 1,
            expected.get(i),
            got.get(i)
        ));
    }
    Ok((unfiltered.len() - filtered.len(), unfiltered.len()))
}

#[test]
fn filters_leave_out_what_they_name_and_nothing_else() {
    let replays = games_to_check();
    let results: Vec<_> = std::thread::scope(|s| {
        let handles: Vec<_> = replays
            .iter()
            .map(|r| s.spawn(|| check_filters(r)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("panicked".to_string())))
            .collect()
    });
    let (mut failed, mut left_out) = (0, 0);
    for (r, result) in replays.iter().zip(&results) {
        match result {
            Ok((out, of)) => {
                left_out += out;
                println!("{}: {out} of {of} records left out", r.name);
            }
            Err(e) => {
                failed += 1;
                println!("{}: FAILED: {e}", r.name);
            }
        }
    }
    assert_eq!(failed, 0, "{failed} games failed");
    assert!(left_out > 0, "the filters left nothing out of any game");
}
