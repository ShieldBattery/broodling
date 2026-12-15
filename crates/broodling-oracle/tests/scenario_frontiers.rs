//! `scenarios/digests.tsv` against [`FRONTIERS`]: a scenario is marked `verified` exactly when its
//! capture has a frontier. Reads only checked-in files, so it runs without the `captures`
//! feature and without captures or maps.

mod common;

use common::frontiers::FRONTIERS;

/// Scenarios whose capture is named other than `scn-<scenario>`.
const SCENARIO_CAPTURES: &[(&str, &str)] = &[
    ("ai-abilities-p", "scn-ai-abilities-p2"),
    ("trigsplit-control", "scn-trigsplit-control-obj"),
    ("trigsplit-empty", "scn-trigsplit-empty-obj"),
    ("trigsplit-two", "scn-trigsplit-two-obj"),
];

/// `scenarios/digests.tsv` marks a scenario `verified` exactly when its capture has a row in
/// [`FRONTIERS`], and lists every scenario whose capture has one. Needs no capture and no maps.
#[test]
fn the_scenario_digests_mark_verified_the_scenarios_with_a_frontier() {
    let scenarios = common::repo().join("scenarios");
    let file = std::fs::read_to_string(scenarios.join("digests.tsv")).expect("the digests file");
    let capture_of = |name: &str| {
        SCENARIO_CAPTURES
            .iter()
            .find(|(s, _)| *s == name)
            .map_or_else(|| format!("scn-{name}"), |(_, c)| (*c).to_string())
    };
    // A capture taken on both clients has two rows.
    let frontiers: std::collections::BTreeSet<&str> = FRONTIERS
        .iter()
        .map(|(n, _)| n.trim_start_matches("x64/"))
        .collect();
    let mut wrong = Vec::new();
    let mut listed = Vec::new();
    let lines = file
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end);
    for line in lines.filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut fields = line.split('\t');
        let (name, mark) = (fields.next().unwrap_or(""), fields.next().unwrap_or(""));
        listed.push(name);
        let capture = capture_of(name);
        match (mark, frontiers.contains(&capture.as_str())) {
            ("verified", true) | ("unverified", false) => {}
            ("verified", false) => wrong.push(format!("{name}: verified, but {capture} has none")),
            ("unverified", true) => {
                wrong.push(format!("{name}: unverified, but {capture} has one"))
            }
            _ => wrong.push(format!("{name}: marked `{mark}`")),
        }
    }
    for capture in &frontiers {
        let name = SCENARIO_CAPTURES
            .iter()
            .find(|(_, c)| c == capture)
            .map(|(s, _)| *s)
            .or_else(|| capture.strip_prefix("scn-"));
        let text = |n: &&str| scenarios.join(format!("{n}.txt")).is_file();
        if let Some(name) = name.filter(text).filter(|n| !listed.contains(n)) {
            wrong.push(format!("{name}: {capture} has a frontier, but no line"));
        }
    }
    assert!(
        wrong.is_empty(),
        "scenarios/digests.tsv against FRONTIERS:\n{}",
        wrong.join("\n")
    );
}
