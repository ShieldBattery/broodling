//! JSON lines: each record in protobuf's own JSON form, with the schema's field names, so any
//! protobuf library reads a line back as the message it was.

use crate::stream::Game;
use prost_reflect::SerializeOptions;
use std::io::{self, Write};

/// Write a game's records, one a line. Fields that always have a value are written even when
/// it is 0 or empty, so a line leaves out only what there was none of.
pub fn write_json(out: &mut impl Write, game: &Game) -> io::Result<()> {
    let options = SerializeOptions::new()
        .use_proto_field_name(true)
        .skip_default_fields(false);
    for record in &game.records {
        let mut line = serde_json::Serializer::new(&mut *out);
        record
            .serialize_with_options(&mut line, &options)
            .map_err(io::Error::from)?;
        out.write_all(b"\n")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read_game;
    use broodling_event_schema::{SCHEMA_VERSION, v1 as pb, write_record};

    #[test]
    fn a_line_leaves_out_only_what_there_was_none_of() {
        let header = pb::record::Kind::Header(pb::Header {
            schema_version: SCHEMA_VERSION.to_string(),
            ..pb::Header::default()
        });
        // A Marine of player 0 at (0, 5): type, owner and x are all 0.
        let marine = pb::Unit {
            id: 7,
            y: 5,
            ..pb::Unit::default()
        };
        let event = pb::record::Kind::Event(pb::Event {
            seq: 0,
            frame: 12,
            kind: Some(pb::event::Kind::UnitCreated(pb::UnitCreated {
                unit: Some(marine),
                source: None,
                tag: 1,
            })),
        });
        let (mut bytes, mut buffer) = (Vec::new(), Vec::new());
        for kind in [header, event] {
            let record = pb::Record { kind: Some(kind) };
            write_record(&mut bytes, &record, &mut buffer).expect("written");
        }
        let mut out = Vec::new();
        write_json(&mut out, &read_game(&bytes[..]).expect("read")).expect("written");
        let text = String::from_utf8(out).expect("text");
        assert_eq!(
            text.lines().nth(1),
            Some(
                "{\"event\":{\"seq\":0,\"frame\":12,\"unit_created\":{\"unit\":{\"id\":7,\
                 \"type\":\"UNIT_TYPE_TERRAN_MARINE\",\"player\":0,\"x\":0,\"y\":5},\"tag\":1}}}"
            )
        );
    }
}
