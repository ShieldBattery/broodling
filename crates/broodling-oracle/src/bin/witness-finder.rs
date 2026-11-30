//! `witness-finder <dump dir>`: check the unit finder spec against every state dump in a directory
//! and print one PASS, FAIL or SKIPPED line per claim. Exits 1 if any claim fails.

use broodling_oracle::witness::witness_finder_dir;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let (Some(dir), None) = (args.next(), args.next()) else {
        eprintln!("usage: witness-finder <dump dir>");
        return ExitCode::from(2);
    };
    match witness_finder_dir(&PathBuf::from(dir)) {
        Ok(claims) => {
            for claim in &claims {
                println!("{claim}");
            }
            let failed = claims.iter().filter(|c| c.failed()).count();
            println!("{} claims, {failed} failed", claims.len());
            ExitCode::from(u8::from(failed > 0))
        }
        Err(e) => {
            eprintln!("witness-finder: {e}");
            ExitCode::from(2)
        }
    }
}
