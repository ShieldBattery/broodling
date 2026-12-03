//! Round 4 of the generated scenarios (`docs/scenarios.md` 4.2), seeds from 1401:
//!
//! - **Triggers** (1401 to 1880, `super::trigger_set`): round 3's terrain stations under a
//!   generated Use Map Settings trigger set.
//! - **Game types** (1881 to 2040, `super::games`): Greed, Slaughter, Sudden Death and Capture
//!   the Flag, each loading its baked trigger file, on a round 3 map's start locations.
//! - **Shared control** (2041 to 2200, `super::games`): Team Melee and Team Free For All, two
//!   humans of a team commanding the same units.

use super::{games, trigger_set};

/// A round 4 seed's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round4 {
    Triggers,
    Greed,
    Slaughter,
    SuddenDeath,
    CaptureTheFlag,
    SharedControl,
}

impl Round4 {
    /// The kind's name, as the scenario's `# Kind:` line and the pilot's results give it.
    pub fn name(self) -> &'static str {
        match self {
            Round4::Triggers => "triggers",
            Round4::Greed => "greed",
            Round4::Slaughter => "slaughter",
            Round4::SuddenDeath => "suddendeath",
            Round4::CaptureTheFlag => "ctf",
            Round4::SharedControl => "shared",
        }
    }
}

/// A seed's round 4 kind, by its place in each 800 seeds from 1401: 480 triggers, 40 each of
/// Greed, Slaughter, Sudden Death and Capture the Flag, 160 shared control. None before 1401.
pub fn round4(seed: u64) -> Option<Round4> {
    Some(match seed.checked_sub(1401)? % 800 {
        0..480 => Round4::Triggers,
        480..520 => Round4::Greed,
        520..560 => Round4::Slaughter,
        560..600 => Round4::SuddenDeath,
        600..640 => Round4::CaptureTheFlag,
        _ => Round4::SharedControl,
    })
}

/// The scenario text for a round 4 seed.
pub(super) fn scenario(seed: u64, kind: Round4) -> String {
    match kind {
        Round4::Triggers => trigger_set::scenario(seed),
        Round4::SharedControl => games::shared_control(seed),
        game_type => games::game_type(seed, game_type),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::{Command, Scenario};

    /// Seeds 1401 to 2040, triggers and the game types, are recorded: FNV-1a over every one,
    /// taken before the shared control seeds moved to ShieldBattery playback.
    #[test]
    fn round_4_recorded_seeds_keep_their_text() {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for seed in 1401..=2040 {
            for b in super::super::scenario(seed).bytes().chain([0]) {
                h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        assert_eq!(h, 0x0df0_0915_d540_e9a4, "{h:#018x}");
    }

    #[test]
    fn seeds_are_assigned_their_kinds() {
        assert_eq!(round4(1400), None);
        assert_eq!(round4(1401), Some(Round4::Triggers));
        assert_eq!(round4(1880), Some(Round4::Triggers));
        assert_eq!(round4(1881), Some(Round4::Greed));
        assert_eq!(round4(1921), Some(Round4::Slaughter));
        assert_eq!(round4(1961), Some(Round4::SuddenDeath));
        assert_eq!(round4(2001), Some(Round4::CaptureTheFlag));
        assert_eq!(round4(2040), Some(Round4::CaptureTheFlag));
        assert_eq!(round4(2041), Some(Round4::SharedControl));
        assert_eq!(round4(2200), Some(Round4::SharedControl));
        assert_eq!(round4(2201), Some(Round4::Triggers));
    }

    #[test]
    fn round_4_seeds_parse_and_repeat() {
        for seed in 1401..=2200 {
            let text = super::super::scenario(seed);
            assert_eq!(text, super::super::scenario(seed), "seed {seed} repeats");
            let s = match Scenario::parse(&text) {
                Ok(s) => s,
                Err(e) => panic!("seed {seed}: {e}\n{text}"),
            };
            let kind = round4(seed).expect("a round 4 seed");
            assert!(text.contains(&format!("# Kind: {}\n", kind.name())));
            assert_eq!(
                s.template.is_none(),
                kind == Round4::Triggers,
                "seed {seed}"
            );
            for c in &s.commands {
                assert!(
                    c.frame + 20 <= s.end,
                    "seed {seed}: a command at {}",
                    c.frame
                );
                assert!(
                    !s.computers.contains(&c.player),
                    "seed {seed}: a computer's command"
                );
                assert!(
                    s.players.iter().any(|&(p, _)| p == c.player),
                    "seed {seed}: a command of no player"
                );
                if let Command::Select(n) | Command::SelectAdd(n) | Command::SelectRemove(n) =
                    &c.what
                {
                    assert!((1..=12).contains(&n.len()), "seed {seed}");
                }
            }
        }
    }

    #[test]
    fn a_third_of_the_script_is_late() {
        for kinds in [1401..=1880, 1881..=2040, 2041..=2200] {
            let (mut late, mut all) = (0, 0);
            for seed in kinds.clone() {
                let s = Scenario::parse(&super::super::scenario(seed)).expect("parses");
                for c in &s.commands {
                    if !matches!(
                        c.what,
                        Command::Select(_) | Command::SelectAdd(_) | Command::SelectRemove(_)
                    ) {
                        all += 1;
                        late += u32::from(c.frame > 150);
                    }
                }
            }
            assert!(
                late * 3 >= all,
                "{kinds:?}: {late} of {all} after frame 150"
            );
        }
    }
}
