//! A game's events, state snapshots and build order, written as a stream of records
//! (`docs/events.md`).
//!
//! The engine records the events (`broodling_core::events`); this crate turns them, and
//! snapshots of the state taken between frames, into the messages of the event schema
//! (`broodling_event_schema`, `proto/`). What reads them needs the schema alone.

mod build_order;
mod convert;
pub mod filter;
mod rule;
mod snapshot;

use broodling_core::Game;
use broodling_core::events::{CommandEvent, Event, Record};
use broodling_event_schema::{SCHEMA_VERSION, v1 as pb, write_record};
use filter::Filters;
use std::io::{self, Write};

/// One game's stream being written.
pub struct Writer<W> {
    out: W,
    buffer: Vec<u8>,
    /// An event encoded for the filters' rules.
    scratch: Vec<u8>,
    options: pb::Options,
    filters: Filters,
    build_order: build_order::BuildOrder,
    seq: u32,
    /// A command waiting for its units, with its frame.
    command: Option<(u32, CommandEvent, Vec<u32>)>,
}

impl<W: Write> Writer<W> {
    /// Start the stream with `header`, whose schema version is filled in here. Its options say
    /// what follows: without `events` the events given only make the build order, with `units`
    /// each snapshot has a record per unit, and `filters` say what is left out (`filter`). A
    /// filter that is neither a name nor a rule is an `InvalidInput` error.
    pub fn new(out: W, header: pb::Header) -> io::Result<Self> {
        let options = header.options.clone().unwrap_or_default();
        let filters = Filters::parse(options.filters.iter().map(String::as_str))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let mut writer = Self {
            out,
            buffer: Vec::new(),
            scratch: Vec::new(),
            filters,
            options,
            build_order: build_order::BuildOrder::default(),
            seq: 0,
            command: None,
        };
        writer.record(pb::record::Kind::Header(pb::Header {
            schema_version: SCHEMA_VERSION.to_string(),
            ..header
        }))?;
        Ok(writer)
    }

    fn record(&mut self, kind: pb::record::Kind) -> io::Result<()> {
        let record = pb::Record { kind: Some(kind) };
        write_record(&mut self.out, &record, &mut self.buffer)
    }

    /// One event. A command is held until the units that follow it are in.
    pub fn event(&mut self, r: &Record) -> io::Result<()> {
        self.build_order.event(r);
        if !self.options.events {
            return Ok(());
        }
        if let Event::CommandUnit { unit } = r.event {
            if let Some((_, _, units)) = self.command.as_mut() {
                units.push(unit);
            }
            return Ok(());
        }
        self.flush_command()?;
        if let Event::Command(c) = r.event {
            self.command = Some((r.frame, c, Vec::new()));
            return Ok(());
        }
        match convert::event(&r.event) {
            Some(kind) => self.push(r.frame, kind),
            None => Ok(()),
        }
    }

    /// An event, unless a filter leaves it out.
    fn push(&mut self, frame: u32, kind: pb::event::Kind) -> io::Result<()> {
        if !self.filters.keeps(&kind, &mut self.scratch) {
            return Ok(());
        }
        let seq = self.seq;
        self.seq += 1;
        self.record(pb::record::Kind::Event(pb::Event {
            seq,
            frame,
            kind: Some(kind),
        }))
    }

    fn flush_command(&mut self) -> io::Result<()> {
        match self.command.take() {
            Some((frame, c, units)) => self.push(frame, convert::command(&c, units)),
            None => Ok(()),
        }
    }

    /// The summaries at the game's current frame, and with the `units` option every unit's
    /// state.
    pub fn snapshot(&mut self, game: &Game) -> io::Result<()> {
        self.flush_command()?;
        for summary in snapshot::summaries(game, self.filters.departed_players) {
            self.record(pb::record::Kind::Summary(summary))?;
        }
        if self.options.units {
            for unit in snapshot::units(game, self.filters.neutral_units) {
                self.record(pb::record::Kind::Unit(unit))?;
            }
        }
        Ok(())
    }

    /// The events written so far.
    pub const fn events(&self) -> u32 {
        self.seq
    }

    /// The items in the build order so far.
    pub const fn build_order_len(&self) -> usize {
        self.build_order.len()
    }

    /// Write the build order, which ends the stream, and give back what it was written to.
    pub fn finish(mut self) -> io::Result<W> {
        self.flush_command()?;
        let order = std::mem::take(&mut self.build_order);
        for item in order.items() {
            self.record(pb::record::Kind::BuildOrderItem(item))?;
        }
        self.out.flush()?;
        Ok(self.out)
    }
}
