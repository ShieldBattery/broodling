//! The engine's events as the schema's messages: units in full, hit points, shields and supply
//! in the units the game shows, and the engine's own steps and codes named.

use broodling_core::events as ev;
use broodling_core::events::{CommandKind, Event, UnitRef};
use broodling_event_schema::v1 as pb;
use pb::event::Kind;

pub(crate) fn unit(u: UnitRef) -> Option<pb::Unit> {
    (!u.is_none()).then(|| pb::Unit {
        id: u.id,
        r#type: i32::from(u.unit_type),
        player: u32::from(u.player),
        x: i32::from(u.x),
        y: i32::from(u.y),
        parent: (u.parent != ev::NO_UNIT).then_some(u.parent),
    })
}

pub(crate) fn point(x: i16, y: i16) -> pb::Point {
    pb::Point {
        x: i32::from(x),
        y: i32::from(y),
    }
}

/// Hit points, shields or energy in 1/256 as the game shows them.
pub(crate) fn points(v: i32) -> f32 {
    v as f32 / 256.0
}

/// Supply in the game's halves as real supply.
pub(crate) fn supply(halves: impl Into<i32>) -> f32 {
    halves.into() as f32 / 2.0
}

/// An event's message. `None` for a command and its units, which make one message together
/// ([`command`]).
pub(crate) fn event(e: &Event) -> Option<Kind> {
    Some(match *e {
        Event::Command(_) | Event::CommandUnit { .. } => return None,
        Event::UnitCreated {
            unit: u,
            tag,
            source,
        } => Kind::UnitCreated(pb::UnitCreated {
            unit: unit(u),
            source: unit(source),
            tag,
        }),
        Event::UnitStarted {
            unit: u,
            tag,
            producer,
            supply: s,
        } => Kind::UnitStarted(pb::UnitStarted {
            unit: unit(u),
            producer: unit(producer),
            supply: supply(s),
            tag,
        }),
        Event::UnitCompleted { unit: u } => {
            Kind::UnitCompleted(pb::UnitCompleted { unit: unit(u) })
        }
        Event::UnitCanceled {
            unit: u,
            reverts_to,
        } => Kind::UnitCanceled(pb::UnitCanceled {
            unit: unit(u),
            reverts_to: reverts_to.map(i32::from),
        }),
        Event::UnitMorphed { unit: u, from } => Kind::UnitMorphed(pb::UnitMorphed {
            unit: unit(u),
            from: i32::from(from),
        }),
        Event::UnitDied {
            unit: u,
            cause: c,
            killer,
            killer_player,
        } => Kind::UnitDied(pb::UnitDied {
            unit: unit(u),
            cause: cause(c).into(),
            killer: unit(killer),
            credited_player: killer_player.map(u32::from),
        }),
        Event::BuildingStarted {
            unit: u,
            tag,
            builder,
            supply: s,
        } => Kind::BuildingStarted(pb::BuildingStarted {
            unit: unit(u),
            builder: unit(builder),
            supply: supply(s),
            tag,
        }),
        Event::BuildingCompleted { unit: u } => {
            Kind::BuildingCompleted(pb::BuildingCompleted { unit: unit(u) })
        }
        Event::BuildingCanceled {
            unit: u,
            reverts_to,
        } => Kind::BuildingCanceled(pb::BuildingCanceled {
            unit: unit(u),
            reverts_to: reverts_to.map(i32::from),
        }),
        Event::BuildingDestroyed {
            unit: u,
            cause: c,
            killer,
            killer_player,
        } => Kind::BuildingDestroyed(pb::BuildingDestroyed {
            unit: unit(u),
            cause: cause(c).into(),
            killer: unit(killer),
            credited_player: killer_player.map(u32::from),
        }),
        Event::OwnerChanged { unit: u, from } => Kind::OwnerChanged(pb::OwnerChanged {
            unit: unit(u),
            from: u32::from(from),
        }),
        Event::Refused {
            unit: u,
            action: a,
            target,
            at,
            phase: p,
            reason,
        } => Kind::Refused(pb::Refused {
            unit: unit(u),
            action: Some(action(a)),
            target: unit(target),
            at: at.map(|(x, y)| point(x, y)),
            phase: phase(p).into(),
            reason: refusal(reason).into(),
        }),
        Event::ProductionQueued { unit: u, item } => Kind::ProductionQueued(pb::ProductionQueued {
            unit: unit(u),
            item: i32::from(item),
        }),
        Event::ProductionStalled {
            unit: u,
            item,
            reason,
        } => Kind::ProductionStalled(pb::ProductionStalled {
            unit: unit(u),
            item: i32::from(item),
            reason: refusal(reason).into(),
        }),
        Event::ProductionCanceled { unit: u, item } => {
            Kind::ProductionCanceled(pb::ProductionCanceled {
                unit: unit(u),
                item: i32::from(item),
            })
        }
        Event::Attack {
            unit: u,
            target,
            weapon,
        } => Kind::Attack(pb::Attack {
            unit: unit(u),
            target: unit(target),
            weapon: i32::from(weapon),
        }),
        Event::Damage {
            unit: u,
            attacker,
            attacker_player,
            cause,
            weapon,
            hp,
            shields,
            hp_left,
        } => Kind::Damage(pb::Damage {
            unit: unit(u),
            attacker: unit(attacker),
            credited_player: attacker_player.map(u32::from),
            cause: damage_cause(cause).into(),
            weapon: weapon.map(i32::from),
            hp: points(hp as i32),
            shields: points(shields as i32),
            hp_left: points(hp_left),
        }),
        Event::SpellHit {
            unit: u,
            caster,
            spell: s,
        } => Kind::SpellHit(pb::SpellHit {
            unit: unit(u),
            caster: unit(caster),
            spell: spell(s).into(),
        }),
        Event::SpellCast {
            unit: u,
            spell: s,
            target,
            target_x,
            target_y,
        } => Kind::SpellCast(pb::SpellCast {
            unit: unit(u),
            spell: spell(s).into(),
            target: unit(target),
            at: Some(point(target_x, target_y)),
        }),
        Event::StatusChanged {
            unit: u,
            status: s,
            on,
        } => Kind::StatusChanged(pb::StatusChanged {
            unit: unit(u),
            status: status(s).into(),
            on,
        }),
        Event::OrderChanged {
            unit: u,
            order,
            target,
            target_x,
            target_y,
        } => Kind::OrderChanged(pb::OrderChanged {
            unit: unit(u),
            order: i32::from(order),
            target: unit(target),
            at: Some(point(target_x, target_y)),
        }),
        Event::Research {
            unit: u,
            player,
            tech,
            stage: s,
            supply: used,
        } => Kind::Research(pb::Research {
            unit: unit(u),
            player: u32::from(player),
            tech: i32::from(tech),
            stage: stage(s).into(),
            supply: supply(used),
        }),
        Event::Upgrade {
            unit: u,
            player,
            upgrade,
            level,
            stage: s,
            supply: used,
        } => Kind::Upgrade(pb::Upgrade {
            unit: unit(u),
            player: u32::from(player),
            upgrade: i32::from(upgrade),
            level: u32::from(level),
            stage: stage(s).into(),
            supply: supply(used),
        }),
        Event::ResourcesDelivered {
            unit: u,
            gas,
            amount,
        } => Kind::ResourcesDelivered(pb::ResourcesDelivered {
            unit: unit(u),
            resource: if gas {
                pb::Resource::Gas
            } else {
                pb::Resource::Minerals
            }
            .into(),
            amount: u32::from(amount),
        }),
        Event::Seen { unit: u, by } => Kind::Seen(pb::Seen {
            unit: unit(u),
            by: u32::from(by),
        }),
        Event::VisionChanged { unit: u, seen_by } => Kind::VisionChanged(pb::VisionChanged {
            unit: unit(u),
            seen_by: (0..8).filter(|p| seen_by & (1 << p) != 0).collect(),
        }),
        Event::PlayerLeft { player } => Kind::PlayerLeft(pb::PlayerLeft {
            player: u32::from(player),
        }),
        Event::PlayerResult { player, result } => Kind::PlayerResult(pb::PlayerResultChanged {
            player: u32::from(player),
            result: match result {
                0 => pb::PlayerResult::Playing,
                1 => pb::PlayerResult::Dropped,
                2 => pb::PlayerResult::Defeated,
                _ => pb::PlayerResult::Victorious,
            }
            .into(),
        }),
        Event::Inexact { reason } => Kind::Inexact(pb::Inexact {
            reason: format!("{reason:?}"),
        }),
    })
}

/// A command's message, with the units it acted on.
pub(crate) fn command(c: &ev::CommandEvent, units: Vec<u32>) -> Kind {
    use CommandKind as K;
    let mut m = pb::Command {
        player: u32::from(c.player),
        kind: command_kind(c.kind).into(),
        units,
        at: c.pos.map(|(x, y)| point(x, y)),
        target: unit(c.target),
        unit_type: c.unit_type.map(i32::from),
        order: c.order.map(i32::from),
        queued: c.queued,
        ..pb::Command::default()
    };
    match c.kind {
        // The count of the tags: the units say it.
        K::Select | K::SelectAdd | K::SelectRemove => {}
        K::HotkeyAssign | K::HotkeyRecall | K::HotkeyAdd | K::HotkeyOther => {
            m.hotkey_group = c.value;
        }
        K::CancelTrain => m.queue_slot = c.value,
        K::Research => m.tech = c.value.map(|v| v as i32),
        K::Upgrade => m.upgrade = c.value.map(|v| v as i32),
        _ => m.value = c.value,
    }
    Kind::Command(m)
}

fn action(a: ev::Action) -> pb::refused::Action {
    use pb::refused::Action as A;
    match a {
        ev::Action::Build(t) => A::Build(i32::from(t)),
        ev::Action::Train(t) => A::Train(i32::from(t)),
        ev::Action::Morph(t) => A::Morph(i32::from(t)),
        ev::Action::Land(t) => A::Land(i32::from(t)),
        ev::Action::Research(t) => A::Research(i32::from(t)),
        ev::Action::Upgrade(u) => A::Upgrade(i32::from(u)),
        ev::Action::Use(t) => A::Use(i32::from(t)),
        ev::Action::Order(o) => A::Order(i32::from(o)),
    }
}

/// A spell by the weapon or the tech behind it.
fn spell(s: ev::Spell) -> pb::Spell {
    match s {
        ev::Spell::Weapon(w) => match w {
            0x06 => pb::Spell::SpiderMine,
            0x1e => pb::Spell::YamatoGun,
            0x1f => pb::Spell::NuclearStrike,
            0x20 => pb::Spell::Lockdown,
            0x21 => pb::Spell::EmpShockwave,
            0x22 => pb::Spell::Irradiate,
            0x38 => pb::Spell::Parasite,
            0x39 => pb::Spell::SpawnBroodlings,
            0x3a => pb::Spell::Ensnare,
            0x3b => pb::Spell::DarkSwarm,
            0x3c => pb::Spell::Plague,
            0x3d => pb::Spell::Consume,
            0x53 => pb::Spell::StasisField,
            0x54 => pb::Spell::PsionicStorm,
            0x65 => pb::Spell::DisruptionWeb,
            0x66 => pb::Spell::Restoration,
            0x68 => pb::Spell::CorrosiveAcid,
            0x6b => pb::Spell::OpticalFlare,
            0x6c => pb::Spell::Maelstrom,
            _ => pb::Spell::Unspecified,
        },
        ev::Spell::Tech(t) => match t {
            0x04 => pb::Spell::ScannerSweep,
            0x06 => pb::Spell::DefensiveMatrix,
            0x0c => pb::Spell::Infestation,
            0x14 => pb::Spell::Hallucination,
            0x15 => pb::Spell::Recall,
            0x1b => pb::Spell::MindControl,
            0x1d => pb::Spell::Feedback,
            _ => pb::Spell::Unspecified,
        },
    }
}

const fn cause(c: ev::Cause) -> pb::DeathCause {
    match c {
        ev::Cause::Killed => pb::DeathCause::Killed,
        ev::Cause::Merged => pb::DeathCause::Merged,
        ev::Cause::Consumed => pb::DeathCause::Consumed,
        ev::Cause::Expired => pb::DeathCause::Expired,
        ev::Cause::Spent => pb::DeathCause::Spent,
        ev::Cause::Depleted => pb::DeathCause::Depleted,
        ev::Cause::Removed => pb::DeathCause::Removed,
    }
}

const fn stage(s: ev::Stage) -> pb::Stage {
    match s {
        ev::Stage::Started => pb::Stage::Started,
        ev::Stage::Finished => pb::Stage::Finished,
        ev::Stage::Canceled => pb::Stage::Canceled,
    }
}

const fn phase(p: ev::Phase) -> pb::RefusalPhase {
    match p {
        ev::Phase::Command => pb::RefusalPhase::Command,
        ev::Phase::Arrival => pb::RefusalPhase::Arrival,
        ev::Phase::Order => pb::RefusalPhase::Order,
    }
}

const fn refusal(r: ev::Refusal) -> pb::RefusalReason {
    use ev::Refusal as R;
    use pb::RefusalReason as P;
    match r {
        R::Minerals => P::Minerals,
        R::Gas => P::Gas,
        R::Supply => P::Supply,
        R::Energy => P::Energy,
        R::HitPoints => P::HitPoints,
        R::NoMines => P::NoMines,
        R::NoNuke => P::NoNuke,
        R::Requirements => P::Requirements,
        R::AddOn => P::AddOn,
        R::NotResearched => P::NotResearched,
        R::Researched => P::AlreadyResearched,
        R::InProgress => P::InProgress,
        R::MaxLevel => P::MaxLevel,
        R::Unavailable => P::Unavailable,
        R::Busy => P::Busy,
        R::Incomplete => P::Incomplete,
        R::Disabled => P::Disabled,
        R::Burrowed => P::Burrowed,
        R::Landed => P::Landed,
        R::Lifted => P::Lifted,
        R::Hallucination => P::Hallucination,
        R::WrongUnit => P::WrongUnit,
        R::NotOwned => P::NotOwned,
        R::QueueFull => P::QueueFull,
        R::NoRoom => P::NoRoom,
        R::UnitLimit => P::UnitLimit,
        R::Stuck => P::Stuck,
        R::OutOfRange => P::OutOfRange,
        R::Moved => P::Moved,
        R::InvalidTarget => P::InvalidTarget,
        // The placement test's codes (`construction.md` 1.1.1).
        R::Placement(code) => match code {
            1 => P::InvisibleUnitInTheWay,
            2 => P::TooCloseToResources,
            3 => P::OutsideTheMap,
            4 => P::Blocked,
            5 => P::NoCreep,
            6 => P::NoPower,
            7 => P::Unreachable,
            8 => P::NoGeyser,
            9 => P::NotVisible,
            0xa => P::Unexplored,
            _ => P::Placement,
        },
    }
}

const fn status(s: ev::Status) -> pb::Status {
    use ev::Status as S;
    use pb::Status as P;
    match s {
        S::Burrowed => P::Burrowed,
        S::Cloaked => P::Cloaked,
        S::Loaded => P::Loaded,
        S::Lifted => P::Lifted,
        S::Disabled => P::Disabled,
        S::Hallucination => P::Hallucination,
        S::Stimmed => P::Stimmed,
        S::Stasis => P::Stasis,
        S::Lockdown => P::Lockdown,
        S::Irradiated => P::Irradiated,
        S::Plagued => P::Plagued,
        S::Ensnared => P::Ensnared,
        S::Maelstrom => P::Maelstrom,
        S::DefensiveMatrix => P::DefensiveMatrix,
        S::AcidSpores => P::AcidSpores,
        S::Blinded => P::Blinded,
        S::Parasited => P::Parasited,
    }
}

const fn damage_cause(c: ev::DamageCause) -> pb::DamageCause {
    match c {
        ev::DamageCause::Weapon => pb::DamageCause::Weapon,
        ev::DamageCause::Plague => pb::DamageCause::Plague,
        ev::DamageCause::StimPacks => pb::DamageCause::StimPacks,
        ev::DamageCause::Burning => pb::DamageCause::Burning,
    }
}

const fn command_kind(k: CommandKind) -> pb::CommandKind {
    use CommandKind as K;
    use pb::CommandKind as P;
    match k {
        K::Select => P::Select,
        K::SelectAdd => P::SelectAdd,
        K::SelectRemove => P::SelectRemove,
        K::Build => P::Build,
        K::SharedVision => P::SharedVision,
        K::Alliance => P::Alliance,
        K::GameSpeed => P::GameSpeed,
        K::Cheat => P::Cheat,
        K::HotkeyAssign => P::HotkeyAssign,
        K::HotkeyRecall => P::HotkeyRecall,
        K::HotkeyAdd => P::HotkeyAdd,
        K::HotkeyOther => P::HotkeyOther,
        K::RightClick => P::RightClick,
        K::TargetedOrder => P::TargetedOrder,
        K::CancelConstruction => P::CancelConstruction,
        K::CancelMorph => P::CancelMorph,
        K::Stop => P::Stop,
        K::CarrierStop => P::CarrierStop,
        K::ReaverStop => P::ReaverStop,
        K::OrderNothing => P::OrderNothing,
        K::ReturnCargo => P::ReturnCargo,
        K::Train => P::Train,
        K::CancelTrain => P::CancelTrain,
        K::Cloak => P::Cloak,
        K::Decloak => P::Decloak,
        K::UnitMorph => P::UnitMorph,
        K::Unsiege => P::Unsiege,
        K::Siege => P::Siege,
        K::TrainFighter => P::TrainFighter,
        K::UnloadAll => P::UnloadAll,
        K::Unload => P::Unload,
        K::MergeArchon => P::MergeArchon,
        K::HoldPosition => P::HoldPosition,
        K::Burrow => P::Burrow,
        K::Unburrow => P::Unburrow,
        K::CancelNuke => P::CancelNuke,
        K::LiftOff => P::LiftOff,
        K::Research => P::Research,
        K::CancelResearch => P::CancelResearch,
        K::Upgrade => P::Upgrade,
        K::CancelUpgrade => P::CancelUpgrade,
        K::CancelAddon => P::CancelAddon,
        K::BuildingMorph => P::BuildingMorph,
        K::Stim => P::Stim,
        K::LeaveGame => P::LeaveGame,
        K::MergeDarkArchon => P::MergeDarkArchon,
        K::NoEffect => P::NoEffect,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use broodling_rules::generated::{orders, techdata, units, upgrades, weapons};

    /// The schema's types are the game's own ids: every row of each table has a name, and no
    /// name is past the table.
    #[test]
    fn the_schema_names_every_id_of_the_game() {
        fn named<T: TryFrom<i32>>(count: usize) -> bool {
            let count = count as i32;
            (0..count).all(|id| T::try_from(id).is_ok()) && T::try_from(count).is_err()
        }
        assert!(named::<pb::UnitType>(units::COUNT));
        assert!(named::<pb::WeaponType>(weapons::COUNT));
        assert!(named::<pb::TechType>(techdata::COUNT));
        assert!(named::<pb::UpgradeType>(upgrades::COUNT));
        assert!(named::<pb::OrderType>(orders::COUNT));
    }
}
