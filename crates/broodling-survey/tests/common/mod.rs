//! What the integration tests share: reading maps from the maps folder.

use std::io::Write as _;
use std::path::PathBuf;

const MAPS_VAR: &str = "BROODLING_MAPS";
const REQUIRE_VAR: &str = "BROODLING_REQUIRE_MAPS";

/// The bytes of each map in `names`, under the maps folder (`BROODLING_MAPS`, else a standard
/// install's), in order. When the folder or a map is missing this prints a notice and returns
/// `None`, unless `BROODLING_REQUIRE_MAPS=1`, when it panics.
pub fn load_maps(names: &[&str]) -> Option<Vec<Vec<u8>>> {
    let folder: PathBuf = std::env::var_os(MAPS_VAR)
        .map_or_else(|| broodling_scenario::DEFAULT_MAPS.into(), Into::into);
    let mut out = Vec::new();
    for name in names {
        match std::fs::read(folder.join(name)) {
            Ok(bytes) => out.push(bytes),
            Err(e) => {
                let notice = format!(
                    "not checked: no map {name} ({e}); set {MAPS_VAR} to the install's Maps folder"
                );
                assert!(
                    std::env::var_os(REQUIRE_VAR).is_none_or(|v| v != "1"),
                    "{notice}"
                );
                // Straight to standard error: the harness captures a passing test's prints.
                let _ = writeln!(std::io::stderr(), "{notice}");
                return None;
            }
        }
    }
    Some(out)
}
