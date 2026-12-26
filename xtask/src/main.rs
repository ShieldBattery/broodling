//! Repository automation. `cargo xtask gen-rules [--assets <dir>] [--exe <file>]` bakes the
//! extracted game tables and the executable's requirement programs into
//! `crates/broodling-rules/src/generated/`; `cargo xtask gen-tiles [--assets <dir>]` bakes the
//! terrain tilesets into `crates/broodling-tiles/src/generated/`. `cargo xtask gen-event-schema`
//! makes the Rust types of the event schema (`proto/`) in
//! `crates/broodling-event-schema/src/generated/`, and `cargo xtask release-event-schema` records
//! the schema as released (`proto/README.md`).

mod aiscript;
mod assets;
mod event_schema;
mod iscript;
mod names;
mod pylon;
mod requirements;
mod schema;
mod tables;
mod tiles;
mod trg;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The installed game, whose `.data` holds the requirement programs.
const DEFAULT_EXE: &str = r"C:\Program Files (x86)\StarCraft\x86_64\StarCraft.exe";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits in the workspace")
        .to_path_buf()
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: cargo xtask <gen-rules|gen-tiles> [--assets <dir>] [--exe <StarCraft.exe>]\n\
                 \x20      cargo xtask <gen-event-schema|release-event-schema>";
    let command = args.next().ok_or(usage)?;
    let mut assets = workspace_root().join("assets/casc-extracted");
    let mut exe = PathBuf::from(DEFAULT_EXE);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--assets" => assets = args.next().ok_or("--assets needs a directory")?.into(),
            "--exe" => exe = args.next().ok_or("--exe needs a file")?.into(),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    match command.as_str() {
        "gen-rules" => gen_rules(&assets, &exe),
        "gen-tiles" => tiles::generate(&assets, &workspace_root()),
        "gen-event-schema" => event_schema::generate(&workspace_root()),
        "release-event-schema" => event_schema::release(&workspace_root()),
        _ => Err(usage.into()),
    }
}

fn read(assets: &Path, file: &str) -> Result<Vec<u8>, String> {
    let path = assets.join(file);
    fs::read(&path).map_err(|e| format!("reading {}: {e}", path.display()))
}

fn gen_rules(assets: &Path, exe: &Path) -> Result<(), String> {
    let out_dir = workspace_root().join("crates/broodling-rules/src/generated");
    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    // Generate everything before writing anything, so a bad schema leaves the tree untouched.
    let files = tables::ALL
        .iter()
        .map(|table| read(assets, table.file))
        .collect::<Result<Vec<_>, _>>()?;
    let mut parsed = HashMap::new();
    for (table, bytes) in tables::ALL.iter().zip(&files) {
        parsed.insert(table.module, table.parse(bytes)?);
    }
    let names = names::Names::load(
        &read(assets, names::STAT_TXT)?,
        &read(assets, names::IMAGES_TBL)?,
    )?;

    let requirement_names = requirements::RequirementNames {
        units: names.for_table("units", &parsed),
        techs: names.for_table("techdata", &parsed),
        upgrades: names.for_table("upgrades", &parsed),
        orders: names.for_table("orders", &parsed),
    };
    let requirements = match fs::read(exe) {
        Ok(bytes) => {
            let (source, summary) = requirements::generate(&bytes, &requirement_names)
                .map_err(|e| format!("{}: {e}", exe.display()))?;
            for (name, words, records, sections) in &summary.per_stream {
                println!(
                    "requirements {name}: {words} words, {records} records, {sections} level sections"
                );
            }
            Some(source)
        }
        Err(e) => {
            println!(
                "requirements: skipped, cannot read {} ({e}); pass --exe to regenerate them",
                exe.display()
            );
            None
        }
    };

    let images = parsed.get_mut("images").expect("the images table exists");
    let (lo_source, report) = assets::bake(assets, &names, images)?;
    println!(
        "grp: {} of {} images have a readable GRP; no GRP by design: {:?}; missing or unreadable: {:?}",
        report.images_with_grp,
        report.images_with_grp + report.no_grp.len() + report.bad_grp.len(),
        report.no_grp,
        report.bad_grp
    );
    println!(
        "lo: {} distinct files; per kind (attack, damage, special, landing, lift-off, shield): {:?}",
        report.lo_files, report.lo_per_kind
    );
    for note in &report.shared {
        println!("lo irregular: {note}");
    }

    let mut outputs = Vec::new();
    for table in tables::ALL {
        let rows = names.for_table(table.module, &parsed);
        outputs.push((table.module, parsed[table.module].emit(&rows)));
    }
    outputs.push(("lo", lo_source));
    let (pylon_source, pylon_summary) = pylon::generate(assets)?;
    println!("{pylon_summary}");
    outputs.push(("pylon", pylon_source));
    outputs.extend(requirements.map(|source| ("requirements", source)));
    let (iscript_source, summary) = iscript::generate(&read(assets, "scripts/iscript.bin")?)?;
    outputs.push(("iscript", iscript_source));
    println!(
        concat!(
            "iscript: {} instructions, {} scripts, {} file bytes not decoded as instructions, ",
            "{} of {} slots past a header's count kept"
        ),
        summary.instructions,
        summary.scripts,
        summary.unreachable_bytes,
        summary.raw_slots.0,
        summary.raw_slots.1
    );
    let (aiscript_source, ai_summary) = aiscript::generate(
        &read(assets, "scripts/aiscript.bin")?,
        &read(assets, "scripts/bwscript.bin")?,
        &names.for_table("units", &parsed),
    )?;
    outputs.push(("aiscript", aiscript_source));
    println!("{ai_summary}");
    let (trg_source, trg_summary) = trg::generate(assets)?;
    outputs.push(("trg", trg_source));
    println!("{trg_summary}");

    for (module, source) in &outputs {
        let path = out_dir.join(format!("{module}.rs"));
        fs::write(&path, source).map_err(|e| format!("writing {}: {e}", path.display()))?;
    }

    let mut modules: Vec<&str> = outputs.iter().map(|(module, _)| *module).collect();
    // A skipped executable leaves the previous requirements file in place and in the index.
    if !modules.contains(&"requirements") && out_dir.join("requirements.rs").exists() {
        modules.push("requirements");
    }
    modules.sort_unstable();
    let mut index = schema::header("the game files", "// One module per game file.\n");
    index.push('\n');
    for module in modules {
        index.push_str(&format!("pub mod {module};\n"));
    }
    fs::write(out_dir.join("mod.rs"), index).map_err(|e| e.to_string())?;
    println!(
        "generated {} modules in {}",
        outputs.len(),
        out_dir.display()
    );
    Ok(())
}
