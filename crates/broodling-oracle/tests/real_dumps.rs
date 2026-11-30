//! Runs the kernel witness over real dumps when `BROODLING_DUMP_DIR` names a directory of them.
//! The dumps are not in the repository; the test is skipped when the variable is unset.

use broodling_oracle::witness::{Outcome, witness_kernel_dir};
use std::path::PathBuf;

#[test]
fn kernel_witness_over_real_dumps() {
    let Some(dir) = std::env::var_os("BROODLING_DUMP_DIR") else {
        eprintln!("BROODLING_DUMP_DIR is not set; skipping");
        return;
    };
    let claims = witness_kernel_dir(&PathBuf::from(dir)).expect("dump directory is readable");
    assert!(!claims.is_empty());
    for claim in &claims {
        println!("{claim}");
    }
    // A FAIL is a finding about the spec, so it fails the test; SKIPPED does not.
    let failures: Vec<String> = claims
        .iter()
        .filter(|c| matches!(c.outcome, Outcome::Fail(_)))
        .map(ToString::to_string)
        .collect();
    assert!(
        failures.is_empty(),
        "claims failed:\n{}",
        failures.join("\n")
    );
}
