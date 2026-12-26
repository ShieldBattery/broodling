//! Parquet tables, one per kind of event and of snapshot, with every game's rows in them.
//!
//! The columns come from the schema's description:
//!
//! - A message within a message becomes columns under its name: `unit` is `unit_id`, `unit_type`,
//!   `unit_player`, `unit_x` and `unit_y`, all null when it is not set.
//! - A `oneof` becomes two columns: its name, holding which of its fields is set, and the name
//!   with `_value`. `action` is `train` and `action_value` `TERRAN_MARINE`.
//! - An enum is the name of its value without the part every value shares, or the number for one
//!   the schema does not name.
//! - A repeated field is a list, of structs for repeated messages.
//! - Whole numbers are 64-bit and signed, so one column subtracts from another.

use crate::stream::{Game, RECORD, kind_of};
use broodling_event_schema::SCHEMA_VERSION;
use parquet::basic::Compression;
use parquet::data_type::{BoolType, ByteArray, ByteArrayType, FloatType, Int64Type};
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::parser::parse_message_type;
use prost_reflect::{
    Cardinality, DynamicMessage, EnumDescriptor, FieldDescriptor, Kind, MessageDescriptor,
    OneofDescriptor, Value,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::Arc;

/// The rows a row group holds before it is written.
const ROW_GROUP: usize = 1 << 17;

/// The tables of the records that are not events, by the field of `Record` each is.
const TABLES: [(&str, &str); 4] = [
    ("header", "games"),
    ("summary", "summaries"),
    ("unit", "units"),
    ("build_order_item", "build_order"),
];

/// A column's values, buffered until its row group is written.
enum Values {
    Int(Vec<i64>),
    Float(Vec<f32>),
    Text(Vec<ByteArray>),
    Bool(Vec<bool>),
}

struct Column {
    values: Values,
    /// 1 where there is a value, 0 for a null or an empty list.
    defined: Vec<i16>,
    /// For a list, 0 where a row begins and 1 within it.
    repeated: Option<Vec<i16>>,
}

impl Column {
    const fn new(values: Values, list: bool) -> Self {
        Self {
            values,
            defined: Vec::new(),
            repeated: if list { Some(Vec::new()) } else { None },
        }
    }

    fn null(&mut self) {
        self.defined.push(0);
        if let Some(r) = &mut self.repeated {
            r.push(0);
        }
    }

    /// Add a value, the `i`th of its list for a list.
    fn push(&mut self, field: &FieldDescriptor, v: &Value, i: usize) -> io::Result<()> {
        match (&mut self.values, v) {
            (Values::Int(c), Value::U32(n)) => c.push(i64::from(*n)),
            (Values::Int(c), Value::I32(n)) => c.push(i64::from(*n)),
            (Values::Int(c), Value::I64(n)) => c.push(*n),
            (Values::Float(c), Value::F32(x)) => c.push(*x),
            (Values::Text(c), Value::String(s)) => c.push(ByteArray::from(s.as_str())),
            (Values::Text(c), Value::EnumNumber(n)) => c.push(enum_text(field, *n)),
            (Values::Bool(c), Value::Bool(b)) => c.push(*b),
            _ => return Err(unsupported(field)),
        }
        self.defined.push(1);
        if let Some(r) = &mut self.repeated {
            r.push(i16::from(i != 0));
        }
        Ok(())
    }

    fn text(&mut self, s: &str) {
        if let Values::Text(c) = &mut self.values {
            c.push(ByteArray::from(s));
            self.defined.push(1);
        }
    }
}

fn unsupported(field: &FieldDescriptor) -> io::Error {
    io::Error::other(format!("{}: no column for its type", field.full_name()))
}

/// The fields of a message that are in a `oneof`: an event's kinds.
fn oneof_fields(message: &MessageDescriptor) -> Vec<FieldDescriptor> {
    message
        .oneofs()
        .flat_map(|o| o.fields().collect::<Vec<_>>())
        .collect()
}

/// The part every value of an enum starts with: `UNIT_TYPE_` for `UnitType`.
fn enum_prefix(e: &EnumDescriptor) -> String {
    let mut out = String::new();
    for (i, c) in e.name().chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out.push('_');
    out
}

fn enum_text(field: &FieldDescriptor, number: i32) -> ByteArray {
    let kind = field.kind();
    let Some((e, value)) = kind.as_enum().and_then(|e| Some((e, e.get_value(number)?))) else {
        return ByteArray::from(number.to_string().as_str());
    };
    let prefix = enum_prefix(e);
    ByteArray::from(value.name().strip_prefix(&prefix).unwrap_or(value.name()))
}

/// Where a message's values go: each part of it with the columns it fills.
enum Part {
    /// One value, null where the field can be unset and is.
    Field(FieldDescriptor, usize),
    /// Which field of a `oneof` is set, and its value.
    Oneof(OneofDescriptor, usize, usize),
    /// A message's own parts; all null when it is not set.
    Message(FieldDescriptor, Vec<Part>),
    List(FieldDescriptor, usize),
    /// A list of messages: each of their fields and its column.
    Structs(FieldDescriptor, Vec<(FieldDescriptor, usize)>),
}

/// A table's columns as they are laid out, and their Parquet schema.
#[derive(Default)]
struct Layout {
    columns: Vec<Column>,
    schema: String,
}

impl Layout {
    fn column(&mut self, values: Values, list: bool) -> usize {
        self.columns.push(Column::new(values, list));
        self.columns.len() - 1
    }

    /// The values a field's column holds and its Parquet type.
    fn kind(field: &FieldDescriptor) -> io::Result<(Values, &'static str, &'static str)> {
        Ok(match field.kind() {
            Kind::Uint32 | Kind::Int32 | Kind::Sint32 | Kind::Int64 => {
                (Values::Int(Vec::new()), "INT64", "")
            }
            Kind::Float => (Values::Float(Vec::new()), "FLOAT", ""),
            Kind::Bool => (Values::Bool(Vec::new()), "BOOLEAN", ""),
            Kind::String | Kind::Enum(_) => (Values::Text(Vec::new()), "BYTE_ARRAY", " (STRING)"),
            _ => return Err(unsupported(field)),
        })
    }

    fn line(&mut self, text: std::fmt::Arguments<'_>) {
        // Writing to a string does not fail.
        let _ = writeln!(self.schema, "{text}");
    }

    fn text(&mut self, name: &str) -> usize {
        self.line(format_args!("OPTIONAL BYTE_ARRAY {name} (STRING);"));
        self.column(Values::Text(Vec::new()), false)
    }

    /// The parts of `message`, its columns named under `prefix`. The fields in `skip` are left
    /// out.
    fn message(
        &mut self,
        message: &MessageDescriptor,
        prefix: &str,
        skip: &[&str],
    ) -> io::Result<Vec<Part>> {
        let mut parts = Vec::new();
        for field in message.fields() {
            if skip.contains(&field.name()) {
                continue;
            }
            if let Some(oneof) = field.containing_oneof().filter(|o| !o.is_synthetic()) {
                // Laid out once, at its first field.
                if oneof.fields().next().as_ref() == Some(&field) {
                    let name = format!("{prefix}{}", oneof.name());
                    let which = self.text(&name);
                    let value = self.text(&format!("{name}_value"));
                    parts.push(Part::Oneof(oneof, which, value));
                }
                continue;
            }
            parts.push(self.field(field, prefix)?);
        }
        Ok(parts)
    }

    fn field(&mut self, field: FieldDescriptor, prefix: &str) -> io::Result<Part> {
        let name = format!("{prefix}{}", field.name());
        let repeated = field.cardinality() == Cardinality::Repeated;
        if let Kind::Message(inner) = field.kind() {
            if !repeated {
                let parts = self.message(&inner, &format!("{name}_"), &[])?;
                return Ok(Part::Message(field, parts));
            }
            self.line(format_args!(
                "REQUIRED GROUP {name} (LIST) {{ REPEATED GROUP list {{ REQUIRED GROUP element {{"
            ));
            let mut fields = Vec::new();
            for f in inner.fields() {
                let (values, ty, annotation) = Self::kind(&f)?;
                self.line(format_args!("REQUIRED {ty} {}{annotation};", f.name()));
                let column = self.column(values, true);
                fields.push((f, column));
            }
            self.line(format_args!("}} }} }}"));
            return Ok(Part::Structs(field, fields));
        }
        let (values, ty, annotation) = Self::kind(&field)?;
        if repeated {
            self.line(format_args!(
                "REQUIRED GROUP {name} (LIST) {{ REPEATED GROUP list {{ \
                 REQUIRED {ty} element{annotation}; }} }}"
            ));
            let column = self.column(values, true);
            return Ok(Part::List(field, column));
        }
        self.line(format_args!("OPTIONAL {ty} {name}{annotation};"));
        let column = self.column(values, false);
        Ok(Part::Field(field, column))
    }
}

impl Part {
    /// Add `message`'s value to the columns, or with none a null.
    fn push(&self, columns: &mut [Column], message: Option<&DynamicMessage>) -> io::Result<()> {
        match self {
            Self::Field(field, column) => match message {
                Some(m) if !field.supports_presence() || m.has_field(field) => {
                    columns[*column].push(field, &m.get_field(field), 0)?;
                }
                _ => columns[*column].null(),
            },
            Self::Oneof(oneof, which, value) => {
                let set = message.and_then(|m| {
                    let field = oneof.fields().find(|f| m.has_field(f))?;
                    Some((m, field))
                });
                match set {
                    Some((m, field)) => {
                        columns[*which].text(field.name());
                        columns[*value].push(&field, &m.get_field(&field), 0)?;
                    }
                    None => {
                        columns[*which].null();
                        columns[*value].null();
                    }
                }
            }
            Self::Message(field, parts) => {
                let inner = message
                    .filter(|m| m.has_field(field))
                    .map(|m| m.get_field(field));
                let inner = inner.as_ref().and_then(|v| v.as_message());
                for part in parts {
                    part.push(columns, inner)?;
                }
            }
            Self::List(field, column) => {
                let list = message.map(|m| m.get_field(field));
                let list = list.as_ref().and_then(|v| v.as_list()).unwrap_or_default();
                if list.is_empty() {
                    columns[*column].null();
                }
                for (i, v) in list.iter().enumerate() {
                    columns[*column].push(field, v, i)?;
                }
            }
            Self::Structs(field, fields) => {
                let list = message.map(|m| m.get_field(field));
                let list = list.as_ref().and_then(|v| v.as_list()).unwrap_or_default();
                for (f, column) in fields {
                    if list.is_empty() {
                        columns[*column].null();
                    }
                    for (i, v) in list.iter().filter_map(Value::as_message).enumerate() {
                        columns[*column].push(f, &v.get_field(f), i)?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// One table being written.
struct Table {
    writer: SerializedFileWriter<File>,
    columns: Vec<Column>,
    game: usize,
    /// The event's own parts, its place and frame, before its kind's.
    event: Vec<Part>,
    parts: Vec<Part>,
    rows: usize,
}

impl Table {
    /// The table of `message`, for an event's kind with the `event` it is the kind of.
    fn create(
        path: &Path,
        message: &MessageDescriptor,
        event: Option<&MessageDescriptor>,
    ) -> io::Result<Self> {
        let mut layout = Layout::default();
        layout.line(format_args!("message row {{"));
        let game = layout.text("game");
        let event = match event {
            Some(e) => {
                let kinds = oneof_fields(e);
                let skip: Vec<&str> = kinds.iter().map(FieldDescriptor::name).collect();
                layout.message(e, "", &skip)?
            }
            None => Vec::new(),
        };
        let parts = layout.message(message, "", &[])?;
        layout.line(format_args!("}}"));
        let schema = parse_message_type(&layout.schema).map_err(io::Error::other)?;
        // A field's name can meet a name made from a message and one of its fields.
        let mut names = BTreeSet::new();
        for column in schema.get_fields() {
            if !names.insert(column.name()) {
                let (message, name) = (message.name(), column.name());
                return Err(io::Error::other(format!("{message}: two columns {name}")));
            }
        }
        let version = KeyValue::new(
            "broodling.schema_version".to_string(),
            SCHEMA_VERSION.to_string(),
        );
        let properties = WriterProperties::builder()
            .set_compression(Compression::SNAPPY)
            .set_key_value_metadata(Some(vec![version]))
            .build();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let writer =
            SerializedFileWriter::new(File::create(path)?, Arc::new(schema), Arc::new(properties))
                .map_err(io::Error::other)?;
        Ok(Self {
            writer,
            columns: layout.columns,
            game,
            event,
            parts,
            rows: 0,
        })
    }

    fn push(
        &mut self,
        game: &str,
        event: Option<&DynamicMessage>,
        message: &DynamicMessage,
    ) -> io::Result<()> {
        self.columns[self.game].text(game);
        for part in &self.event {
            part.push(&mut self.columns, event)?;
        }
        for part in &self.parts {
            part.push(&mut self.columns, Some(message))?;
        }
        self.rows += 1;
        if self.rows == ROW_GROUP {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.rows == 0 {
            return Ok(());
        }
        self.rows = 0;
        let mut group = self.writer.next_row_group().map_err(io::Error::other)?;
        for column in &mut self.columns {
            let Some(mut w) = group.next_column().map_err(io::Error::other)? else {
                break;
            };
            let (defined, repeated) = (Some(&column.defined[..]), column.repeated.as_deref());
            match &column.values {
                Values::Int(c) => w.typed::<Int64Type>().write_batch(c, defined, repeated),
                Values::Float(c) => w.typed::<FloatType>().write_batch(c, defined, repeated),
                Values::Text(c) => w.typed::<ByteArrayType>().write_batch(c, defined, repeated),
                Values::Bool(c) => w.typed::<BoolType>().write_batch(c, defined, repeated),
            }
            .map_err(io::Error::other)?;
            w.close().map_err(io::Error::other)?;
            match &mut column.values {
                Values::Int(c) => c.clear(),
                Values::Float(c) => c.clear(),
                Values::Text(c) => c.clear(),
                Values::Bool(c) => c.clear(),
            }
            column.defined.clear();
            if let Some(r) = &mut column.repeated {
                r.clear();
            }
        }
        group.close().map_err(io::Error::other)?;
        Ok(())
    }

    fn finish(mut self) -> io::Result<()> {
        self.flush()?;
        self.writer.close().map_err(io::Error::other)?;
        Ok(())
    }
}

/// A folder of tables being written: `games`, `summaries`, `units`, `build_order`, and one per
/// kind of event under `events/`. Every table the schema has is there, empty or not.
pub struct Dataset {
    /// By the record's field, or for an event by its kind's field.
    records: BTreeMap<String, Table>,
    events: BTreeMap<String, Table>,
}

impl Dataset {
    pub fn create(dir: &Path) -> io::Result<Self> {
        let (mut records, mut events) = (BTreeMap::new(), BTreeMap::new());
        for field in RECORD.fields() {
            let Kind::Message(message) = field.kind() else {
                return Err(unsupported(&field));
            };
            if field.name() != "event" {
                let name = TABLES
                    .iter()
                    .find(|(f, _)| *f == field.name())
                    .map_or(field.name(), |(_, table)| table);
                let path = dir.join(format!("{name}.parquet"));
                let table = Table::create(&path, &message, None)?;
                records.insert(field.name().to_string(), table);
                continue;
            }
            for kind in oneof_fields(&message) {
                let Kind::Message(inner) = kind.kind() else {
                    return Err(unsupported(&kind));
                };
                let path = dir.join("events").join(format!("{}.parquet", kind.name()));
                let table = Table::create(&path, &inner, Some(&message))?;
                events.insert(kind.name().to_string(), table);
            }
        }
        Ok(Self { records, events })
    }

    /// Add a game's records, under the name its rows carry as `game`.
    pub fn add(&mut self, name: &str, game: &Game) -> io::Result<()> {
        for record in &game.records {
            // A kind this schema does not know is left out.
            let Some((field, Value::Message(message))) = kind_of(record) else {
                continue;
            };
            if field.name() != "event" {
                if let Some(table) = self.records.get_mut(field.name()) {
                    table.push(name, None, message)?;
                }
                continue;
            }
            if let Some((kind, Value::Message(inner))) = kind_of(message)
                && let Some(table) = self.events.get_mut(kind.name())
            {
                table.push(name, Some(message), inner)?;
            }
        }
        Ok(())
    }

    /// Write what is buffered and close every table.
    pub fn finish(self) -> io::Result<()> {
        self.records
            .into_values()
            .chain(self.events.into_values())
            .try_for_each(Table::finish)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read_game;
    use broodling_event_schema::{v1 as pb, write_record};
    use parquet::file::reader::{FileReader, SerializedFileReader};

    /// A game of a Zergling's death, a refusal, a vision change and a summary.
    fn game() -> Game {
        use pb::{event, record, refused};
        let unit = |id, t: pb::UnitType, player| pb::Unit {
            id,
            r#type: t.into(),
            player,
            x: -3,
            y: 40,
            parent: None,
        };
        let event = |seq, kind| {
            record::Kind::Event(pb::Event {
                seq,
                frame: 100 + seq,
                kind: Some(kind),
            })
        };
        let ling = Some(unit(1, pb::UnitType::ZergZergling, 1));
        let records = [
            record::Kind::Header(pb::Header {
                schema_version: SCHEMA_VERSION.to_string(),
                map: "Longinus".to_string(),
                ..pb::Header::default()
            }),
            event(
                0,
                event::Kind::UnitDied(pb::UnitDied {
                    unit: ling,
                    cause: pb::DeathCause::Killed.into(),
                    killer: None,
                    credited_player: Some(0),
                }),
            ),
            event(
                1,
                event::Kind::Refused(pb::Refused {
                    unit: ling,
                    action: Some(refused::Action::Order(pb::OrderType::Move.into())),
                    at: Some(pb::Point { x: 7, y: 8 }),
                    phase: pb::RefusalPhase::Command.into(),
                    // A reason of a later version.
                    reason: 999,
                    ..pb::Refused::default()
                }),
            ),
            event(
                2,
                event::Kind::VisionChanged(pb::VisionChanged {
                    unit: ling,
                    seen_by: vec![0, 3],
                }),
            ),
            event(
                3,
                event::Kind::VisionChanged(pb::VisionChanged {
                    unit: ling,
                    seen_by: Vec::new(),
                }),
            ),
            record::Kind::Summary(pb::PlayerSummary {
                supply_used: 8.5,
                units: vec![
                    pb::UnitCount {
                        r#type: pb::UnitType::ZergDrone.into(),
                        completed: 8,
                        in_production: 0,
                    },
                    pb::UnitCount {
                        r#type: pb::UnitType::ZergZergling.into(),
                        completed: 0,
                        in_production: 2,
                    },
                ],
                ..pb::PlayerSummary::default()
            }),
        ];
        let (mut bytes, mut buffer) = (Vec::new(), Vec::new());
        for kind in records {
            let record = pb::Record { kind: Some(kind) };
            write_record(&mut bytes, &record, &mut buffer).expect("written");
        }
        read_game(&bytes[..]).expect("read")
    }

    /// A folder of tables with the game in it twice.
    fn tables(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("broodling-{test}-{}", std::process::id()));
        let mut dataset = Dataset::create(&dir).expect("created");
        dataset.add("one", &game()).expect("added");
        dataset.add("two", &game()).expect("added");
        dataset.finish().expect("finished");
        dir
    }

    fn rows(path: &Path) -> Vec<String> {
        let file = File::open(path).expect("open");
        let reader = SerializedFileReader::new(file).expect("parquet");
        let version = reader.metadata().file_metadata().key_value_metadata();
        let version = version
            .and_then(|kv| kv.first().cloned())
            .expect("a version");
        assert_eq!(version.value.as_deref(), Some(SCHEMA_VERSION));
        reader
            .get_row_iter(None)
            .expect("rows")
            .map(|r| r.expect("a row").to_string())
            .collect()
    }

    #[test]
    fn rows_hold_every_field_by_the_column_rule() {
        let dir = tables("columns");
        let died = rows(&dir.join("events/unit_died.parquet"));
        assert_eq!(
            died[1],
            "{game: \"two\", seq: 0, frame: 100, unit_id: 1, unit_type: \"ZERG_ZERGLING\", \
             unit_player: 1, unit_x: -3, unit_y: 40, unit_parent: null, cause: \"KILLED\", \
             killer_id: null, killer_type: null, killer_player: null, killer_x: null, \
             killer_y: null, killer_parent: null, credited_player: 0}"
        );
        let refused = rows(&dir.join("events/refused.parquet"));
        assert!(
            refused[0].contains("action: \"order\", action_value: \"MOVE\", target_id: null")
                && refused[0].ends_with("at_x: 7, at_y: 8, phase: \"COMMAND\", reason: \"999\"}"),
            "{}",
            refused[0]
        );
        std::fs::remove_dir_all(dir).expect("removed");
    }

    #[test]
    fn lists_keep_to_their_rows() {
        let dir = tables("lists");
        let vision = rows(&dir.join("events/vision_changed.parquet"));
        let lists: Vec<&str> = vision
            .iter()
            .filter_map(|r| r.split("seen_by: ").nth(1))
            .collect();
        assert_eq!(lists, ["[0, 3]}", "[]}", "[0, 3]}", "[]}"]);
        let summaries = rows(&dir.join("summaries.parquet"));
        assert!(
            summaries[1].contains(
                "units: [{type: \"ZERG_DRONE\", completed: 8, in_production: 0}, \
                 {type: \"ZERG_ZERGLING\", completed: 0, in_production: 2}], upgrades: []"
            ),
            "{}",
            summaries[1]
        );
        std::fs::remove_dir_all(dir).expect("removed");
    }

    #[test]
    fn a_table_nothing_went_into_is_there_with_its_columns() {
        let dir = tables("empty");
        let file = File::open(dir.join("events/spell_hit.parquet")).expect("open");
        let reader = SerializedFileReader::new(file).expect("parquet");
        let metadata = reader.metadata().file_metadata();
        assert_eq!(metadata.num_rows(), 0);
        let last = metadata
            .schema_descr()
            .columns()
            .last()
            .expect("columns")
            .name();
        assert_eq!(last, "spell");
        std::fs::remove_dir_all(dir).expect("removed");
    }
}
