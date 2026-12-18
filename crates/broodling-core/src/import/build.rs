//! `Game::import`: building a game from a [`StateImage`].

use super::{EndedMain, ImportError, StateImage};
use crate::finder::{Finder, max_extents};
use crate::game::{Game, GameConfig};
use crate::list::{List, Slot};
use crate::path::Searcher;
use crate::rng::Rng;
use crate::ruleset::Ruleset;
use crate::setup::GameSetup;
use crate::sprite::MainRecord;
use crate::terrain::{MapTiles, Terrain};
use crate::unit_pool::UnitPool;
use crate::world::World;
use std::sync::Arc;

impl Game {
    /// A game in the state `state` describes, on the map and rules of `setup`. `terrain` shares
    /// a terrain already built from `setup.map` (by another game on the map, or for many
    /// imports); `None` builds it, as `Game::start` does. Either way the game has its terrain.
    pub fn import(
        setup: &GameSetup,
        terrain: Option<Arc<Terrain>>,
        state: &StateImage,
    ) -> Result<Self, ImportError> {
        let mut g = Self::new(GameConfig {
            limits: setup.limits,
            map_tiles: (setup.map.width, setup.map.height),
            tileset: setup.map.tileset,
            seed: state.rng_seed,
            brood_war: true,
        });
        g.ruleset = Ruleset::of(setup);
        g.alliances_allowed = setup.template.alliances_allowed();
        g.play = crate::setup::Play::of(setup);
        g.rules_overrides.clone_from(&setup.rules_overrides);
        g.shared_control = state.shared_control;
        let terrain = match terrain {
            Some(t) => t,
            None => {
                Arc::new(Terrain::build(&MapTiles::from(&setup.map)).map_err(ImportError::Terrain)?)
            }
        };
        g.searcher = Some(Box::new(Searcher::new(&terrain)));
        g.world = World::new(terrain);
        g.frame = state.frame;
        g.rng = Rng::with_counts(state.rng_seed, state.rng_draws.0, state.rng_draws.1);
        g.game_seed = state.game_seed;
        g.countdowns = state.countdowns;
        g.players = state.players.clone();
        g.selections = state.selections.clone();
        g.triggers = state.triggers.clone();
        g.scripts = state.scripts.clone();
        g.ai = state.ai.clone().map(Box::new);
        // The image's lists copy records of its own program (one per distinct record the dump
        // holds); each is the game's record that is the same.
        let program = match &setup.ums {
            Some(u) => u.triggers.clone(),
            None => crate::start::victory_program(&setup.template),
        };
        // A copy refers to the first record equal to its own under `record_key`, as the start
        // distributes them, so the earliest index wins.
        let mut index = std::collections::BTreeMap::new();
        for (i, b) in program.iter().enumerate().rev() {
            index.insert(b.record_key(), i);
        }
        for list in &mut g.triggers.lists {
            for copy in list.iter_mut() {
                let theirs = &state.triggers.program[usize::from(copy.body)];
                let i = index
                    .get(&theirs.record_key())
                    .copied()
                    .ok_or(ImportError::UnknownTrigger)?;
                copy.body = u16::try_from(i).map_err(|_| ImportError::UnknownTrigger)?;
            }
        }
        g.triggers.program = program;
        if let Some(u) = &setup.ums {
            g.triggers.frame_ms = u.trigger_frame_ms;
            g.triggers.unit_properties = u.unit_properties.to_vec().into_boxed_slice();
        }
        g.start_locations = state.start_locations;
        g.pylon_refresh = state.pylon_refresh;
        g.fog_sprites_possible = state.fog_sprites_possible;
        g.pathing_exempt = state.pathing_exempt;
        g.context = state.context;
        g.live = state.live;
        g.held = state.held.clone();
        g.paths = state.paths.clone();
        let (rows, row, fill) = state.lurker_ring;
        g.lurker_ring = crate::combat::LurkerRing::from_parts(rows, row, fill);
        g.repulse = crate::collision::RepulseField::from_cells(&state.repulse)
            .ok_or(ImportError::Repulse)?;
        g.import_tiles(state)?;
        let (lists, recede, retry) = &state.receding;
        g.world.receding = crate::creep::RecedingCreep::from_lists(lists, *recede, *retry)
            .ok_or(ImportError::RecedingCreep)?;
        let sprites = g.import_sprites(state)?;
        g.import_units(state, &sprites)?;
        g.web_flags_possible = g
            .units
            .records
            .iter()
            .any(|u| u.status_flags & crate::unit::status::CANNOT_ATTACK != 0);
        // The dump holds no history: the fog reserve counts the landed buildings, traps and
        // doors it holds now, each with its sprite's images now as its mark, and the start's
        // rule for fog frees is read from it as it stands.
        for &s in &sprites {
            g.fog_reserve.sprite_created(s.index());
            for _ in 0..g.sprites[s].images.len(&g.image_links) {
                g.fog_reserve.image_linked(s.index());
            }
        }
        let fogs: Vec<Slot> = g.units.walk(g.units.active).collect();
        for u in fogs {
            if g.may_leave_a_fog_sprite(u) {
                let sprite = g.units[u].flingy.sprite.get().map(|s| s.index());
                g.fog_reserve.landed(sprite);
            }
        }
        g.fog_frees_from_start = g.fog_frees_possible_from_start(setup.ums.is_some());
        g.import_bullets(state, &sprites)?;
        let (w, h) = max_extents();
        let f = &state.finder;
        g.finder = Finder::from_arrays(g.limits().units as usize, w, h, &f.x, &f.y, &f.indices)
            .map_err(ImportError::Finder)?;
        for &(unit, _) in &f.indices {
            g.refresh_finder_key(unit);
            g.widen_finder_extent(unit);
        }
        Ok(g)
    }

    fn import_tiles(&mut self, state: &StateImage) -> Result<(), ImportError> {
        let n = usize::from(self.world.width()) * usize::from(self.world.height());
        let t = &state.tiles;
        if t.flags.len() != n || t.tile_ids.len() != n || t.creep_originals.len() != n {
            return Err(ImportError::TileCount);
        }
        self.world.import_flags(&t.flags);
        // The imported words replace the height bits the reach sets were walked over.
        self.sight_memo.clear();
        self.vision_stamps.touch_all();
        self.world.tile_ids = t.tile_ids.clone().into_boxed_slice();
        self.world.creep_originals = t.creep_originals.clone().into_boxed_slice();
        Ok(())
    }

    /// Every sprite with its images, then the lone sprite list. Returns each described sprite's
    /// slot.
    fn import_sprites(&mut self, state: &StateImage) -> Result<Vec<Slot>, ImportError> {
        let mut slots = Vec::with_capacity(state.sprites.len());
        let mut image_slots: Vec<Vec<Slot>> = Vec::with_capacity(state.sprites.len());
        for s in &state.sprites {
            let sprite = self
                .sprites
                .alloc()
                .ok_or(ImportError::PoolFull("sprites"))?;
            let mut images = Vec::with_capacity(s.images.len());
            for image in &s.images {
                let slot = self.images.alloc().ok_or(ImportError::PoolFull("images"))?;
                let mut record = *image;
                record.parent = sprite;
                self.images[slot] = record;
                images.push(slot);
            }
            let mut record = s.sprite;
            record.images = List::from_slots(&mut self.image_links, &images);
            match s.main.and_then(|m| images.get(m)) {
                Some(&main) => {
                    record.main_image = main;
                    record.main_image_ended = false;
                }
                None => {
                    record.main_image = Slot::NONE;
                    record.main_image_ended = true;
                }
            }
            self.sprites[sprite] = record;
            slots.push(sprite);
            image_slots.push(images);
        }
        for (i, s) in state.sprites.iter().enumerate() {
            if s.main.is_some() {
                continue;
            }
            let record = match s.ended {
                EndedMain::Unknown => MainRecord::Unknown,
                EndedMain::Free {
                    position,
                    draw_function,
                    draw_param,
                } => MainRecord::Free {
                    position,
                    draw_function,
                    draw_param,
                },
                EndedMain::Taken { sprite, image } => MainRecord::Taken(
                    *image_slots
                        .get(sprite)
                        .and_then(|images| images.get(image))
                        .ok_or(ImportError::BadSprite(sprite))?,
                ),
            };
            self.dangling.insert(slots[i], record);
        }
        let mut records = Vec::with_capacity(state.lone_sprites.len());
        for &i in &state.lone_sprites {
            let sprite = *slots.get(i).ok_or(ImportError::BadSprite(i))?;
            let record = self
                .lone
                .alloc()
                .ok_or(ImportError::PoolFull("lone sprites"))?;
            self.lone[record] = sprite;
            records.push(record);
        }
        self.lone_active = List::from_slots(&mut self.lone_links, &records);
        Ok(slots)
    }

    fn import_units(&mut self, state: &StateImage, sprites: &[Slot]) -> Result<(), ImportError> {
        let cap = self.limits().units;
        let mut counters = vec![0u8; cap as usize].into_boxed_slice();
        let mut queue = Vec::new();
        self.units.queued_unit_targets.fill(0);
        for u in &state.units {
            check(u.slot, cap, "unit")?;
            let mut record = u.unit.clone();
            record.flingy.sprite = sprite_of(sprites, record.flingy.sprite)?;
            record.nuke_dot = sprite_of(sprites, record.nuke_dot)?;
            self.pylons.auras[u.slot.index()] = sprite_of(sprites, u.pylon_aura)?;
            queue.clear();
            for o in &u.queue {
                let slot = self
                    .orders
                    .arena
                    .alloc()
                    .ok_or(ImportError::PoolFull("orders"))?;
                self.orders.arena[slot] = *o;
                queue.push(slot);
            }
            record.order_queue = List::from_slots(&mut self.orders.links, &queue);
            self.units.queued_unit_targets[u.slot.index()] =
                u.queue.iter().filter(|o| o.target.unit.is_some()).count() as u16;
            let (inside, outside) = &u.hangar;
            for &s in inside.iter().chain(outside) {
                check(s, cap, "hangar child")?;
            }
            let links = &mut self.units.hangar_links;
            record.hangar_inside = List::from_slots(links, inside);
            record.hangar_outside = List::from_slots(links, outside);
            self.units.records[u.slot.index()] = record;
            counters[u.slot.index()] = u.use_counter;
        }
        let l = &state.lists;
        for list in [&l.active, &l.hidden, &l.dying, &l.revealers, &l.free]
            .into_iter()
            .chain(&l.players)
            .chain([&l.invisible, &l.pylons])
        {
            for &s in list {
                check(s, cap, "unit list")?;
            }
        }
        self.pylons.list = List::from_slots(&mut self.pylons.links, &l.pylons);
        let u = &mut self.units;
        u.active = List::from_slots(&mut u.links, &l.active);
        u.invalidate_active();
        u.hidden = List::from_slots(&mut u.links, &l.hidden);
        u.dying = List::from_slots(&mut u.links, &l.dying);
        u.revealers = List::from_slots(&mut u.links, &l.revealers);
        let free = List::from_slots(&mut u.links, &l.free);
        for (p, list) in l.players.iter().enumerate() {
            u.players[p] = List::from_slots(&mut u.player_links, list);
        }
        u.invisible = List::from_slots(&mut u.invisible_links, &l.invisible);
        let count = cap - l.free.len() as u32;
        u.pool = UnitPool::from_parts(cap, free, count, counters);
        for unit in &state.units {
            u.pool.note_written(unit.slot);
        }
        u.rebuild_type_index();
        self.rebuild_ref_hints();
        Ok(())
    }

    fn import_bullets(&mut self, state: &StateImage, sprites: &[Slot]) -> Result<(), ImportError> {
        let cap = self.limits().bullets;
        let b = &state.bullets;
        for &(slot, ref bullet) in &b.records {
            check(slot, cap, "bullet")?;
            let mut record = *bullet;
            record.flingy.sprite = sprite_of(sprites, record.flingy.sprite)?;
            self.bullets.records[slot.index()] = record;
        }
        for &s in b.active.iter().chain(&b.free) {
            check(s, cap, "bullet list")?;
        }
        let bullets = &mut self.bullets;
        bullets.active = List::from_slots(&mut bullets.links, &b.active);
        bullets.free = List::from_slots(&mut bullets.links, &b.free);
        bullets.count = b.active.len() as u32;
        bullets.last_spawner = b.last_spawner;
        bullets.last_side = b.last_side;
        Ok(())
    }
}

/// A described sprite index (as a slot) to the sprite's arena slot.
fn sprite_of(sprites: &[Slot], index: Slot) -> Result<Slot, ImportError> {
    match index.get() {
        None => Ok(Slot::NONE),
        Some(i) => sprites
            .get(i.index())
            .copied()
            .ok_or(ImportError::BadSprite(i.index())),
    }
}

fn check(slot: Slot, capacity: u32, what: &'static str) -> Result<(), ImportError> {
    let index = slot.get().map_or(usize::MAX, Slot::index);
    if index >= capacity as usize {
        return Err(ImportError::BadSlot(what, index));
    }
    Ok(())
}
