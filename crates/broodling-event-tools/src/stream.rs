//! Reading a game's records as messages that carry their own description.

use broodling_event_schema::{FILE_DESCRIPTOR_SET, Frames, SCHEMA_VERSION};
use prost_reflect::{DescriptorPool, DynamicMessage, MessageDescriptor, ReflectMessage, Value};
use std::io::{self, BufRead};
use std::sync::LazyLock;

/// The schema's `Record`, described.
pub(crate) static RECORD: LazyLock<MessageDescriptor> = LazyLock::new(|| {
    DescriptorPool::decode(FILE_DESCRIPTOR_SET)
        .ok()
        .and_then(|pool| pool.get_message_by_name("broodling.events.v1.Record"))
        .expect("the schema's own description has its Record")
});

/// One game's stream, read whole.
pub struct Game {
    pub(crate) records: Vec<DynamicMessage>,
    /// The version of the schema it was written with, where that is a later minor version than
    /// this tool knows: what it gained since is left out.
    pub newer: Option<String>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn parse_version(text: &str) -> Option<(u32, u32)> {
    let (major, minor) = text.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// The value a message has set in its one `oneof`.
pub(crate) fn kind_of(
    message: &DynamicMessage,
) -> Option<(prost_reflect::FieldDescriptor, &Value)> {
    let oneof = message.descriptor().oneofs().next()?;
    oneof
        .fields()
        .find(|f| message.has_field(f))
        .and_then(|f| match message.get_field(&f) {
            std::borrow::Cow::Borrowed(v) => Some((f, v)),
            std::borrow::Cow::Owned(_) => None,
        })
}

/// Read a game's stream to its end. It must start with a header of a version this tool reads.
pub fn read_game(input: impl BufRead) -> io::Result<Game> {
    let mut frames = Frames::new(input);
    let mut records = Vec::new();
    while let Some(bytes) = frames.next_frame()? {
        let record = DynamicMessage::decode(RECORD.clone(), bytes)
            .map_err(|e| invalid(format!("record {}: {e}", records.len())))?;
        records.push(record);
    }
    let version = records
        .first()
        .and_then(kind_of)
        .filter(|(field, _)| field.name() == "header")
        .and_then(|(_, header)| header.as_message())
        .and_then(|h| h.get_field_by_name("schema_version"))
        .and_then(|v| v.as_str().map(str::to_string))
        .ok_or_else(|| invalid("no header: not a stream of game events"))?;
    let (Some(theirs), Some(ours)) = (parse_version(&version), parse_version(SCHEMA_VERSION))
    else {
        return Err(invalid(format!("{version} is no schema version")));
    };
    if theirs.0 != ours.0 {
        return Err(invalid(format!(
            "written with schema {version}; this tool reads {SCHEMA_VERSION}"
        )));
    }
    Ok(Game {
        records,
        newer: (theirs > ours).then_some(version),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use broodling_event_schema::{v1 as pb, write_record};

    fn stream(version: &str) -> Vec<u8> {
        let record = pb::Record {
            kind: Some(pb::record::Kind::Header(pb::Header {
                schema_version: version.to_string(),
                ..pb::Header::default()
            })),
        };
        let mut out = Vec::new();
        write_record(&mut out, &record, &mut Vec::new()).expect("written");
        out
    }

    #[test]
    fn a_later_minor_version_is_read_and_another_major_one_is_not() {
        let (major, minor) = parse_version(SCHEMA_VERSION).expect("a version");
        let read = |v: String| read_game(&stream(&v)[..]);
        let game = read(SCHEMA_VERSION.to_string()).expect("read");
        assert_eq!((game.records.len(), game.newer), (1, None));
        let later = format!("{major}.{}", minor + 1);
        assert_eq!(read(later.clone()).expect("read").newer, Some(later));
        assert!(read(format!("{}.0", major + 1)).is_err());
        assert!(read_game(&b""[..]).is_err(), "nothing is no stream");
    }
}
