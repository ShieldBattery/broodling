# The event schema

What `broodling events` writes: a game's events, snapshots and build order (`docs/events.md`).

- `broodling/events/v1/events.proto`: every record, with what each field means.
- `broodling/events/v1/types.proto`: the game's unit, weapon, tech, upgrade and order types, by
  the game's own ids.
- `VERSION`: the schema's version, "major.minor".
- `released/`: the schema as each version was released.

## Reading a stream

A `.events.pb` file is one game: `Record` messages, each after its length as a varint, the
`Header` first. Any protobuf library reads it, with the types it makes from the two files here.

**Rust:** `crates/broodling-event-schema` has the types and a reader, and needs nothing of the
engine.

```rust
for record in broodling_event_schema::Reader::new(input) {
    if let Some(v1::record::Kind::Event(event)) = record?.kind { /* ... */ }
}
```

**TypeScript**, with `ts-proto` and its `oneof=unions-value` option, so that an event's `$case`
narrows it to its own fields:

```ts
const reader = new BinaryReader(bytes) // from @bufbuild/protobuf/wire
while (reader.pos < reader.len) {
  const { kind } = Record.decode(reader, reader.uint32())
  if (kind?.$case === 'event' && kind.value.kind?.$case === 'refused') {
    const { unit, action, reason } = kind.value.kind.value
  }
}
```

**For analysis**, `crates/broodling-event-tools` turns any number of streams into one set of
Parquet tables, and one into JSON lines.

## Versions

Within a major version the schema only gains: messages, fields, kinds of event and enum values.
Each gain is a new minor version. Anything else takes a new major version, a new package
(`broodling.events.v2`) beside the old one: removing something, changing its type, number or
meaning, and renaming it, since JSON, Parquet and generated code are read by name.

So a reader of version 1 reads every 1.x stream, if it skips records and events it does not know
(their `kind` is not set) and takes an enum value it does not know as just that.

The header carries the schema's version and, apart from it, the engine's: the same replay can give
other values once the engine is more exact, with the schema as it was.

## Changing it

1. Edit the `.proto` files, and raise `VERSION` if this is the first change since its release.
2. `cargo xtask gen-event-schema` makes the Rust types again.
3. Once the change is final, `cargo xtask release-event-schema` records the version in `released/`.

`cargo test -p xtask` fails if the generated types are stale, or if the schema breaks or differs
from the last released one without the version saying so. Until a version is in `released/`,
everything in it can still change.

The enums in `types.proto` start at a real type (0 is a Marine), where style checkers want an
"unspecified": the numbers are the game's ids, and a field that can be without a type is
`optional`.
