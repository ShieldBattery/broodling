//! Runs the kernel witness over real dumps when `BROODLING_DUMP_DIR` names a directory of them.
//! The dumps are not in the repository, so the test is built with the `captures` feature only;
//! when the variable is unset it checks nothing and says so in a notice.

use broodling_oracle::witness::{Outcome, witness_kernel_dir};
use std::path::PathBuf;

/// Writes `text` straight to standard error: the test harness captures `println!` and
/// `eprintln!` of a passing test, and a notice must show in a plain `cargo test`.
fn notice(text: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "{text}");
}

#[test]
fn kernel_witness_over_real_dumps() {
    let Some(dir) = std::env::var_os("BROODLING_DUMP_DIR") else {
        notice("kernel_witness_over_real_dumps: BROODLING_DUMP_DIR is not set, so nothing checked");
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
