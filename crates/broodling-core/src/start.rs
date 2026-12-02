//! Starting a game (`game-start.md` 2, 3): from a [`GameSetup`] to the state the real game calls
//! "init", after `init_game` and before the two early object steps.
//!
//! A game is started unless `StartError` names why not (`docs/spec/refusals.md`). Everything
//! from the reseed on is simulated in the game's order, since that order fixes the draws: the
//! cursor marker, the map's `THG2` and `UNIT` sections (`map.rs`), then each player's starting
//! units, players 7 down to 0.

mod map;
pub(crate) use map::UnitProperties;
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
use crate::setup::{GameSetup, player_kind, race, starting_units, victory};
use crate::sprite::sprite_flags;
use crate::terrain::{MapTiles, Terrain, TerrainError};
use crate::world::World;
use broodling_rules::generated::units;
use broodling_rules::{SpriteId, UnitId};
use std::sync::Arc;

/// Why a setup cannot be started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartError {
    /// The template hands the game to the map's settings (`game_uses_map_settings`), which run
    /// the map's own sections and triggers.
    MapSettings,
    /// A victory condition not built: Capture the Flag (4), Greed (3) or Slaughter (6) with a
    /// target that names no file, or a value above 7.
    VictoryCondition(u8),
    /// Map default starting units without the map's settings: the map's own units are placed
    /// (`read_chk_unit_section`), which only the melee filter is built for.
    MapUnits,
    /// A slot of type 5 ("computer controlled"), which nothing here models.
    ComputerPlayer(u8),
    /// A computer player in a live game: the live driver does not run the computer AI yet.
    LiveComputer(u8),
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
            Self::MapSettings => write!(f, "the game template uses the map's settings"),
            Self::VictoryCondition(v) => write!(f, "victory condition {v} is not built"),
            Self::MapUnits => write!(f, "the game template places the map's own units"),
            Self::ComputerPlayer(p) => write!(f, "player {p} is a computer-controlled slot"),
            Self::LiveComputer(p) => {
                write!(
                    f,
                    "player {p} is a computer, which a live game does not run yet"
                )
            }
            Self::Race { player, race } => write!(f, "player {player} has unresolved race {race}"),
            Self::Terrain(e) => write!(f, "map terrain: {e}"),
            Self::Refused(why) => write!(f, "refused: {why}"),
        }
    }
}

impl std::error::Error for StartError {}

/// `is_top_vs_bottom_game`: the template's game type is 0x0F. Top vs Bottom is
/// melee with team alliances and shared vision (`reset_trigger_alliance_matrix`). Shared control
/// (`is_team_game`, the binary's name for it) needs `is_multiplayer`, which stock
/// playback does not set, so there such a replay starts one base per human slot and plays every
/// slot as its own player (`game-start.md` 3.1 step 5); ShieldBattery playback starts one base
/// per team.
const TOP_VS_BOTTOM: u16 = 0x0f;
/// The move-order cursor marker, the first sprite a game creates.
const CURSOR_MARKER: SpriteId = SpriteId(0x13e);

const LARVA: UnitId = UnitId(0x23);
const MELEE_TRG: &str = "melee.trg";

/// The records a game that does not use the map's settings distributes: its victory file's, or
/// Melee.trg's where it loads none (its lists are then empty, so none is referred to).
pub(crate) fn victory_program(t: &crate::setup::GameTemplate) -> crate::triggers::program::Program {
    use crate::triggers::program;
    match victory_file(t.victory_condition, t.sub_type_value) {
        Ok(Some(name)) if name != MELEE_TRG => {
            program::trg_program(broodling_rules::trg::file(name).expect("a baked file"))
        }
        _ => program::melee_program(),
    }
}

/// The victory file `initialize_game_victory_triggers` loads for a game that does
/// not use the map's settings (`game-start.md` 2.2): Melee.trg for Melee and One on One, one of
/// four Greed and four Slaughter files by the template's u32 at +4, Sudden Death's, none for map
/// default and High Score. `Err` for what is not built: Capture the Flag; Greed or Slaughter with
/// another value, where the game loads nothing and its caller's use of the failure is unread;
/// and a value above 7, which loads nothing.
fn victory_file(v: u8, value: u32) -> Result<Option<&'static str>, ()> {
    Ok(Some(match (v, value) {
        (victory::MELEE | victory::ONE_ON_ONE, _) => MELEE_TRG,
        (victory::RESOURCES, 2500) => "greed2500.trg",
        (victory::RESOURCES, 5000) => "greed5000.trg",
        (victory::RESOURCES, 7500) => "greed7500.trg",
        (victory::RESOURCES, 10000) => "greed10000.trg",
        (victory::SLAUGHTER, 15) => "slaughter15.trg",
        (victory::SLAUGHTER, 30) => "slaughter30.trg",
        (victory::SLAUGHTER, 45) => "slaughter45.trg",
        (victory::SLAUGHTER, 60) => "slaughter60.trg",
        (victory::SUDDEN_DEATH, _) => "suddendeath.trg",
        (victory::RESOURCES | victory::SLAUGHTER | victory::CAPTURE_THE_FLAG, _) => {
            return Err(());
        }
        // Loads nothing in the game too (`game-start.md` 2.2), not yet witnessed.
        (8.., _) => return Err(()),
        _ => return Ok(None),
    }))
}

impl Game {
    /// Run `game-start.md` 2 from the reseed through map initialisation and the starting units,
    /// ending where the real game's "init" state is taken.
    pub fn start(setup: &GameSetup) -> Result<Self, StartError> {
        let template = &setup.template;
        // A game that uses map settings runs whatever its type, from the map's own settings.
        match &setup.ums {
            Some(u) => {
                if let Some(e) = ums::refusal(u) {
                    return Err(e);
                }
            }
            None if template.uses_map_settings() => return Err(StartError::MapSettings),
            None => {
                let v = template.victory_condition;
                if victory_file(v, template.sub_type_value).is_err() {
                    return Err(StartError::VictoryCondition(v));
                }
                if template.starting_units == starting_units::MAP_DEFAULT {
                    return Err(StartError::MapUnits);
                }
            }
        }
        for (i, p) in setup.players.iter().enumerate().take(8) {
            // A slot type 5 is not a computer to the AI (it starts nothing for it), and nothing
            // says what else the game does with one.
            if p.kind == player_kind::COMPUTER_CONTROLLED {
                return Err(StartError::ComputerPlayer(i as u8));
            }
            if matches!(p.kind, player_kind::HUMAN | player_kind::COMPUTER)
                && p.race > race::PROTOSS
            {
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
        g.alliances_allowed = template.alliances_allowed();
        g.searcher = Some(Box::new(crate::path::Searcher::new(&terrain)));
        g.world = World::new(Arc::new(terrain));
        // Map load flags the pylon refresh (`game-start.md` 3.1).
        g.pylon_refresh = true;
        g.players = Players::from_setup(&setup.players, template.starting_minerals());
        // Every computer is allied for victory with every other, whatever their forces, in
        // melee and Use Map Settings alike (`ai-5105`, `aiaudit-2317`; the writer is not read).
        for a in 0..8 {
            for b in 0..8 {
                let k = &g.players.kinds;
                if a != b && k[a] == player_kind::COMPUTER && k[b] == player_kind::COMPUTER {
                    g.players.alliances[a][b] = 2;
                }
            }
        }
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
                        template.num_teams,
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
        if template.game_type == TOP_VS_BOTTOM {
            g.players.ally_forces(&setup.players);
        }
        g.init_game_map(setup);
        g.start_computer_ai(setup);
        match &setup.ums {
            Some(u) => {
                g.distribute_map_triggers(u);
                if let Some(e) = g.viewer_wait_refusal(setup.multiplayer) {
                    return Err(e);
                }
            }
            None => match victory_file(template.victory_condition, template.sub_type_value) {
                Ok(Some(MELEE_TRG)) => g.initialize_melee_triggers(),
                Ok(Some(file)) => g.initialize_victory_triggers(file),
                _ => {}
            },
        }
        Ok(g)
    }

    /// `init_game_map` (`map-init.md` 3.2) from the pools on.
    fn init_game_map(&mut self, setup: &GameSetup) {
        self.initialize_ai_state(setup);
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
            let teams = if setup.template.game_type == TOP_VS_BOTTOM {
                2
            } else {
                setup.template.num_teams
            };
            self.create_shared_control_starting_units(teams, setup.template.starting_units);
        } else {
            let user_select = ums.map(|u| u.user_select);
            self.create_starting_units(setup.template.starting_units, user_select);
        }
        // `rebuild_ai_pathing_state`: the region arrays are already the map's length; the
        // resource area table is kept only for the computer AI, the resource bytes always.
        let areas = self.rebuild_resource_areas();
        if let Some(ai) = self.ai.as_deref_mut() {
            ai.resource_areas = crate::ai::AreaTable::new(areas);
        }
    }

    /// `create_starting_units`: players 7 down to 0 whose slot is human or
    /// computer, as the
    /// template's starting units say: workers, or workers and a centre (with an Overlord for
    /// Zerg), or for map default nothing. A game that uses map settings gives workers and a
    /// centre to the slots whose race the user picks.
    fn create_starting_units(&mut self, template_mode: u8, user_select: Option<[bool; 8]>) {
        for player in (0..8u8).rev() {
            let p = usize::from(player);
            if !matches!(
                self.players.kinds[p],
                player_kind::HUMAN | player_kind::COMPUTER
            ) {
                continue;
            }
            let mode = if user_select.is_some_and(|u| u[p]) {
                starting_units::WORKERS_AND_CENTER
            } else {
                template_mode
            };
            if !matches!(
                mode,
                starting_units::WORKERS | starting_units::WORKERS_AND_CENTER
            ) {
                continue;
            }
            let r = self.players.races[p];
            if mode == starting_units::WORKERS_AND_CENTER {
                self.create_starting_main_building(player, r);
                if r == race::ZERG {
                    self.create_starting_overlord(player);
                }
            }
            let start = self.start_locations[p];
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
