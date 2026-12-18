//! The streams `broodling events` writes: every game under `testdata/games` is played into one
//! with everything in it, which must read back as a header, events numbered without a gap and
//! snapshots, and name every type, reason and status it holds: an event the writer has no name
//! for would show as `UNSPECIFIED` or a bare number.
//!
//! `BROODLING_REPLAY=<name>` (a file stem) checks one game. A debug build plays the first 2000
//! frames of each (`check_frames`).

use broodling_cli::{ReplayFile, Session, check_frames, games_to_check};
use broodling_core::events::EventOptions;
use broodling_event_schema::{FILE_DESCRIPTOR_SET, Frames, v1 as pb};
use broodling_events::Writer;
use prost_reflect::{DescriptorPool, DynamicMessage, ReflectMessage, Value};

fn play(r: &ReplayFile) -> Result<Vec<u8>, String> {
    let mut s = Session::load(&r.path)?;
    s.game.enable_events(EventOptions { detail: true });
    let header = pb::Header {
        options: Some(pb::Options {
            events: true,
            detail: true,
            summary_interval: 240,
            units: true,
        }),
        ..pb::Header::default()
    };
    let write = || -> std::io::Result<Vec<u8>> {
        let mut out = Writer::new(Vec::new(), header)?;
        loop {
            for e in s.game.drain_events() {
                out.event(&e)?;
            }
            if s.game.frame % 240 == 0 {
                out.snapshot(&s.game)?;
            }
            if s.done() || s.game.frame >= check_frames() {
                return out.finish();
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

fn check(r: &ReplayFile) -> Result<String, String> {
    let bytes = play(r)?;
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
        records += 1;
    }
    Ok(format!("{records} records, {events} events"))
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
