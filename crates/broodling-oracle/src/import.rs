//! From a real game's state to the engine's: a [`Snapshot`] (plus the replay's setup) turned
//! into the core's plain [`StateImage`], which `Game::import` builds a game from.
//!
//! Every synced piece of the snapshot has a place in the image. Unsynced state is left out by
//! the snapshot's own rules (`snapshot::unsynced`): fog sprites and what they own, health-bar and
//! selection-circle images, the local flag bits, rendering fields.

pub(crate) mod objects;
pub(crate) mod tables;

use crate::snapshot::{Point, Snapshot, Target};
use broodling_core::flingy::Target as CoreTarget;
use broodling_core::geom::Point as CorePoint;
use broodling_core::import::{StateImage, UnitListsImage};
use broodling_core::list::Slot;

/// Why a snapshot cannot be described to the engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvertError(pub String);

impl std::fmt::Display for ConvertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConvertError {}

pub(crate) fn point(p: Point) -> CorePoint {
    CorePoint { x: p.x, y: p.y }
}

pub(crate) fn slot(s: Option<usize>) -> Slot {
    s.map_or(Slot::NONE, Slot::new)
}

pub(crate) fn target(t: Target) -> CoreTarget {
    CoreTarget {
        pos: point(t.pos),
        unit: slot(t.unit),
    }
}

/// The engine's iscript context from a dump's.
fn iscript_context(c: crate::snapshot::IscriptContext) -> broodling_core::game::IscriptContext {
    use crate::snapshot::FlingyContext;
    use broodling_core::game::FlingyRef;
    broodling_core::game::IscriptContext {
        unit: slot(c.unit),
        flingy: match c.flingy {
            FlingyContext::None => FlingyRef::None,
            FlingyContext::Unit(u) => FlingyRef::Unit(Slot::new(u)),
            FlingyContext::Bullet(b) => FlingyRef::Bullet(Slot::new(b)),
        },
        bullet: slot(c.bullet),
    }
}

fn slots(v: &[usize]) -> Vec<Slot> {
    v.iter().copied().map(Slot::new).collect()
}

/// The engine-side description of a snapshot's state.
pub fn state_image(snap: &Snapshot) -> Result<StateImage, ConvertError> {
    let sprites = objects::Sprites::new(snap)?;
    let l = &snap.unit_lists;
    let lists = UnitListsImage {
        active: slots(&l.active),
        hidden: slots(&l.hidden),
        dying: slots(&l.dying),
        revealers: slots(&l.revealers),
        free: slots(&l.free),
        players: core::array::from_fn(|p| slots(&l.players[p])),
        invisible: slots(&snap.misc.invisible),
        pylons: slots(&snap.misc.pylons),
    };
    let lone_sprites = snap
        .lone_sprites
        .iter()
        .map(|s| sprites.index(s.sprite))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|s| s.index())
        .collect();
    Ok(StateImage {
        frame: snap.frame,
        rng_seed: snap.rng_seed,
        rng_draws: (snap.rng_words[2], [snap.rng_words[4], snap.rng_words[5]]),
        game_seed: snap.rng_words[1],
        countdowns: tables::countdowns(snap),
        units: objects::units(snap, &sprites)?,
        lists,
        lone_sprites,
        bullets: objects::bullets(snap, &sprites)?,
        paths: objects::paths(snap)?,
        finder: objects::finder(snap),
        tiles: tables::tiles(snap),
        players: tables::players(snap)?,
        selections: tables::selections(snap)?,
        triggers: tables::triggers(snap)?,
        scripts: snap.ai.scripts.clone(),
        ai: snap.ai.state.clone(),
        repulse: snap.misc.repulse.clone(),
        lurker_ring: tables::lurker_ring(snap),
        receding: tables::receding(snap),
        start_locations: snap.game.start_positions.map(point),
        pylon_refresh: snap.misc.pylon_refresh != 0,
        fog_sprites_possible: !snap.fow_sprites.is_empty(),
        pathing_exempt: slot(snap.misc.pathing_ignored_unit),
        // A dump without the context takes the state the unit and bullet walks leave when
        // nothing ran after them: no context at all.
        context: snap
            .misc
            .iscript_context
            .map(iscript_context)
            .unwrap_or_default(),
        shared_control: broodling_core::game::SharedControlState {
            main_players: snap.game.team_game_main_player,
            starting_races: snap.game.starting_races,
        },
        live: broodling_core::live::LiveState {
            pauses_remaining: snap.game.pauses_remaining,
            is_paused: snap.misc.is_paused,
            active_net_players: snap.game.active_net_players,
        },
        held: tables::held(snap),
        sprites: sprites.images,
    })
}
