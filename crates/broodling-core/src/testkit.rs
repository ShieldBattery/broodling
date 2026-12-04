//! Helpers shared by the crate's tests: a fresh game, a two-island map, units with AI,
//! hand-written programs, and lookups of real rules rows with the properties a test needs.

use crate::game::{Game, GameConfig, Program};
use crate::limits::PoolLimits;
use crate::list::Slot;
use broodling_rules::generated::{images, sprites};
use broodling_rules::iscript::{Animation, Instr, Script, script};
use broodling_rules::{ImageId, SpriteId};

/// A 128x128-tile game with the extended limits and seed 0.
pub fn game() -> Game {
    game_with(PoolLimits::EXTENDED)
}

pub fn game_with(limits: PoolLimits) -> Game {
    Game::new(GameConfig {
        limits,
        map_tiles: (128, 128),
        tileset: 0,
        seed: 0,
        brood_war: true,
    })
}

/// Tile id `g << 4` is group `g`: group 0 unwalkable, group 1 walkable.
static ISLAND_PATTERNS: [[u8; 16]; 2] = [[0; 16], [1; 16]];
static ISLAND_MEGATILE_PATTERN: [u16; 2] = [0, 1];
static ISLAND_GROUP_MEGATILES: [[u16; 16]; 2] = [[0; 16], [1; 16]];
static ISLAND_GROUP_FLAGS: [u16; 2] = [0, 0];
static ISLANDS: broodling_tiles::Tileset = broodling_tiles::Tileset {
    name: "islands",
    group_flags: &ISLAND_GROUP_FLAGS,
    group_megatiles: &ISLAND_GROUP_MEGATILES,
    megatile_pattern: &ISLAND_MEGATILE_PATTERN,
    patterns: &ISLAND_PATTERNS,
};

/// A point on the right island of [`island_game`].
pub const ACROSS: crate::geom::Point = crate::geom::Point::new(3000, 1000);

/// [`game`] split by an unwalkable column at tile x 64 into two islands, with AI state and a
/// completed Shuttle of player 0 on the left one: a ground unit of player 0 with AI on the left
/// has a move to [`ACROSS`] refused (`ai_prepare_moving_to` puts Pick Up, 0x60, in front).
pub fn island_game() -> Game {
    use crate::terrain::{MapTiles, Terrain};
    let mut g = game();
    let tiles: Vec<u16> = (0..128 * 128)
        .map(|i| if i % 128 == 64 { 0x00 } else { 0x10 })
        .collect();
    let map = MapTiles {
        width: 128,
        height: 128,
        tileset: 0,
        tiles: &tiles,
    };
    let t = Terrain::build_with(&map, &ISLANDS).expect("builds");
    let regions = t.regions().regions().len() as u16;
    g.world = crate::world::World::new(std::sync::Arc::new(t));
    g.ai = Some(Box::new(crate::ai::AiState::new(regions)));
    let shuttle = g
        .create_unit(broodling_rules::UnitId(0x45), 300, 300, 0)
        .expect("created");
    g.complete_unit_without_placement(shuttle);
    g.units[shuttle].flingy.hp = g.unit_hit_points(0x45);
    g
}

/// A completed unit of player 0 holding military AI, at `(x, y)`.
pub fn ai_unit(g: &mut Game, id: u16, x: i16, y: i16) -> Slot {
    let u = g
        .create_unit(broodling_rules::UnitId(id), x, y, 0)
        .expect("created");
    g.complete_unit_without_placement(u);
    g.units[u].held.ai = crate::ai::UnitAi::Military(0);
    u
}

/// The image ids of a sprite, in list order.
pub fn image_ids(g: &Game, sprite: Slot) -> Vec<u16> {
    g.sprite_images(sprite).map(|i| g.image(i).id.0).collect()
}

/// The image slots of a sprite, in list order.
pub fn images_of(g: &Game, sprite: Slot) -> Vec<Slot> {
    g.sprite_images(sprite).collect()
}

/// A program from hand-written instructions and `(iscript id, entries)` scripts. Leaked: tests
/// only.
pub fn program(instrs: Vec<Instr>, scripts: &[(u32, &[(Animation, u16)])]) -> Program {
    let mut s: Vec<Script> = scripts
        .iter()
        .map(|&(id, entries)| script(id as u16, 0, entries))
        .collect();
    s.sort_by_key(|s| s.id);
    Program {
        instrs: Vec::leak(instrs),
        scripts: Vec::leak(s),
    }
}

/// A test cast: sprites whose main images have full scripts and directional frames, each with
/// its own script id, plus that id.
#[derive(Clone, Copy, Debug)]
pub struct Actor {
    pub sprite: SpriteId,
    pub image: ImageId,
    pub script: u32,
}

/// `n` actors with distinct scripts, avoiding `exclude`d script ids. Only visible sprites, so
/// creation does not hide them.
pub fn actors(n: usize, exclude: &[u32]) -> Vec<Actor> {
    let mut out: Vec<Actor> = Vec::new();
    for s in 0..sprites::COUNT {
        let image = usize::from(sprites::IMAGE[s]);
        let script = images::ISCRIPT[image];
        if images::USE_FULL_ISCRIPT[image] != 0
            && images::HAS_DIRECTIONAL_FRAMES[image] != 0
            && images::RENDER_STYLE[image] == 0
            && sprites::VISIBLE[s] != 0
            && !exclude.contains(&script)
            && out.iter().all(|a| a.script != script)
        {
            out.push(Actor {
                sprite: SpriteId(s as u16),
                image: ImageId(image as u16),
                script,
            });
            if out.len() == n {
                return out;
            }
        }
    }
    panic!("not enough actors in the rules");
}

/// Images (not sprites) with full scripts, draw function 0 and distinct scripts outside
/// `exclude`.
pub fn plain_images(n: usize, exclude: &[u32]) -> Vec<(ImageId, u32)> {
    let mut out: Vec<(ImageId, u32)> = Vec::new();
    for i in 0..images::COUNT {
        let script = images::ISCRIPT[i];
        if images::USE_FULL_ISCRIPT[i] != 0
            && images::RENDER_STYLE[i] == 0
            && !exclude.contains(&script)
            && out.iter().all(|&(_, s)| s != script)
        {
            out.push((ImageId(i as u16), script));
            if out.len() == n {
                return out;
            }
        }
    }
    panic!("not enough images in the rules");
}
