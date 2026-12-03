//! Round 4 of the generated scenarios (`docs/scenarios.md` 4.2), seeds from 1401:
//!
//! - **Triggers** (1401 to 1880, `super::trigger_set`): round 3's terrain stations under a
//!   generated Use Map Settings trigger set.
//! - **Game types** (1881 to 2040, `super::games`): Greed, Slaughter, Sudden Death and Capture
//!   the Flag, each loading its baked trigger file, on a round 3 map's start locations.
//! - **Shared control** (2041 to 2200, `super::games`): Team Melee and Team Free For All, two
//!   humans of a team commanding the same units.
//!
//! From 2201, each 800 seeds mix every kind of rounds 3 and 4, weighted toward triggers and
//! computer owners: 440 triggers (half with a computer, and the additions `super::trigger_set`
//! makes from 2201), 120 round 3 computer, 40 terrain, 20 workers, 20 of each other game type and
//! 100 shared control.

use super::round3::{self, Round};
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
    /// A round 3 kind, drawn from 2201.
    Round3(Round),
}

impl Round4 {
    /// The kind's name, as the scenario's `# Kind:` line and the pilot's results give it.
    pub fn name(self) -> &'static str {
        match self {
            Round4::Round3(r) => r.name(),
            Round4::Triggers => "triggers",
            Round4::Greed => "greed",
            Round4::Slaughter => "slaughter",
            Round4::SuddenDeath => "suddendeath",
            Round4::CaptureTheFlag => "ctf",
            Round4::SharedControl => "shared",
        }
    }
}

/// The first seed of the mixed extension.
pub const EXTENSION: u64 = 2201;

/// A seed's round 4 kind. From 1401 to 2200: 480 triggers, 40 each of Greed, Slaughter, Sudden
/// Death and Capture the Flag, 160 shared control. From 2201, by its place in each 800, as the
/// module says. None before 1401.
pub fn round4(seed: u64) -> Option<Round4> {
    if let Some(i) = seed.checked_sub(EXTENSION) {
        return Some(match i % 800 {
            0..440 => Round4::Triggers,
            440..560 => Round4::Round3(Round::Computer),
            560..600 => Round4::Round3(Round::Terrain),
            600..620 => Round4::Round3(Round::Workers),
            620..640 => Round4::Greed,
            640..660 => Round4::Slaughter,
            660..680 => Round4::SuddenDeath,
            680..700 => Round4::CaptureTheFlag,
            _ => Round4::SharedControl,
        });
    }
    Some(match seed.checked_sub(1401)? {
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
        Round4::Round3(round) => round3::scenario(seed, round),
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
        assert_eq!(round4(2641), Some(Round4::Round3(Round::Computer)));
        assert_eq!(round4(2801), Some(Round4::Round3(Round::Workers)));
        assert_eq!(round4(2821), Some(Round4::Greed));
        assert_eq!(round4(2900), Some(Round4::CaptureTheFlag));
        assert_eq!(round4(2901), Some(Round4::SharedControl));
        assert_eq!(round4(3000), Some(Round4::SharedControl));
        assert_eq!(round4(3001), Some(Round4::Triggers));
    }

    #[test]
    fn round_4_seeds_parse_and_repeat() {
        for seed in 1401..=3000 {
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
                matches!(kind, Round4::Triggers | Round4::Round3(_)),
                "seed {seed}"
            );
            for c in &s.commands {
                assert!(
                    c.frame + 20 <= s.end,
                    "seed {seed}: a command at {}",
                    c.frame
                );
                assert!(s.human(c.player), "seed {seed}: a command of no human");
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
