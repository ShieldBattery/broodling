//! A game's event stream and state snapshots, written as JSON lines, CSV or Parquet
//! (`docs/events.md`).
//!
//! The engine records the events (`broodling_core::events`); this crate turns them, and
//! snapshots of the state taken between frames, into tables:
//!
//! - `game`: the map and one row per player slot.
//! - `events`: the event stream. As JSON lines it is one file, every kind in the order the
//!   events happened; as CSV or Parquet it is one file per kind under `events/`, each row with
//!   its `seq` in the whole stream.
//! - `summaries`: a row per player every few frames, on by default.
//! - `summary_units` (CSV and Parquet): the summaries' unit counts, one row per type. JSON lines
//!   hold them in the summary rows instead.
//! - `units`: a row per unit every few frames, on request.
//! - `build_order`: what each player began to make, at what supply and when
//!   (`build_order` module), written when the tables close.

mod build_order;
pub mod names;
mod record;
mod snapshot;
mod table;

pub use table::{Format, Row, Value};

use broodling_core::Game;
use broodling_core::events::{CommandEvent, Event, Record};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use table::Table;

/// One player slot of the game, as the replay names it.
#[derive(Clone, Debug, Default)]
pub struct PlayerInfo {
    /// The game's player number, which every other table uses.
    pub player: u8,
    pub name: String,
    pub race: String,
    pub team: u8,
    /// Human, computer, observer, ...
    pub kind: String,
}

/// What the replay says about the game.
#[derive(Clone, Debug, Default)]
pub struct GameInfo {
    pub map: String,
    pub title: String,
    /// The frames the replay holds.
    pub frames: u32,
    pub players: Vec<PlayerInfo>,
}

/// The tables of one game being written.
pub struct Output {
    dir: PathBuf,
    format: Format,
    /// The event stream is written; without it the events only feed the build order.
    events: bool,
    tables: BTreeMap<String, Table>,
    build_order: build_order::BuildOrder,
    seq: u64,
    /// A command waiting for its units, with its place in the stream and frame.
    command: Option<(u64, u32, CommandEvent, Vec<u32>)>,
}

impl Output {
    /// Write into `dir`, which is created if missing. Without `events` the event stream is
    /// left out and the events given only make the build order.
    pub fn create(dir: &Path, format: Format, events: bool) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            format,
            events,
            tables: BTreeMap::new(),
            build_order: build_order::BuildOrder::default(),
            seq: 0,
            command: None,
        })
    }

    fn push(&mut self, table: &str, row: &Row) -> io::Result<()> {
        if !self.tables.contains_key(table) {
            let path = self
                .dir
                .join(format!("{table}.{}", self.format.extension()));
            self.tables
                .insert(table.to_string(), Table::create(&path, self.format)?);
        }
        match self.tables.get_mut(table) {
            Some(t) => t.push(row),
            None => Ok(()),
        }
    }

    /// The `game` table.
    pub fn game(&mut self, info: &GameInfo) -> io::Result<()> {
        for p in &info.players {
            let row = vec![
                ("map", Value::text(info.map.as_str())),
                ("title", Value::text(info.title.as_str())),
                ("frames", Value::int(info.frames)),
                ("player", Value::int(p.player)),
                ("name", Value::text(p.name.as_str())),
                ("race", Value::text(p.race.as_str())),
                ("team", Value::int(p.team)),
                ("kind", Value::text(p.kind.as_str())),
            ];
            self.push("game", &row)?;
        }
        Ok(())
    }

    /// One event. A command is held until the units that follow it are in.
    pub fn event(&mut self, r: &Record) -> io::Result<()> {
        self.build_order.event(r);
        if !self.events {
            return Ok(());
        }
        if let Event::CommandUnit { unit } = r.event {
            if let Some((_, _, _, units)) = self.command.as_mut() {
                units.push(unit);
            }
            return Ok(());
        }
        self.flush_command()?;
        let seq = self.seq;
        self.seq += 1;
        if let Event::Command(c) = r.event {
            self.command = Some((seq, r.frame, c, Vec::new()));
            return Ok(());
        }
        let (kind, fields) = record::fields(r);
        self.event_row(seq, r.frame, kind, fields)
    }

    fn flush_command(&mut self) -> io::Result<()> {
        if let Some((seq, frame, c, units)) = self.command.take() {
            let fields = record::command(&c, &units);
            self.event_row(seq, frame, "command", fields)?;
        }
        Ok(())
    }

    fn event_row(&mut self, seq: u64, frame: u32, kind: &str, fields: Row) -> io::Result<()> {
        let mut row = vec![
            ("seq", Value::int(seq as i64)),
            ("frame", Value::int(frame)),
        ];
        if self.format == Format::JsonLines {
            row.push(("event", Value::text(kind)));
            row.extend(fields);
            self.push("events", &row)
        } else {
            row.extend(fields);
            self.push(&format!("events/{kind}"), &row)
        }
    }

    /// The summaries at the game's current frame, and with `units` a row per unit.
    pub fn snapshot(&mut self, game: &Game, units: bool) -> io::Result<()> {
        self.flush_command()?;
        let frame = Value::int(game.frame);
        for snapshot::Summary {
            player,
            row: fields,
            types,
        } in snapshot::summaries(game)
        {
            let mut row = vec![("frame", frame.clone())];
            if self.format == Format::JsonLines {
                row.extend(fields);
            } else {
                row.extend(
                    fields
                        .into_iter()
                        .filter(|(n, _)| !matches!(*n, "units" | "in_production")),
                );
                for (t, done, making) in types {
                    let unit_row = vec![
                        ("frame", frame.clone()),
                        ("player", Value::int(player)),
                        ("unit_type", record::unit_type(t)),
                        ("completed", Value::int(done)),
                        ("in_production", Value::int(making)),
                    ];
                    self.push("summary_units", &unit_row)?;
                }
            }
            self.push("summaries", &row)?;
        }
        if units {
            for fields in snapshot::units(game) {
                let mut row = vec![("frame", frame.clone())];
                row.extend(fields);
                self.push("units", &row)?;
            }
        }
        Ok(())
    }

    /// The number of items in the build order so far.
    pub fn build_order_len(&self) -> usize {
        self.build_order.len()
    }

    /// Write the build order and close every table.
    pub fn finish(mut self) -> io::Result<()> {
        self.flush_command()?;
        let order = std::mem::take(&mut self.build_order);
        for row in order.rows() {
            self.push("build_order", &row)?;
        }
        for (_, t) in std::mem::take(&mut self.tables) {
            t.finish()?;
        }
        Ok(())
    }
}
