//! `scenario-gen <first seed> <count> <out folder>`: writes generated scenarios
//! (`broodling_scenario::generate`) as `g<seed>.txt`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = (
        args.first().and_then(|a| a.parse::<u64>().ok()),
        args.get(1).and_then(|a| a.parse::<u64>().ok()),
        args.get(2),
    );
    let (Some(first), Some(count), Some(out)) = parsed else {
        eprintln!("usage: scenario-gen <first seed> <count> <out folder>");
        return ExitCode::from(2);
    };
    if let Err(e) = std::fs::create_dir_all(out) {
        eprintln!("{out}: {e}");
        return ExitCode::FAILURE;
    }
    for seed in first..first.saturating_add(count) {
        let path = std::path::Path::new(out).join(format!("g{seed}.txt"));
        if let Err(e) = std::fs::write(&path, broodling_scenario::generate::scenario(seed)) {
            eprintln!("{}: {e}", path.display());
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
