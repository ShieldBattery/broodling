//! Starting a game (`game-start.md` 2, 3): from a [`GameSetup`] to the state the real game calls
//! "init", after `init_game` and before the two early object steps.
//!
//! Only melee-family games with human players are started. Everything from the reseed on is
//! simulated in the game's order, since that order fixes the draws: the cursor marker, the
//! map's `THG2` and `UNIT` sections (`map.rs`), then each player's starting units, players 7
//! down to 0.

mod map;
mod shared_control;
#[cfg(test)]
pub(crate) mod tests;
mod ums;

use crate::creep::{requires_creep, spreads_creep};
use crate::game::{Game, GameConfig};
use crate::geom::Point;
use crate::list::Slot;
use crate::placement::start_footprint;
use crate::players::Players;
use crate::ruleset::Ruleset;
use crate::setup::{GameSetup, player_kind, race};
use crate::sprite::sprite_flags;
use crate::terrain::{MapTiles, Terrain, TerrainError};
use crate::world::World;
use broodling_rules::generated::units;
use broodling_rules::{SpriteId, UnitId};
use std::sync::Arc;

/// Why a setup cannot be started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartError {
    /// Only Melee (2), Free For All (3), One on One (4), Team Melee (11), Team Free For All (12)
    /// and Top vs Bottom (15) are started; other game types run other map sections or trigger
    /// files.
    GameType(u16),
    /// A computer player needs the AI, which does not exist yet.
    ComputerPlayer(u8),
    /// A human slot whose race is not Zerg, Terran or Protoss (random must be resolved first).
    Race {
        player: u8,
        race: u8,
    },
    Terrain(TerrainError),
    /// A game the engine does not start, with why (`map-settings.md` 5).
    Refused(&'static str),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GameType(t) => write!(f, "game type {t} is not a melee game"),
            Self::ComputerPlayer(p) => write!(f, "player {p} is a computer player"),
            Self::Race { player, race } => write!(f, "player {player} has unresolved race {race}"),
            Self::Terrain(e) => write!(f, "map terrain: {e}"),
            Self::Refused(why) => write!(f, "refused: {why}"),
        }
    }
}

impl std::error::Error for StartError {}

/// The game types a replay plays as melee: Melee, Free For All, One on One, Top vs Bottom (melee
/// with team alliances and shared vision, `reset_trigger_alliance_matrix`), and the shared
/// control types, Team Melee and Team Free For All. Shared control (`is_team_game`,
///the binary's name for it) needs `is_multiplayer`, which stock playback does not
/// set, so there such a replay starts one base per human slot and plays every slot as its own
/// player (`game-start.md` 3.1 step 5); ShieldBattery playback starts one base per team.
const MELEE_TYPES: [u16; 6] = [2, 3, 4, TEAM_MELEE, TEAM_FREE_FOR_ALL, TOP_VS_BOTTOM];
const TEAM_MELEE: u16 = 0x0b;
const TEAM_FREE_FOR_ALL: u16 = 0x0c;
/// `is_top_vs_bottom_game`: the template's game type is 0x0F.
const TOP_VS_BOTTOM: u16 = 0x0f;
/// The move-order cursor marker, the first sprite a game creates.
const CURSOR_MARKER: SpriteId = SpriteId(0x13e);

const LARVA: UnitId = UnitId(0x23);

impl Game {
    /// Run `game-start.md` 2 from the reseed through map initialisation and the starting units,
    /// ending where the real game's "init" state is taken.
    pub fn start(setup: &GameSetup) -> Result<Self, StartError> {
        // A game that uses map settings runs whatever its type; any other type must be melee.
        if setup.ums.is_none() && !MELEE_TYPES.contains(&setup.game_type) {
            return Err(StartError::GameType(setup.game_type));
        }
        if let Some(e) = setup
            .ums
            .as_ref()
            .and_then(|u| ums::refusal(u, setup.multiplayer))
        {
            return Err(e);
        }
        for (i, p) in setup.players.iter().enumerate().take(8) {
            if p.kind == player_kind::COMPUTER || p.kind == player_kind::COMPUTER_CONTROLLED {
                return Err(StartError::ComputerPlayer(i as u8));
            }
            if p.kind == player_kind::HUMAN && p.race > race::PROTOSS {
                return Err(StartError::Race {
                    player: i as u8,
                    race: p.race,
                });
            }
        }
        let terrain = Terrain::build(&MapTiles::from(&setup.map)).map_err(StartError::Terrain)?;
        let mut g = Self::new(GameConfig {
            limits: setup.limits,
            map_tiles: (setup.map.width, setup.map.height),
            tileset: setup.map.tileset,
            // Seeded, and seeded again after player set-up with the same seed (2 step 5): a
            // replay's players are resolved, so nothing between the two draws.
            seed: setup.seed,
            brood_war: true,
        });
        g.ruleset = Ruleset::resolve(setup.source);
        g.alliances_allowed = setup.alliances_allowed;
        g.searcher = Some(Box::new(crate::path::Searcher::new(&terrain)));
        g.world = World::new(Arc::new(terrain));
        // Map load flags the pylon refresh (`game-start.md` 3.1).
        g.pylon_refresh = true;
        g.players = Players::from_setup(&setup.players, setup.starting_minerals);
        g.play = crate::setup::Play::of(setup);
        g.rules_overrides.clone_from(&setup.rules_overrides);
        // `cache_initial_player_types_and_races`: the header's races; a team
        // game's lobby races and main players, which the header does not hold, come with the
        // setup (ShieldBattery's `Sbat`) and are written where ShieldBattery writes them, before
        // `init_unit_data` (`live-vs-replay.md` 4.1).
        for (dst, p) in g
            .shared_control
            .starting_races
            .iter_mut()
            .zip(&setup.players)
        {
            *dst = p.race;
        }
        if let Some(sc) = setup.shared_control {
            g.shared_control.main_players = sc.main_players;
            g.shared_control.starting_races = sc.starting_races;
        }
        if g.play.shared_control() {
            match setup.shared_control {
                // ShieldBattery's team init recomputes the supply maxima (B5).
                Some(t) => {
                    g.players.supply_max = shared_control::supply_max(
                        setup.num_teams,
                        t.main_players,
                        t.starting_races,
                    );
                }
                None => g.mark_inexact(crate::game::Inexact::Unsupported(
                    "a shared control game without its main players",
                )),
            }
        }
        if let Some(u) = &setup.ums {
            g.apply_ums_player_tables(u);
            g.apply_ums_alliances(u);
        }
        if setup.game_type == TOP_VS_BOTTOM {
            g.players.ally_forces(&setup.players);
        }
        g.init_game_map(setup);
        match &setup.ums {
            Some(u) => g.distribute_map_triggers(u.triggers.clone()),
            None => g.initialize_melee_triggers(),
        }
        Ok(g)
    }

    /// `init_game_map` (`map-init.md` 3.2) from the pools on.
    fn init_game_map(&mut self, setup: &GameSetup) {
        // `init_lone_and_fow_sprite_free_lists` creates the cursor marker right after the
        // sprite and image pools, and hides it.
        if let Some(marker) = self.create_lone_sprite(CURSOR_MARKER, 0, 0, 0) {
            self.sprites[marker].flags |= sprite_flags::HIDDEN;
            self.set_sprite_visibility(marker, 0);
        }
        let ums = setup.ums.as_deref();
        self.load_doodads(&setup.map.doodads, ums.is_some());
        if let Some(u) = ums {
            self.apply_fog_mask(&u.mask);
        }
        self.load_map_units(&setup.map, ums);
        // `initialize_starting_units_and_camera`.
        if self.play.shared_control() {
            // `get_team_game_team_count`: Top vs Bottom counts two teams.
            let teams = if setup.game_type == TOP_VS_BOTTOM {
                2
            } else {
                setup.num_teams
            };
            self.create_shared_control_starting_units(teams);
        } else {
            self.create_starting_units(ums.map(|u| u.user_select));
        }
        // `rebuild_ai_pathing_state`: only the resource bytes outlive it in a game without
        // computer players.
        self.rebuild_resource_areas();
    }

    /// `create_starting_units`: players 7 down to 0 whose slot is human. A game
    /// that uses map settings creates none, except for the slots whose race the user picks.
    fn create_starting_units(&mut self, user_select: Option<[bool; 8]>) {
        for player in (0..8u8).rev() {
            let p = usize::from(player);
            if self.players.kinds[p] != player_kind::HUMAN {
                continue;
            }
            if user_select.is_some_and(|u| !u[p]) {
                continue;
            }
            let r = self.players.races[p];
            self.create_starting_main_building(player, r);
            let start = self.start_locations[p];
            if r == race::ZERG {
                self.create_starting_overlord(player);
            }
            let worker = match r {
                race::ZERG => UnitId(0x29),
                race::TERRAN => UnitId(0x07),
                _ => UnitId(0x40),
            };
            for _ in 0..4 {
                if let Some(u) = self.create_unit(worker, start.x, start.y, player) {
                    // A failed placement is ignored: the worker stays hidden.
                    self.finish_unit(u);
                }
            }
        }
    }

    /// `create_starting_main_building` (placement.md 1.9).
    fn create_starting_main_building(&mut self, player: u8, r: u8) {
        let id = match r {
            race::ZERG => UnitId(0x83),
            race::TERRAN => UnitId(0x6a),
            _ => UnitId(0x9a),
        };
        let [pw, ph] = units::PLACEBOX_SIZE[id.index()];
        let start = self.start_locations[usize::from(player)];
        let (rect, pos) = start_footprint(pw, ph, start.x, start.y);
        let mut found = self.query.take();
        self.finder.area_query(rect, &mut found);
        for &u in &found {
            self.kill_without_death_animation(u);
        }
        found.clear();
        self.query.give(found);
        let Some(building) = self.create_unit(id, pos.x, pos.y, player) else {
            return;
        };
        self.finish_unit(building);
        if spreads_creep(id, true) || requires_creep(id) {
            self.initialize_unit_creep(building);
            for _ in 0..2 {
                self.spawn_starting_larva(building);
            }
        }
    }

    /// `initialize_unit_creep_spread` (creep.md 3.3) for a unit at its position.
    pub(crate) fn initialize_unit_creep(&mut self, unit: Slot) {
        let id = self.units[unit].unit_id;
        let pos = self.units[unit].flingy.position;
        self.with_creep(|creep, rng| {
            creep.initialize_unit_creep_spread(rng, id, pos.x.into(), pos.y.into());
        });
    }

    /// `try_spawn_starting_larva` (placement.md 1.7).
    fn spawn_starting_larva(&mut self, hatchery: Slot) {
        let Some(pos) = self.larva_spawn_position(hatchery) else {
            return;
        };
        let player = self.units[hatchery].player;
        let Some(larva) = self.create_unit(LARVA, pos.x, pos.y, player) else {
            return;
        };
        self.complete_unit_without_placement(larva);
        self.units[larva].connected = hatchery;
        // `larva_set_parent_edge`: the side of the hatchery the larva is on.
        let b = self.unit_box(hatchery);
        let (x, y) = (i32::from(pos.x), i32::from(pos.y));
        self.units[larva].order_state = if x < b.left {
            0
        } else if y < b.top {
            1
        } else if x > b.right {
            2
        } else {
            3
        };
    }

    /// The start location of a player slot.
    pub fn start_location(&self, player: u8) -> Point {
        self.start_locations[usize::from(player)]
    }
}
