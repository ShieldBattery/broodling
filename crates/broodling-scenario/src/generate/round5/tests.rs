use super::*;
use crate::scenario::{Command, Scenario};

#[test]
fn seeds_are_assigned_their_kinds() {
    assert_eq!(round5(3000), None);
    assert_eq!(round5(3001), Some(Round5::Melee));
    assert_eq!(round5(3240), Some(Round5::Melee));
    assert_eq!(round5(3241), Some(Round5::Relations));
    assert_eq!(round5(3401), Some(Round5::Towns));
    assert_eq!(round5(3561), Some(Round5::Give));
    assert_eq!(round5(3681), Some(Round5::Pressure));
    assert_eq!(round5(3881), Some(Round5::Passive));
    assert_eq!(round5(3920), Some(Round5::Passive));
    assert_eq!(round5(3921), None);
}

/// Every seed parses and repeats, names its kind, lists its dump frames in order and before its
/// end, has a computer (passive aside) and a human, and gives commands only for its humans.
#[test]
fn round_5_seeds_parse_and_repeat() {
    for seed in FIRST..FIRST + COUNT {
        let kind = round5(seed).expect("a round 5 seed");
        let text = crate::generate::scenario(seed);
        assert_eq!(text, crate::generate::scenario(seed), "seed {seed} repeats");
        let s = match Scenario::parse(&text) {
            Ok(s) => s,
            Err(e) => panic!("seed {seed}: {e}\n{text}"),
        };
        assert!(text.contains(&format!("# Kind: {}\n", kind.name())));
        let line = text
            .lines()
            .find_map(|l| l.strip_prefix("# Frames: "))
            .expect("a frames line");
        let frames: Vec<u32> = line
            .split(',')
            .map(|f| f.parse().expect("a frame"))
            .collect();
        assert!(frames.windows(2).all(|w| w[0] < w[1]), "seed {seed}");
        assert_eq!(frames.last(), Some(&(s.end - 1)), "seed {seed}");
        assert!(
            kind == Round5::Passive || !s.computers.is_empty(),
            "seed {seed}"
        );
        assert!(s.players.iter().any(|&(p, _)| s.human(p)), "seed {seed}");
        for c in &s.commands {
            assert!(s.human(c.player), "seed {seed}: a command of no human");
            assert!(
                c.frame + 20 <= s.end,
                "seed {seed}: a command at {}",
                c.frame
            );
            if let Command::Select(n) = &c.what {
                assert!((1..=12).contains(&n.len()), "seed {seed}");
            }
        }
        match kind {
            Round5::Melee => {
                assert!(s.map_units && s.template.is_some(), "seed {seed}");
                assert!((6000..=20000).contains(&s.end), "seed {seed}");
                assert!((2..=4).contains(&s.players.len()), "seed {seed}");
            }
            Round5::Passive => assert_eq!(s.passive.len(), 1, "seed {seed}"),
            _ => assert!(s.template.is_none(), "seed {seed}"),
        }
    }
}

#[test]
fn the_draws_reach_what_round_5_is_for() {
    let campaign = campaign_scripts();
    assert!(campaign.len() > 200, "{}", campaign.len());
    let (mut towns, mut changes, mut gives, mut spells) = (Vec::new(), 0, 0, 0);
    for seed in FIRST..FIRST + COUNT {
        let s = Scenario::parse(&crate::generate::scenario(seed)).expect("parses");
        for t in &s.triggers {
            for (id, f) in &t.actions {
                let param = f
                    .iter()
                    .find(|(k, _)| k == "param")
                    .map(|(_, v)| v.as_str());
                match (round5(seed), id) {
                    (Some(Round5::Towns), 16) => towns.push(param.unwrap_or_default().to_string()),
                    (Some(Round5::Relations), 57 | 16) if t.conditions[0].0 == 12 => {
                        changes += 1;
                    }
                    (Some(Round5::Give), 48) => gives += 1,
                    _ => {}
                }
            }
        }
        spells += s
            .commands
            .iter()
            .filter(|c| matches!(&c.what, Command::Order { order: Some(o), .. } if SPELLS_FOR_TEST.contains(o)))
            .count();
    }
    towns.sort();
    towns.dedup();
    assert!(towns.len() > 80, "{} town scripts", towns.len());
    assert!((30..=80).contains(&changes), "{changes} mid-game changes");
    assert!(gives > 200, "{gives} gives");
    assert!(spells > 800, "{spells} spells");
}

const SPELLS_FOR_TEST: &[u8] = crate::generate::TARGETED_ORDERS.split_at(7).1;
