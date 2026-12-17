//! Rows and the three ways of writing them. A row is named, typed values in a fixed order; every
//! row of one table has the same names and types, so the first row fixes the CSV header and the
//! Parquet schema.

use parquet::basic::Compression;
use parquet::data_type::{BoolType, ByteArray, ByteArrayType, DoubleType, Int64Type};
use parquet::file::properties::WriterProperties;
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::parser::parse_message_type;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::Arc;

/// One typed value, possibly missing.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(Option<i64>),
    Float(Option<f64>),
    Text(Option<String>),
    Bool(Option<bool>),
    /// A list of integers: an array in JSON, `;`-separated text in CSV and Parquet.
    Ints(Vec<i64>),
    /// A list of names: an array in JSON, `;`-separated text in CSV and Parquet.
    Texts(Vec<String>),
    /// Counts by name: an object in JSON, `name=count` pairs separated by `;` in CSV and
    /// Parquet.
    Counts(Vec<(String, i64)>),
}

impl Value {
    pub fn int(v: impl Into<i64>) -> Self {
        Self::Int(Some(v.into()))
    }

    pub fn text(v: impl Into<String>) -> Self {
        Self::Text(Some(v.into()))
    }

    fn is_missing(&self) -> bool {
        matches!(
            self,
            Self::Int(None) | Self::Float(None) | Self::Text(None) | Self::Bool(None)
        )
    }
}

pub type Row = Vec<(&'static str, Value)>;

/// The file formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    JsonLines,
    Csv,
    Parquet,
}

impl Format {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::JsonLines => "jsonl",
            Self::Csv => "csv",
            Self::Parquet => "parquet",
        }
    }
}

/// A table being written.
pub(crate) enum Table {
    Json(BufWriter<File>),
    Csv(BufWriter<File>, bool),
    Parquet(Box<ParquetTable>),
}

impl Table {
    pub(crate) fn create(path: &Path, format: Format) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = File::create(path)?;
        Ok(match format {
            Format::JsonLines => Self::Json(BufWriter::new(file)),
            Format::Csv => Self::Csv(BufWriter::new(file), false),
            Format::Parquet => Self::Parquet(Box::new(ParquetTable::new(file))),
        })
    }

    pub(crate) fn push(&mut self, row: &Row) -> io::Result<()> {
        match self {
            Self::Json(out) => write_json(out, row),
            Self::Csv(out, header) => {
                if !*header {
                    *header = true;
                    let names: Vec<&str> = row.iter().map(|(n, _)| *n).collect();
                    writeln!(out, "{}", names.join(","))?;
                }
                write_csv(out, row)
            }
            Self::Parquet(t) => t.push(row),
        }
    }

    pub(crate) fn finish(self) -> io::Result<()> {
        match self {
            Self::Json(mut out) | Self::Csv(mut out, _) => out.flush(),
            Self::Parquet(t) => t.finish(),
        }
    }
}

fn write_json(out: &mut impl Write, row: &Row) -> io::Result<()> {
    out.write_all(b"{")?;
    let mut first = true;
    for (name, v) in row {
        if v.is_missing() {
            continue;
        }
        if !first {
            out.write_all(b",")?;
        }
        first = false;
        write!(out, "\"{name}\":")?;
        match v {
            Value::Int(Some(i)) => write!(out, "{i}")?,
            Value::Float(Some(f)) => write!(out, "{}", Float(*f))?,
            Value::Text(Some(s)) => json_string(out, s)?,
            Value::Bool(Some(b)) => write!(out, "{b}")?,
            Value::Ints(list) => {
                out.write_all(b"[")?;
                for (i, n) in list.iter().enumerate() {
                    if i > 0 {
                        out.write_all(b",")?;
                    }
                    write!(out, "{n}")?;
                }
                out.write_all(b"]")?;
            }
            Value::Texts(list) => {
                out.write_all(b"[")?;
                for (i, s) in list.iter().enumerate() {
                    if i > 0 {
                        out.write_all(b",")?;
                    }
                    json_string(out, s)?;
                }
                out.write_all(b"]")?;
            }
            Value::Counts(list) => {
                out.write_all(b"{")?;
                for (i, (k, n)) in list.iter().enumerate() {
                    if i > 0 {
                        out.write_all(b",")?;
                    }
                    json_string(out, k)?;
                    write!(out, ":{n}")?;
                }
                out.write_all(b"}")?;
            }
            _ => {}
        }
    }
    out.write_all(b"}\n")
}

fn json_string(out: &mut impl Write, s: &str) -> io::Result<()> {
    out.write_all(b"\"")?;
    for c in s.chars() {
        match c {
            '"' => out.write_all(b"\\\"")?,
            '\\' => out.write_all(b"\\\\")?,
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32)?,
            c => write!(out, "{c}")?,
        }
    }
    out.write_all(b"\"")
}

/// A float as short as it reads back: no trailing `.0`, at most four decimals.
struct Float(f64);

impl core::fmt::Display for Float {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let rounded = (self.0 * 10_000.0).round() / 10_000.0;
        write!(f, "{rounded}")
    }
}

fn write_csv(out: &mut impl Write, row: &Row) -> io::Result<()> {
    for (i, (_, v)) in row.iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        match v {
            Value::Int(Some(n)) => write!(out, "{n}")?,
            Value::Float(Some(x)) => write!(out, "{}", Float(*x))?,
            Value::Text(Some(s)) => csv_field(out, s)?,
            Value::Bool(Some(b)) => write!(out, "{b}")?,
            Value::Ints(list) => csv_field(out, &ints_text(list))?,
            Value::Texts(_) | Value::Counts(_) => csv_field(out, &list_text(v))?,
            _ => {}
        }
    }
    out.write_all(b"\n")
}

fn csv_field(out: &mut impl Write, s: &str) -> io::Result<()> {
    if s.contains([',', '"', '\n', '\r']) {
        write!(out, "\"{}\"", s.replace('"', "\"\""))
    } else {
        out.write_all(s.as_bytes())
    }
}

fn ints_text(list: &[i64]) -> String {
    let parts: Vec<String> = list.iter().map(i64::to_string).collect();
    parts.join(";")
}

/// A list value as `;`-separated text.
fn list_text(v: &Value) -> String {
    match v {
        Value::Ints(list) => ints_text(list),
        Value::Texts(list) => list.join(";"),
        Value::Counts(list) => {
            let parts: Vec<String> = list.iter().map(|(k, n)| format!("{k}={n}")).collect();
            parts.join(";")
        }
        _ => String::new(),
    }
}

/// The rows a Parquet row group holds before it is written.
const ROW_GROUP: usize = 65_536;

/// One column's buffered values and which rows have one.
enum Column {
    Int(Vec<i64>),
    Float(Vec<f64>),
    Text(Vec<ByteArray>),
    Bool(Vec<bool>),
}

pub(crate) struct ParquetTable {
    file: Option<File>,
    writer: Option<SerializedFileWriter<File>>,
    columns: Vec<(Column, Vec<i16>)>,
    rows: usize,
}

impl ParquetTable {
    fn new(file: File) -> Self {
        Self {
            file: Some(file),
            writer: None,
            columns: Vec::new(),
            rows: 0,
        }
    }

    /// The schema from the first row, and the writer.
    fn start(&mut self, row: &Row) -> io::Result<()> {
        let mut message = String::from("message row {\n");
        for (name, v) in row {
            let (ty, annotation) = match v {
                Value::Int(_) => ("INT64", ""),
                Value::Float(_) => ("DOUBLE", ""),
                Value::Text(_) | Value::Ints(_) | Value::Texts(_) | Value::Counts(_) => {
                    ("BYTE_ARRAY", " (UTF8)")
                }
                Value::Bool(_) => ("BOOLEAN", ""),
            };
            message.push_str(&format!("  OPTIONAL {ty} {name}{annotation};\n"));
            let column = match v {
                Value::Int(_) => Column::Int(Vec::new()),
                Value::Float(_) => Column::Float(Vec::new()),
                Value::Text(_) | Value::Ints(_) | Value::Texts(_) | Value::Counts(_) => {
                    Column::Text(Vec::new())
                }
                Value::Bool(_) => Column::Bool(Vec::new()),
            };
            self.columns.push((column, Vec::new()));
        }
        message.push('}');
        let schema = Arc::new(parse_message_type(&message).map_err(io::Error::other)?);
        let props = Arc::new(
            WriterProperties::builder()
                .set_compression(Compression::SNAPPY)
                .build(),
        );
        let file = self
            .file
            .take()
            .ok_or_else(|| io::Error::other("no file"))?;
        let writer = SerializedFileWriter::new(file, schema, props).map_err(io::Error::other)?;
        self.writer = Some(writer);
        Ok(())
    }

    fn push(&mut self, row: &Row) -> io::Result<()> {
        if self.writer.is_none() {
            self.start(row)?;
        }
        for ((column, levels), (_, v)) in self.columns.iter_mut().zip(row) {
            let present = !v.is_missing();
            levels.push(i16::from(present));
            match (column, v) {
                (Column::Int(c), Value::Int(Some(n))) => c.push(*n),
                (Column::Float(c), Value::Float(Some(x))) => c.push(*x),
                (Column::Text(c), Value::Text(Some(s))) => c.push(ByteArray::from(s.as_str())),
                (Column::Text(c), Value::Ints(_) | Value::Texts(_) | Value::Counts(_)) => {
                    c.push(ByteArray::from(list_text(v).as_str()));
                }
                (Column::Bool(c), Value::Bool(Some(b))) => c.push(*b),
                _ => {}
            }
        }
        self.rows += 1;
        if self.rows >= ROW_GROUP {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        let Some(writer) = self.writer.as_mut() else {
            return Ok(());
        };
        if self.rows == 0 {
            return Ok(());
        }
        let mut group = writer.next_row_group().map_err(io::Error::other)?;
        for (column, levels) in &mut self.columns {
            let Some(mut w) = group.next_column().map_err(io::Error::other)? else {
                break;
            };
            let defs = Some(levels.as_slice());
            let written = match column {
                Column::Int(c) => w.typed::<Int64Type>().write_batch(c, defs, None),
                Column::Float(c) => w.typed::<DoubleType>().write_batch(c, defs, None),
                Column::Text(c) => w.typed::<ByteArrayType>().write_batch(c, defs, None),
                Column::Bool(c) => w.typed::<BoolType>().write_batch(c, defs, None),
            };
            written.map_err(io::Error::other)?;
            w.close().map_err(io::Error::other)?;
            match column {
                Column::Int(c) => c.clear(),
                Column::Float(c) => c.clear(),
                Column::Text(c) => c.clear(),
                Column::Bool(c) => c.clear(),
            }
            levels.clear();
        }
        group.close().map_err(io::Error::other)?;
        self.rows = 0;
        Ok(())
    }

    fn finish(mut self) -> io::Result<()> {
        self.flush()?;
        if let Some(writer) = self.writer.take() {
            writer.close().map_err(io::Error::other)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parquet::file::reader::{FileReader, SerializedFileReader};

    fn rows() -> Vec<Row> {
        vec![
            vec![
                ("n", Value::int(1)),
                ("x", Value::Float(Some(79.5))),
                ("name", Value::text("Zerg \"Drone\", the first")),
                ("on", Value::Bool(Some(true))),
                ("units", Value::Ints(vec![3, 4])),
                ("counts", Value::Counts(vec![("Zerg Drone".into(), 9)])),
            ],
            vec![
                ("n", Value::Int(None)),
                ("x", Value::Float(Some(80.0))),
                ("name", Value::Text(None)),
                ("on", Value::Bool(None)),
                ("units", Value::Ints(Vec::new())),
                ("counts", Value::Counts(Vec::new())),
            ],
        ]
    }

    fn write(format: Format) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "broodling-events-{}-{}",
            std::process::id(),
            format.extension()
        ));
        let path = dir.join(format!("t.{}", format.extension()));
        let mut t = Table::create(&path, format).expect("created");
        for r in rows() {
            t.push(&r).expect("pushed");
        }
        t.finish().expect("finished");
        path
    }

    #[test]
    fn json_lines_leave_out_missing_values() {
        let text = std::fs::read_to_string(write(Format::JsonLines)).expect("read");
        assert_eq!(
            text,
            "{\"n\":1,\"x\":79.5,\"name\":\"Zerg \\\"Drone\\\", the first\",\"on\":true,\
             \"units\":[3,4],\"counts\":{\"Zerg Drone\":9}}\n\
             {\"x\":80,\"units\":[],\"counts\":{}}\n"
        );
    }

    #[test]
    fn csv_has_a_header_and_quotes_what_needs_it() {
        let text = std::fs::read_to_string(write(Format::Csv)).expect("read");
        assert_eq!(
            text,
            "n,x,name,on,units,counts\n\
             1,79.5,\"Zerg \"\"Drone\"\", the first\",true,3;4,Zerg Drone=9\n\
             ,80,,,,\n"
        );
    }

    #[test]
    fn parquet_reads_back() {
        let file = File::open(write(Format::Parquet)).expect("open");
        let reader = SerializedFileReader::new(file).expect("parquet");
        assert_eq!(reader.metadata().file_metadata().num_rows(), 2);
        let rows: Vec<String> = reader
            .get_row_iter(None)
            .expect("rows")
            .map(|r| r.expect("row").to_string())
            .collect();
        assert_eq!(
            rows,
            [
                "{n: 1, x: 79.5, name: \"Zerg \"Drone\", the first\", on: true, units: \"3;4\", \
                 counts: \"Zerg Drone=9\"}",
                "{n: null, x: 80.0, name: null, on: null, units: \"\", counts: \"\"}",
            ]
        );
    }
}
