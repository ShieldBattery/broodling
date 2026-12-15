//! ShieldBattery's `ClientOnlySpritePool` (logic version 7) against the stock captures at the
//! sprite limit (`sprites.md` 8.2): the oracle cannot capture a version 7 client, but where the
//! viewer holds no fog sprites, a version 7 client plays as a stock one, so the controls must
//! match at every dump with the fix forced on and no mark. The captures are staged under
//! `assets/x64-staging/fog/` and not enrolled. Built with the `captures` feature only; the test
//! fails without them.

use broodling_core::setup::LogicVersion;
use broodling_oracle::captures::Capture;
use broodling_oracle::replay::{self, Options};
use std::path::Path;

#[test]
fn the_controls_match_with_the_fix_forced_on() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/x64-staging/fog");
    for name in ["control32", "control64"] {
        let dir = root.join(name);
        let cap = Capture::open(&dir)
            .unwrap_or_else(|| panic!("{}: the capture is not on disk", dir.display()));
        let opts = Options {
            early: true,
            after_first_diff: None,
            until: None,
            logic: Some(LogicVersion {
                version: 7,
                disabled: 0,
            }),
        };
        let mut log = String::new();
        let out = replay::run(&cap, &opts, &mut log, &mut |_, _, _, _| {})
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .unwrap_or_else(|| panic!("{name}: nothing compared\n{log}"));
        assert!(out.first_diff.is_none(), "{name}: differs\n{log}");
        assert_eq!(out.inexact, None, "{name}: marked\n{log}");
        assert_eq!(out.differing, 0, "{name}");
        assert!(out.compared >= 50, "{name}: {} dumps", out.compared);
    }
}
