//! What the integration tests share: reading maps from the maps folder.

use std::io::Write as _;
use std::path::PathBuf;

const MAPS_VAR: &str = "BROODLING_MAPS";
const REQUIRE_VAR: &str = "BROODLING_REQUIRE_MAPS";

/// The bytes of each map in `names`, under the maps folder (`BROODLING_MAPS`, else a standard
/// install's), in order. When the folder itself is missing this prints a notice and returns
/// `None`, unless `BROODLING_REQUIRE_MAPS=1`, when it panics. When the folder exists but a named
/// map is not in it, the name is wrong and this panics.
pub fn load_maps(names: &[&str]) -> Option<Vec<Vec<u8>>> {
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
    let mut out = Vec::new();
    for name in names {
        match std::fs::read(folder.join(name)) {
            Ok(bytes) => out.push(bytes),
            Err(e) => panic!(
                "the map {name} cannot be read from {} ({e})",
                folder.display()
            ),
        }
    }
    Some(out)
}
