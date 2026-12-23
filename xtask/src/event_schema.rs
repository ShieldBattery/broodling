//! The event schema (`proto/`): the Rust types made from it, and the check that a released
//! version keeps working for its readers.
//!
//! `proto/VERSION` is the schema's version, "major.minor". `proto/released/<version>.binpb` is
//! the schema as each version was released. Against the last one of the same major version a
//! schema may only add, and adding takes a new minor version.

use prost::Message;
use prost_types::{DescriptorProto, EnumDescriptorProto, FieldDescriptorProto, FileDescriptorSet};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The schema's files, as they import each other.
const FILES: [&str; 2] = [
    "broodling/events/v1/types.proto",
    "broodling/events/v1/events.proto",
];
const PACKAGE: &str = "broodling.events.v1";
const GENERATED: &str = "crates/broodling-event-schema/src/generated";
const RELEASED: &str = "proto/released";

/// The schema compiled, with its comments.
fn compile(root: &Path) -> Result<FileDescriptorSet, String> {
    protox::compile(FILES, [root.join("proto")]).map_err(|e| format!("{e:?}"))
}

/// The schema without its comments, which are not part of what it describes.
fn bare(mut set: FileDescriptorSet) -> FileDescriptorSet {
    for file in &mut set.file {
        file.source_code_info = None;
    }
    set
}

/// The generated files, by name.
fn generated(root: &Path) -> Result<[(&'static str, Vec<u8>); 2], String> {
    let set = compile(root)?;
    let modules = set
        .file
        .iter()
        .map(|f| {
            (
                prost_build::Module::from_protobuf_package_name(f.package()),
                f.clone(),
            )
        })
        .collect();
    let files = prost_build::Config::new()
        .generate(modules)
        .map_err(|e| e.to_string())?;
    let types = files
        .into_values()
        .next()
        .ok_or("the schema makes no types")?;
    Ok([
        ("v1.rs", types.into_bytes()),
        ("descriptor.binpb", bare(set).encode_to_vec()),
    ])
}

pub fn generate(root: &Path) -> Result<(), String> {
    for (name, bytes) in generated(root)? {
        let path = root.join(GENERATED).join(name);
        fs::write(&path, bytes).map_err(|e| format!("writing {}: {e}", path.display()))?;
    }
    Ok(())
}

/// A schema as it was released.
struct Release {
    major: u32,
    minor: u32,
    schema: FileDescriptorSet,
}

/// A version, "major.minor".
fn parse_version(text: &str) -> Option<(u32, u32)> {
    let (major, minor) = text.trim().split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

fn version(root: &Path) -> Result<(u32, u32), String> {
    let path = root.join("proto/VERSION");
    let text = fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    parse_version(&text).ok_or_else(|| format!("{}: not a version: {text}", path.display()))
}

/// The last release of `major`, if there is one.
fn last_release(root: &Path, major: u32) -> Result<Option<Release>, String> {
    let Ok(dir) = fs::read_dir(root.join(RELEASED)) else {
        // Nothing is released yet.
        return Ok(None);
    };
    let last = dir
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let version = parse_version(path.file_stem()?.to_str()?)?;
            (version.0 == major).then_some((version, path))
        })
        .max();
    let Some(((major, minor), path)) = last else {
        return Ok(None);
    };
    let bytes = fs::read(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let schema = FileDescriptorSet::decode(&bytes[..]).map_err(|e| e.to_string())?;
    Ok(Some(Release {
        major,
        minor,
        schema,
    }))
}

/// What keeps the schema from being the version it says it is: nothing if it is empty.
fn problems(root: &Path) -> Result<Vec<String>, String> {
    let (major, minor) = version(root)?;
    let now = bare(compile(root)?);
    let mut found = Vec::new();
    if !PACKAGE.ends_with(&format!(".v{major}")) {
        found.push(format!("version {major}.{minor} of the package {PACKAGE}"));
    }
    if let Some(last) = last_release(root, major)? {
        found.extend(breaking(&last.schema, &now));
        if last.schema != now && minor <= last.minor {
            found.push(format!(
                "the schema differs from the released {}.{}: raise proto/VERSION",
                last.major, last.minor
            ));
        }
    }
    Ok(found)
}

/// Record the schema as released in its version.
pub fn release(root: &Path) -> Result<(), String> {
    let found = problems(root)?;
    if !found.is_empty() {
        return Err(found.join("\n"));
    }
    generate(root)?;
    let (major, minor) = version(root)?;
    let path = root.join(format!("{RELEASED}/{major}.{minor}.binpb"));
    let bytes = bare(compile(root)?).encode_to_vec();
    fs::create_dir_all(root.join(RELEASED))
        .and_then(|()| fs::write(&path, bytes))
        .map_err(|e| format!("writing {}: {e}", path.display()))
}

/// Every message of a schema by its full name.
fn messages(set: &FileDescriptorSet) -> BTreeMap<String, &DescriptorProto> {
    fn add<'a>(
        out: &mut BTreeMap<String, &'a DescriptorProto>,
        scope: &str,
        list: &'a [DescriptorProto],
    ) {
        for m in list {
            let name = format!("{scope}.{}", m.name());
            add(out, &name, &m.nested_type);
            out.insert(name, m);
        }
    }
    let mut out = BTreeMap::new();
    for file in &set.file {
        add(&mut out, file.package(), &file.message_type);
    }
    out
}

/// Every top-level enum of a schema by its full name; the schema nests none.
fn enums(set: &FileDescriptorSet) -> BTreeMap<String, &EnumDescriptorProto> {
    set.file
        .iter()
        .flat_map(|f| {
            f.enum_type
                .iter()
                .map(|e| (format!("{}.{}", f.package(), e.name()), e))
        })
        .collect()
}

/// What in `now` breaks a reader of `then`. Names count as much as numbers: JSON, Parquet and
/// generated code are read by them.
fn breaking(then: &FileDescriptorSet, now: &FileDescriptorSet) -> Vec<String> {
    let mut found = Vec::new();
    let current = messages(now);
    for (name, old) in messages(then) {
        let Some(new) = current.get(&name) else {
            found.push(format!("{name} is gone"));
            continue;
        };
        for field in &old.field {
            let at = format!("{name}.{}", field.name());
            match new.field.iter().find(|f| f.number() == field.number()) {
                None => found.push(format!("{at} is gone")),
                Some(f) if shape(old, field) != shape(new, f) => {
                    found.push(format!("{at} changed its name, type or oneof"));
                }
                Some(_) => {}
            }
        }
    }
    let current = enums(now);
    for (name, old) in enums(then) {
        let Some(new) = current.get(&name) else {
            found.push(format!("{name} is gone"));
            continue;
        };
        for value in &old.value {
            let kept = new
                .value
                .iter()
                .any(|v| (v.number(), v.name()) == (value.number(), value.name()));
            if !kept {
                found.push(format!("{} is gone or renamed", value.name()));
            }
        }
    }
    found
}

/// Everything about a field its readers depend on, its number aside.
fn shape<'a>(
    message: &'a DescriptorProto,
    f: &'a FieldDescriptorProto,
) -> (&'a str, Option<i32>, Option<i32>, &'a str, bool, &'a str) {
    let oneof = f
        .oneof_index
        .and_then(|i| message.oneof_decl.get(i as usize))
        .map_or("", |o| o.name());
    (
        f.name(),
        f.r#type,
        f.label,
        f.type_name(),
        f.proto3_optional(),
        oneof,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_root;

    #[test]
    fn the_generated_types_are_up_to_date() {
        for (name, bytes) in generated(&workspace_root()).expect("compiles") {
            let path = workspace_root().join(GENERATED).join(name);
            let checked_in = fs::read(&path).expect("checked in");
            assert!(
                checked_in == bytes,
                "{name} is stale: run `cargo xtask gen-event-schema`"
            );
        }
    }

    #[test]
    fn the_schema_keeps_to_its_version() {
        let found = problems(&workspace_root()).expect("read");
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    /// The schema with one change.
    fn changed(change: impl Fn(&mut FileDescriptorSet)) -> Vec<String> {
        let then = bare(compile(&workspace_root()).expect("compiles"));
        let mut now = then.clone();
        change(&mut now);
        breaking(&then, &now)
    }

    fn message<'a>(set: &'a mut FileDescriptorSet, name: &str) -> &'a mut DescriptorProto {
        set.file
            .iter_mut()
            .flat_map(|f| &mut f.message_type)
            .find(|m| m.name() == name)
            .expect("a message")
    }

    #[test]
    fn adding_breaks_no_one() {
        let found = changed(|set| {
            let unit = message(set, "Unit");
            let mut field = unit.field[0].clone();
            field.name = Some("rank".into());
            field.number = Some(99);
            unit.field.push(field);
            let value = set.file[0].enum_type[0].value[0].clone();
            set.file[0].enum_type[0]
                .value
                .push(prost_types::EnumValueDescriptorProto {
                    name: Some("UNIT_TYPE_NEW".into()),
                    number: Some(900),
                    ..value
                });
        });
        assert_eq!(found, Vec::<String>::new());
    }

    #[test]
    fn removing_renaming_and_retyping_are_found() {
        let name = |s: &str| format!("{PACKAGE}.{s}");
        let found = changed(|set| {
            message(set, "Unit").field.remove(4);
            message(set, "Point").field[0].name = Some("left".into());
            let damage = message(set, "Damage");
            if let Some(hp) = damage.field.iter_mut().find(|f| f.name() == "hp") {
                hp.r#type = Some(1);
            }
            set.file[0].enum_type[0].value[0].name = Some("UNIT_TYPE_MARINE".into());
        });
        assert_eq!(
            found,
            [
                format!("{} changed its name, type or oneof", name("Damage.hp")),
                format!("{} changed its name, type or oneof", name("Point.x")),
                format!("{} is gone", name("Unit.y")),
                "UNIT_TYPE_TERRAN_MARINE is gone or renamed".to_string(),
            ]
        );
    }
}
