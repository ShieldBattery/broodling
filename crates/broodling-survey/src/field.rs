//! One base in play: a game holding the map's neutral units, a town hall at the base and its
//! workers, with the commands given to them.
//!
//! The game is made the way the scenario replays are (`docs/scenarios.md`): a Use Map Settings
//! map with the units placed, written as a replay and loaded. So a field's game is one the
//! real client can play, and [`Field::replay`] writes it out with the commands the survey gave,
//! to watch there or to capture.

use std::sync::Arc;

use broodling_core::Game;
use broodling_core::command::{Command, PlayerCommand, Point};
use broodling_core::list::Slot;
use broodling_core::unit_pool::UnitTag;
use broodling_rules::UnitId;
use broodling_rules::generated::units;
use broodling_scenario::scenario::{self, CommandSpec, Scenario, Target, UnitSpec};

use crate::map::{Base, GEYSER, SurveyError, SurveyMap, distance_squared, is_mineral_field};

/// The player the survey plays as.
const PLAYER: u8 = 0;
/// No fog type: a target given by unit.
const NO_FOW: UnitId = UnitId(0xe4);
/// The most commands one frame is given, so that a frame's batch stays within the 255 bytes a
/// replay record holds and the written replay runs each on the frame the survey did.
pub const ACTIONS_PER_FRAME: usize = 8;

/// A race, by the game's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Race {
    Zerg,
    Terran,
    Protoss,
}

impl Race {
    pub const ALL: [Self; 3] = [Self::Terran, Self::Protoss, Self::Zerg];

    /// The game's race id.
    pub const fn id(self) -> u8 {
        match self {
            Self::Zerg => 0,
            Self::Terran => 1,
            Self::Protoss => 2,
        }
    }

    /// The worker's unit type.
    pub const fn worker(self) -> u16 {
        match self {
            Self::Zerg => 0x29,
            Self::Terran => 0x07,
            Self::Protoss => 0x40,
        }
    }

    /// The town hall's unit type.
    pub const fn depot(self) -> u16 {
        match self {
            Self::Zerg => 0x83,
            Self::Terran => 0x6a,
            Self::Protoss => 0x9a,
        }
    }

    /// The gas building's unit type.
    pub const fn gas_building(self) -> u16 {
        match self {
            Self::Zerg => 0x95,
            Self::Terran => 0x6e,
            Self::Protoss => 0x9d,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Zerg => "Zerg",
            Self::Terran => "Terran",
            Self::Protoss => "Protoss",
        }
    }
}

/// A command the survey gives one worker. Each is the worker selected, then the command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Right click on a patch (an index into [`Cast::patches`]).
    Gather { worker: u16, patch: u16 },
    /// Right click on a gas building (an index into [`Cast::gas`]).
    GatherGas { worker: u16, gas: u16 },
    /// Return Cargo.
    Return { worker: u16 },
    /// Right click on the ground at a point, in pixels: a move there.
    Move { worker: u16, to: (u16, u16) },
}

impl Action {
    pub const fn worker(self) -> u16 {
        match self {
            Self::Gather { worker, .. }
            | Self::GatherGas { worker, .. }
            | Self::Return { worker }
            | Self::Move { worker, .. } => worker,
        }
    }
}

/// The units of a field, by their slots in its game.
#[derive(Clone, Debug)]
pub struct Cast {
    pub workers: Vec<Slot>,
    pub depot: Slot,
    /// The base's mineral fields, in the base's order.
    pub patches: Vec<Slot>,
    /// Each patch's name in the scenario.
    patch_names: Vec<String>,
    /// The player's gas buildings on the base's geysers, in the base's order: none unless the
    /// field was made with them.
    pub gas: Vec<Slot>,
    gas_names: Vec<String>,
}

impl Cast {
    /// The index of the patch in `slot`, if it is one of the base's.
    pub fn patch_of(&self, slot: Slot) -> Option<u16> {
        self.patches
            .iter()
            .position(|&p| p == slot)
            .map(|i| i as u16)
    }

    /// The game's commands for `actions`, in order.
    pub fn commands(&self, game: &Game, actions: &[Action]) -> Vec<PlayerCommand> {
        let command = |command| PlayerCommand {
            player: PLAYER,
            command,
        };
        let tag = |slot: Slot| game.units.pool.tag_of(slot);
        let mut out = Vec::with_capacity(actions.len() * 2);
        for a in actions {
            out.push(command(Command::Select {
                tags: vec![tag(self.workers[usize::from(a.worker())])],
            }));
            let right_click = |slot: Slot| {
                let p = game.units[slot].flingy.position;
                Command::RightClick {
                    pos: Point { x: p.x, y: p.y },
                    target: tag(slot),
                    fow_type: NO_FOW,
                    queued: false,
                }
            };
            out.push(command(match *a {
                Action::Gather { patch, .. } => right_click(self.patches[usize::from(patch)]),
                Action::GatherGas { gas, .. } => right_click(self.gas[usize::from(gas)]),
                Action::Return { .. } => Command::ReturnCargo { queued: false },
                Action::Move { to, .. } => Command::RightClick {
                    pos: Point {
                        x: to.0 as i16,
                        y: to.1 as i16,
                    },
                    target: UnitTag::from_raw(0),
                    fow_type: NO_FOW,
                    queued: false,
                },
            }));
        }
        out
    }

    /// Steps `game` one frame with `actions` given first.
    pub fn step(&self, game: &mut Game, actions: &[Action]) {
        assert!(
            actions.len() <= ACTIONS_PER_FRAME,
            "too many commands for one frame"
        );
        if actions.is_empty() {
            game.step_frame(&[]);
        } else {
            game.step_frame(&self.commands(game, actions));
        }
    }
}

/// The commands of `plan` for the frame counter `frame`, in the plan's order.
pub fn due(plan: &[(u32, Action)], frame: u32) -> Vec<Action> {
    plan.iter()
        .filter(|&&(f, _)| f == frame)
        .map(|&(_, a)| a)
        .collect()
}

/// A base in play.
#[derive(Clone, Debug)]
pub struct Field {
    pub game: Game,
    pub cast: Cast,
    /// Every command given, with the frame counter it was given at.
    log: Vec<(u32, Action)>,
    /// The commands still to give, each with the frame counter to give it at.
    plan: Vec<(u32, Action)>,
    /// The game's description, without its commands.
    scenario: Scenario,
}

/// A unit type's collision box around a center, grown by `pad`: left, top, right, bottom.
pub(crate) fn unit_box(unit_type: u16, x: i32, y: i32, pad: i32) -> [i32; 4] {
    let b = units::BOUNDS[usize::from(unit_type)];
    [
        x - i32::from(b[0]) - pad,
        y - i32::from(b[1]) - pad,
        x + i32::from(b[2]) + pad,
        y + i32::from(b[3]) + pad,
    ]
}

/// How many times a field's game is started to find spots the game leaves the workers on.
const PLACEMENT_TRIES: usize = 8;

/// The unit of a type `unit_type` accepts that `owner` has standing exactly at `pos`.
fn unit_at(
    game: &Game,
    unit_type: &dyn Fn(u16) -> bool,
    owner: u8,
    pos: (u16, u16),
) -> Option<Slot> {
    let u = &game.units;
    u.walk(u.active).find(|&slot| {
        let r = &u[slot];
        let p = r.flingy.position;
        unit_type(r.unit_id.0) && r.player == owner && (p.x as u16, p.y as u16) == pos
    })
}

fn boxes_touch(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

impl SurveyMap {
    /// Open ground for `count` workers around `base`'s town hall, nearest first: tile centers
    /// where a worker's box is on walkable ground and clear of every unit placed, less the
    /// spots in `refused`.
    fn worker_spots(
        &self,
        base: &Base,
        race: Race,
        count: usize,
        placed: &[[i32; 4]],
        refused: &[(u16, u16)],
    ) -> Result<Vec<(u16, u16)>, SurveyError> {
        const REACH: i32 = 12 * 32;
        let (w, h) = (
            i32::from(self.setup.width) * 32,
            i32::from(self.setup.height) * 32,
        );
        let (bx, by) = (i32::from(base.depot.0), i32::from(base.depot.1));
        let mut spots = Vec::new();
        for y in (16..h).step_by(32).filter(|y| (y - by).abs() <= REACH) {
            for x in (16..w).step_by(32).filter(|x| (x - bx).abs() <= REACH) {
                let b = unit_box(race.worker(), x, y, 2);
                if b[0] < 0 || b[1] < 0 || b[2] >= w || b[3] >= h {
                    continue;
                }
                let walkable = [
                    (b[0], b[1]),
                    (b[2], b[1]),
                    (b[0], b[3]),
                    (b[2], b[3]),
                    (x, y),
                ]
                .iter()
                .all(|&(px, py)| self.terrain.is_walkable(px as u16, py as u16));
                let open = !refused.contains(&(x as u16, y as u16))
                    && !placed.iter().any(|p| boxes_touch(b, *p));
                if walkable && open {
                    let d = distance_squared(base.depot, (x as u16, y as u16));
                    spots.push((d, x as u16, y as u16));
                }
            }
        }
        spots.sort_unstable();
        if spots.len() < count {
            return Err(SurveyError::Field(format!(
                "open ground for only {} of {count} workers around ({}, {})",
                spots.len(),
                base.depot.0,
                base.depot.1
            )));
        }
        Ok(spots
            .into_iter()
            .take(count)
            .map(|(_, x, y)| (x, y))
            .collect())
    }

    /// `base` put in play for `race` with `workers` workers standing by its town hall, the game
    /// stepped to where its first frame's commands run.
    pub fn field(
        &self,
        base: &Base,
        race: Race,
        workers: usize,
        seed: u32,
    ) -> Result<Field, SurveyError> {
        self.field_of(base, race, workers, seed, false)
    }

    /// [`Self::field`] with the race's gas building in place of each of the base's geysers.
    pub fn field_with_gas(
        &self,
        base: &Base,
        race: Race,
        workers: usize,
        seed: u32,
    ) -> Result<Field, SurveyError> {
        self.field_of(base, race, workers, seed, true)
    }

    fn field_of(
        &self,
        base: &Base,
        race: Race,
        workers: usize,
        seed: u32,
        gas: bool,
    ) -> Result<Field, SurveyError> {
        let mut s = Scenario::default();
        s.seed = seed;
        s.end = u32::MAX;
        s.players = vec![(PLAYER, race.id())];
        let mut placed = vec![unit_box(
            race.depot(),
            i32::from(base.depot.0),
            i32::from(base.depot.1),
            0,
        )];
        for (i, u) in self.neutral_units().enumerate() {
            placed.push(unit_box(u.unit_id, i32::from(u.x), i32::from(u.y), 0));
            // A gas building stands in its geyser's place and holds its gas.
            let built = gas && u.unit_id == GEYSER && base.geysers.contains(&(u.x, u.y));
            s.units.push(UnitSpec {
                name: format!("n{i}"),
                unit_type: if built {
                    race.gas_building()
                } else {
                    u.unit_id
                },
                owner: if built { PLAYER } else { 11 },
                x: u.x,
                y: u.y,
                elements: u.valid_elements,
                hp: u.hp_percent,
                shields: u.shield_percent,
                energy: u.energy_percent,
                resources: u.resources,
                hangar: u.hangar,
                state: u.state_flags,
                link: None,
            });
        }
        s.units.push(UnitSpec {
            name: "depot".into(),
            unit_type: race.depot(),
            owner: PLAYER,
            x: base.depot.0,
            y: base.depot.1,
            ..Default::default()
        });
        // The game moves a unit whose place is taken by something the survey does not know
        // of, such as a doodad. A worker must stand where it was placed, since the replay names
        // it by that place: a spot the game moved a worker from is left out and the game
        // started again.
        let is_worker = |t: u16| t == race.worker();
        let without_workers = s.units.len();
        let mut refused = Vec::new();
        let mut tries = 0;
        let (game, spots) = loop {
            let spots = self.worker_spots(base, race, workers, &placed, &refused)?;
            s.units.truncate(without_workers);
            for (i, &(x, y)) in spots.iter().enumerate() {
                s.units.push(UnitSpec {
                    name: format!("w{i}"),
                    unit_type: race.worker(),
                    owner: PLAYER,
                    x,
                    y,
                    ..Default::default()
                });
            }
            let game = self.start(&s)?;
            let moved = spots
                .iter()
                .filter(|&&p| unit_at(&game, &is_worker, PLAYER, p).is_none());
            let before = refused.len();
            refused.extend(moved);
            tries += 1;
            if refused.len() == before {
                break (game, spots);
            }
            if tries == PLACEMENT_TRIES {
                let (x, y) = refused[before];
                return Err(SurveyError::Field(format!(
                    "the game placed no worker at ({x}, {y}), nor at the spots tried before it"
                )));
            }
        };
        let at = |unit_type: &dyn Fn(u16) -> bool, owner: u8, pos: (u16, u16)| {
            unit_at(&game, unit_type, owner, pos)
        };
        let missing = |what: &str, (x, y): (u16, u16)| {
            SurveyError::Field(format!("the game placed no {what} at ({x}, {y})"))
        };
        let depot = at(&|t| t == race.depot(), PLAYER, base.depot)
            .ok_or_else(|| missing("town hall", base.depot))?;
        let workers = spots
            .iter()
            .map(|&p| at(&is_worker, PLAYER, p).ok_or_else(|| missing("worker", p)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut patches = Vec::new();
        let mut patch_names = Vec::new();
        for &m in &base.minerals {
            patches.push(at(&is_mineral_field, 11, m).ok_or_else(|| missing("mineral field", m))?);
            let name = s
                .units
                .iter()
                .find(|n| is_mineral_field(n.unit_type) && (n.x, n.y) == m)
                .map(|n| n.name.clone())
                .ok_or_else(|| missing("mineral field", m))?;
            patch_names.push(name);
        }
        let mut gas_slots = Vec::new();
        let mut gas_names = Vec::new();
        for &g in base.geysers.iter().filter(|_| gas) {
            let building = |t: u16| t == race.gas_building();
            gas_slots.push(at(&building, PLAYER, g).ok_or_else(|| missing("gas building", g))?);
            let name = s
                .units
                .iter()
                .find(|n| building(n.unit_type) && (n.x, n.y) == g)
                .map(|n| n.name.clone())
                .ok_or_else(|| missing("gas building", g))?;
            gas_names.push(name);
        }
        Ok(Field {
            game,
            cast: Cast {
                workers,
                depot,
                patches,
                patch_names,
                gas: gas_slots,
                gas_names,
            },
            log: Vec::new(),
            plan: Vec::new(),
            scenario: s,
        })
    }

    /// The scenario's game at its start, on the map's shared terrain.
    fn start(&self, s: &Scenario) -> Result<Game, SurveyError> {
        let err = |e: String| SurveyError::Field(e);
        let replay = broodling_scenario::build(s, &self.chk).map_err(err)?;
        let loaded =
            broodling_load::game_setup_from_replay(&replay).map_err(|e| err(e.to_string()))?;
        let terrain = Arc::clone(&self.terrain);
        let mut game =
            Game::start_on(&loaded.setup, |_| Ok(terrain)).map_err(|e| err(format!("{e:?}")))?;
        game.run_early_steps();
        Ok(game)
    }
}

impl Field {
    /// Puts this field where `src` is: one of the two is a copy of the other, played on or not.
    /// It is far cheaper than a new copy, which allocates a whole game.
    pub fn copy_from(&mut self, src: &Self) {
        self.game.copy_from(&src.game);
        self.log.clone_from(&src.log);
        self.plan.clone_from(&src.plan);
    }

    /// Steps one frame with `actions` given first, and records them.
    pub fn step(&mut self, actions: &[Action]) {
        let frame = self.game.frame;
        self.log.extend(actions.iter().map(|&a| (frame, a)));
        self.cast.step(&mut self.game, actions);
    }

    /// Adds commands to give later, each on the frame counter it names.
    pub fn plan(&mut self, commands: impl IntoIterator<Item = (u32, Action)>) {
        self.plan.extend(commands);
    }

    /// The commands still to give.
    pub fn planned(&self) -> &[(u32, Action)] {
        &self.plan
    }

    /// Steps one frame, giving the planned commands that are due.
    pub fn advance(&mut self) {
        let frame = self.game.frame;
        let now = due(&self.plan, frame);
        self.plan.retain(|&(f, _)| f > frame);
        self.step(&now);
    }

    /// Sends every worker to mine, worker `i` to patch `i` modulo the patch count, a few
    /// commands a frame.
    pub fn send_all(&mut self) {
        let patches = self.cast.patches.len();
        let actions: Vec<Action> = (0..self.cast.workers.len())
            .map(|i| Action::Gather {
                worker: i as u16,
                patch: (i % patches) as u16,
            })
            .collect();
        for batch in actions.chunks(ACTIONS_PER_FRAME) {
            self.step(batch);
        }
    }

    /// The commands given so far, each with the frame counter it was given at.
    pub fn log(&self) -> &[(u32, Action)] {
        &self.log
    }

    /// The minerals the player has gathered since the start.
    pub fn gathered(&self) -> u32 {
        self.game.players.cumulative_minerals[usize::from(PLAYER)]
    }

    /// The gas the player has gathered since the start.
    pub fn gathered_gas(&self) -> u32 {
        self.game.players.cumulative_gas[usize::from(PLAYER)]
    }

    /// The game so far as a replay the real client plays, ending at the current frame.
    pub fn replay(&self, map: &SurveyMap) -> Result<Vec<u8>, SurveyError> {
        let mut s = self.scenario.clone();
        s.end = self.game.frame.max(1);
        let right_click = |name: &str| scenario::Command::Order {
            order: None,
            target: Target::Unit(name.to_owned()),
            queued: false,
        };
        for &(frame, action) in &self.log {
            let worker = format!("w{}", action.worker());
            s.commands.push(CommandSpec {
                frame,
                player: PLAYER,
                what: scenario::Command::Select(vec![worker]),
            });
            s.commands.push(CommandSpec {
                frame,
                player: PLAYER,
                what: match action {
                    Action::Gather { patch, .. } => {
                        right_click(&self.cast.patch_names[usize::from(patch)])
                    }
                    Action::GatherGas { gas, .. } => {
                        right_click(&self.cast.gas_names[usize::from(gas)])
                    }
                    Action::Return { .. } => scenario::Command::Raw(vec![0x1e, 0x00]),
                    Action::Move { to, .. } => scenario::Command::Order {
                        order: None,
                        target: Target::Point(to.0, to.1),
                        queued: false,
                    },
                },
            });
        }
        broodling_scenario::build(&s, &map.chk).map_err(SurveyError::Field)
    }
}

/// Plays a replay through the loader, as any replay is played, to its last frame, and returns
/// the minerals and gas the survey's player gathered: what [`Field::replay`]'s game comes to,
/// for checking it against the field it was written from.
pub fn replay_gathers(replay: &[u8]) -> Result<(u32, u32), SurveyError> {
    let err = |e: String| SurveyError::Field(e);
    let mut loaded =
        broodling_load::game_setup_from_replay(replay).map_err(|e| err(e.to_string()))?;
    let batches = loaded
        .commands(loaded.setup.dispatch)
        .map_err(|e| err(e.to_string()))?;
    let mut game = Game::start(&loaded.setup).map_err(|e| err(format!("{e:?}")))?;
    game.run_early_steps();
    let mut cursor = broodling_core::frame::ReplayCursor::default();
    while game.frame < loaded.frames {
        game.step_frame(cursor.take(&batches, game.frame).unwrap_or(&[]));
    }
    let player = usize::from(PLAYER);
    Ok((
        game.players.cumulative_minerals[player],
        game.players.cumulative_gas[player],
    ))
}
