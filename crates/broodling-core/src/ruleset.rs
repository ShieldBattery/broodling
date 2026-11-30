//! Which variant of each version-dependent rule a game is played with.
//!
//! StarCraft: Remastered plays an old replay by the rules of the build that recorded it, so the
//! same commands can simulate differently depending on where they came from. Everything that
//! varies this way is decided once, here, when a game starts. Simulation code asks a [`Ruleset`]
//! a named question and never compares build numbers itself.
//!
//! The gates below were read from the 1.23.10g (build 13515) executable. None has been checked
//! against a capture of the game playing an old replay yet.

/// Where the commands being simulated come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameSource {
    /// A game being played now, which always uses the current rules.
    Live,
    /// A replay, which uses the rules of the game that recorded it.
    Replay(ReplayVersion),
}

/// What a replay says about the game that recorded it.
///
/// The default, all zeros, is what the game sees for a replay that has neither section. That is
/// not the same as an old build: see [`Ruleset::resolve`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplayVersion {
    /// The build number of the recording game, from the `GCFG` section.
    pub build: u32,
    /// The flags in the first four bytes of the `BFIX` section.
    pub bfix_flags: u32,
    /// The byte at offset 0x10 of the `GCFG` section.
    pub build_variant: u8,
}

/// The `BFIX` flag saying the recording game let harvesters queue their collision reset.
const BFIX_HARVESTER_COLLISION_RESET: u32 = 0x4;
/// The `GCFG` build variant under which the build number decides the order queue rule. Any other
/// value selects the current rule whatever the build.
const BUILD_VARIANT_VERSIONED: u8 = 5;
/// The one build that exempts only `Die` from the order queue limits.
const BUILD_ORDER_QUEUE_LIMITS: u32 = 8153;
/// The first build with the current handling of a mismatched "current unit is" requirement.
const BUILD_CURRENT_UNIT_REQUIREMENT: u32 = 6342;

/// Which units may be issued an order regardless of the order queue limits, by the order the
/// unit is **currently running** (not the order being queued; `docs/spec/orders.md` 1.3).
///
/// The limits are a cap on the orders one unit may have queued and a refusal to queue when the
/// order pool is nearly full. An order they wrongly refuse is never run, which for a harvester
/// re-queueing its collision reset leaves a worker permanently able to walk through other
/// units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueLimitExemption {
    /// Every order is exempt: the limits do not exist. Builds before 8153.
    AllOrders,
    /// Only `Die` is exempt. Build 8153.
    DieOnly,
    /// `Die` and the harvester collision reset are exempt. Every later build.
    DieAndHarvesterCollisionReset,
}

/// How a mismatch in a "current unit is" requirement is handled.
///
/// `Legacy` lets a mismatched "current unit is X" fail its group with error 8 when the player
/// has no completed X; `Current` defers it to error 0x19 at the end. For every stock requirement
/// program both reach the same pass or fail, so only the error code differs
/// (`docs/spec/production.md` 1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurrentUnitRequirement {
    /// Builds before 6342.
    Legacy,
    /// Build 6342 and later.
    Current,
}

/// The variant of each version-dependent rule in effect for one game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ruleset {
    pub queue_limit_exemption: QueueLimitExemption,
    pub current_unit_requirement: CurrentUnitRequirement,
}

impl Ruleset {
    /// The rules a game being played now uses.
    pub const CURRENT: Self = Self {
        queue_limit_exemption: QueueLimitExemption::DieAndHarvesterCollisionReset,
        current_unit_requirement: CurrentUnitRequirement::Current,
    };

    /// Decides the rules for a game from where its commands come from.
    ///
    /// A replay with no `GCFG` section reads as build 0 with build variant 0. The game does not
    /// treat that as "older than everything": the variant is not the versioned one, so the order
    /// queue rule is the current one, while the build number still selects the legacy requirement
    /// handling. This mirrors the game, including where that looks like an oversight.
    pub const fn resolve(source: GameSource) -> Self {
        let version = match source {
            GameSource::Live => return Self::CURRENT,
            GameSource::Replay(version) => version,
        };

        let current_queue_rule = version.bfix_flags & BFIX_HARVESTER_COLLISION_RESET != 0
            || version.build_variant != BUILD_VARIANT_VERSIONED
            || version.build > BUILD_ORDER_QUEUE_LIMITS;
        let queue_limit_exemption = if current_queue_rule {
            QueueLimitExemption::DieAndHarvesterCollisionReset
        } else if version.build == BUILD_ORDER_QUEUE_LIMITS {
            QueueLimitExemption::DieOnly
        } else {
            QueueLimitExemption::AllOrders
        };

        let current_unit_requirement = if version.build >= BUILD_CURRENT_UNIT_REQUIREMENT {
            CurrentUnitRequirement::Current
        } else {
            CurrentUnitRequirement::Legacy
        };

        Self {
            queue_limit_exemption,
            current_unit_requirement,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A replay whose build number is what decides the order queue rule.
    fn versioned(build: u32) -> GameSource {
        GameSource::Replay(ReplayVersion {
            build,
            bfix_flags: 0,
            build_variant: BUILD_VARIANT_VERSIONED,
        })
    }

    fn queue_rule(source: GameSource) -> QueueLimitExemption {
        Ruleset::resolve(source).queue_limit_exemption
    }

    #[test]
    fn live_game_uses_current_rules() {
        assert_eq!(Ruleset::resolve(GameSource::Live), Ruleset::CURRENT);
    }

    #[test]
    fn replay_recorded_by_the_current_build_uses_current_rules() {
        // What build 13515 writes: BFIX flags 4, build variant 5.
        let source = GameSource::Replay(ReplayVersion {
            build: 13515,
            bfix_flags: 0x4,
            build_variant: 5,
        });
        assert_eq!(Ruleset::resolve(source), Ruleset::CURRENT);
    }

    #[test]
    fn order_queue_rule_follows_the_build_number() {
        assert_eq!(queue_rule(versioned(8152)), QueueLimitExemption::AllOrders);
        assert_eq!(queue_rule(versioned(8153)), QueueLimitExemption::DieOnly);
        assert_eq!(
            queue_rule(versioned(8154)),
            QueueLimitExemption::DieAndHarvesterCollisionReset
        );
    }

    #[test]
    fn bfix_flag_selects_the_current_order_queue_rule_on_an_old_build() {
        let source = GameSource::Replay(ReplayVersion {
            build: 8000,
            bfix_flags: BFIX_HARVESTER_COLLISION_RESET,
            build_variant: BUILD_VARIANT_VERSIONED,
        });
        assert_eq!(
            queue_rule(source),
            QueueLimitExemption::DieAndHarvesterCollisionReset
        );
    }

    #[test]
    fn other_bfix_flags_do_not_select_the_current_order_queue_rule() {
        let source = GameSource::Replay(ReplayVersion {
            build: 8000,
            bfix_flags: !BFIX_HARVESTER_COLLISION_RESET,
            build_variant: BUILD_VARIANT_VERSIONED,
        });
        assert_eq!(queue_rule(source), QueueLimitExemption::AllOrders);
    }

    #[test]
    fn replay_without_version_sections_mixes_current_and_legacy_rules() {
        let rules = Ruleset::resolve(GameSource::Replay(ReplayVersion::default()));
        assert_eq!(
            rules.queue_limit_exemption,
            QueueLimitExemption::DieAndHarvesterCollisionReset
        );
        assert_eq!(
            rules.current_unit_requirement,
            CurrentUnitRequirement::Legacy
        );
    }

    #[test]
    fn current_unit_requirement_follows_the_build_number() {
        let requirement = |build| Ruleset::resolve(versioned(build)).current_unit_requirement;
        assert_eq!(requirement(6341), CurrentUnitRequirement::Legacy);
        assert_eq!(requirement(6342), CurrentUnitRequirement::Current);
    }
}
