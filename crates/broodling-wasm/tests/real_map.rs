//! The bindings' plain functions on a real map.

use std::io::Write as _;
use std::path::PathBuf;

use broodling_wasm::session::Session;

const MAP: &str = "ladder/2024Season1/(4)Fighting_Spirit_1.3.scx";
const MAPS_VAR: &str = "BROODLING_MAPS";
const REQUIRE_VAR: &str = "BROODLING_REQUIRE_MAPS";

/// The test map's session, or `None` (after saying so) when the maps folder is missing and the
/// environment does not insist on it. A maps folder without the map is a mistake in the test, so
/// that panics.
fn session() -> Option<Session> {
    let folder: PathBuf = std::env::var_os(MAPS_VAR)
        .map_or_else(|| broodling_scenario::DEFAULT_MAPS.into(), Into::into);
    if !folder.is_dir() {
        let notice = format!(
            "not checked: no maps folder {}; set {MAPS_VAR} to the install's Maps folder",
            folder.display()
        );
        assert!(
            std::env::var_os(REQUIRE_VAR).is_none_or(|v| v != "1"),
            "{notice}"
        );
        // Straight to standard error: the harness captures a passing test's prints.
        let _ = writeln!(std::io::stderr(), "{notice}");
        return None;
    }
    let bytes = std::fs::read(folder.join(MAP)).unwrap_or_else(|e| {
        panic!(
            "the map {MAP} cannot be read from {} ({e})",
            folder.display()
        )
    });
    Some(Session::new(&bytes).expect("the map reads"))
}

#[test]
fn the_map_has_its_size_and_four_start_bases_first() {
    let Some(s) = session() else { return };
    assert_eq!(s.size_tiles(), (128, 128));
    let bases = s.bases_json();
    assert!(
        bases.starts_with("[{\"number\":1,\"name\":\"Start 1 ("),
        "{bases}"
    );
    assert_eq!(
        bases.matches("\"gas_workers\":[2,3,4]").count(),
        bases.matches("\"number\"").count()
    );
    assert!(bases.contains("\"races\":[],\"workers\":["));
}

#[test]
fn patches_income_and_gas_have_the_command_lines_shapes() {
    let Some(mut s) = session() else { return };
    let patch = s
        .patch_json(0, "terran", 0, "return", true)
        .expect("a patch");
    assert!(patch.starts_with("{\"plain\":{\"trips\":"), "{patch}");
    assert!(patch.contains("\"return_cargo\":{") && patch.contains("\"both\":null"));
    assert!(patch.contains(",\"setup\":{\"trips\":"), "{patch}");
    assert!(patch.contains("\"move_to\":"), "{patch}");
    assert!(
        patch.contains("\"paths\":[{\"frames_per_trip\":"),
        "{patch}"
    );
    let none = s
        .patch_json(0, "terran", 0, "none", false)
        .expect("a patch");
    assert!(
        none.contains("\"return_cargo\":null,\"both\":null,\"setup\":null"),
        "{none}"
    );
    let income = s.income_json(0, "zerg", 9).expect("income");
    assert!(
        income.starts_with("{\"workers\":9,\"per_minute\":"),
        "{income}"
    );
    let gas = s.gas_json(0, "protoss", 0, 3, false).expect("gas");
    assert!(gas.starts_with("{\"workers\":3,\"per_minute\":"), "{gas}");
}

#[test]
fn the_cached_field_changes_nothing() {
    let Some(mut s) = session() else { return };
    let first = s.patch_json(0, "terran", 1, "return", false).unwrap();
    // Another race and base replace the cached field; asking again gives the same answer.
    s.patch_json(0, "zerg", 1, "return", false).unwrap();
    s.patch_json(1, "terran", 1, "return", false).unwrap();
    assert_eq!(
        s.patch_json(0, "terran", 1, "return", false).unwrap(),
        first
    );
    assert_eq!(
        s.patch_json(0, "terran", 1, "return", false).unwrap(),
        first
    );
}

#[test]
fn out_of_range_arguments_are_errors() {
    let Some(mut s) = session() else { return };
    assert!(s.patch_json(99, "terran", 0, "none", false).is_err());
    assert!(s.patch_json(0, "terran", 99, "none", false).is_err());
    assert!(s.patch_json(0, "terran", 0, "most", false).is_err());
    assert!(s.patch_json(0, "elf", 0, "none", false).is_err());
    assert!(s.income_json(99, "terran", 4).is_err());
    assert!(s.income_json(0, "terran", 0).is_err());
    assert!(s.gas_json(0, "terran", 99, 3, false).is_err());
    assert!(s.gas_json(99, "terran", 0, 3, false).is_err());
    assert!(s.patch_replay(0, "terran", 99, "none").is_err());
    assert!(s.setup_replay(0, "terran", 99).is_err());
    assert!(s.setup_replay(0, "elf", 0).is_err());
    assert!(s.workers_replay(99, "terran", 4, 100).is_err());
    assert!(s.minimap(0).is_err());
    assert!(s.minimap(17).is_err());
}

#[test]
fn replays_are_replay_files_and_the_minimap_has_pixels() {
    let Some(s) = session() else { return };
    let patch = s.patch_replay(0, "terran", 0, "return").expect("a replay");
    let workers = s.workers_replay(0, "terran", 4, 600).expect("a replay");
    let setup = s.setup_replay(0, "zerg", 1).expect("a replay");
    assert!(patch.len() > 100 && workers.len() > 100 && setup.len() > 100);
    let image = s.minimap(2).expect("a minimap");
    assert_eq!(image.rgba.len() as u32, image.width * image.height * 4);
    assert!(image.width >= 2 && image.rgba.iter().any(|&b| b != 0));
    let bare = s.terrain(2).expect("the terrain");
    assert_eq!((bare.width, bare.height), (image.width, image.height));
    assert_ne!(
        bare.rgba, image.rgba,
        "the minimap draws dots on the terrain"
    );
}
