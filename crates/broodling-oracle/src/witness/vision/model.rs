//! Which reveals the vision spec predicts from the units of a dump.

use crate::snapshot::{Snapshot, UnitSnap};
use crate::terrain::MapInput;
use broodling_core::terrain::Terrain;
use broodling_core::vision::{Elevation, SightState, Viewer, reveal_mask, sight_range};
use broodling_rules::{OrderId, UnitId};
use broodling_tiles::{TILESETS, Tileset};

/// Unit status flags the rules read.
const COMPLETED: u32 = 0x1;
pub const GROUNDED_BUILDING: u32 = 0x2;
const AIR: u32 = 0x4;

/// Movement states that clear the reveal flag (movement.md 2, 3): Turret, Bunker, Hidden.
const NO_REVEAL_STATES: [u8; 3] = [0x03, 0x04, 0x06];

/// One predicted `reveal_fog_area` call.
#[derive(Clone, Debug)]
pub struct Reveal {
    pub slot: usize,
    pub unit_id: u16,
    pub player: u8,
    pub air: bool,
    pub x: i32,
    pub y: i32,
    pub range: u32,
    pub viewer: Viewer,
    /// `None`: the unit does not reveal (neutral, nuclear missile).
    pub mask: Option<u32>,
    pub why: &'static str,
    /// Reveal as if no tile had height bits (only for the variants that test the witness).
    pub ignore_terrain: bool,
}

/// The map as the predictions need it.
pub struct Model {
    pub width: u16,
    pub height: u16,
    tileset: &'static Tileset,
    flags: Vec<u32>,
    megatiles: Vec<u16>,
}

impl Model {
    pub fn new(map: &MapInput, terrain: &Terrain) -> Self {
        Self {
            width: map.width,
            height: map.height,
            tileset: TILESETS[usize::from(map.tileset)],
            flags: terrain.tile_flags().to_vec(),
            megatiles: terrain.megatiles().to_vec(),
        }
    }

    /// The terrain half of every tile word (static, as at map load: the height bits never
    /// change in melee).
    pub fn terrain_flags(&self) -> &[u32] {
        &self.flags
    }

    fn tile(&self, x: i32, y: i32) -> Option<usize> {
        let (tx, ty) = (x / 32, y / 32);
        ((0..i32::from(self.width)).contains(&tx) && (0..i32::from(self.height)).contains(&ty))
            .then(|| ty as usize * usize::from(self.width) + tx as usize)
    }

    /// A ground viewer at pixel `(x, y)`. Terrain's megatiles are the map-load tiles: the
    /// creep-original tile wherever creep has replaced one, as the game's elevation read wants.
    pub fn ground_viewer(&self, x: i32, y: i32) -> Viewer {
        let m = self.tile(x, y).map_or(0, |i| self.megatiles[i]);
        Viewer::Ground(Elevation::at(self.tileset, m, x, y))
    }

    /// The reveal `u` makes at its dumped position with sight state `state`.
    pub fn reveal(
        &self,
        u: &UnitSnap,
        state: SightState,
        shared: &[u32; 12],
        why: &'static str,
    ) -> Reveal {
        let (x, y) = (
            i32::from(u.flingy.position.x),
            i32::from(u.flingy.position.y),
        );
        let viewer = if u.flags & AIR != 0 {
            Viewer::Air
        } else {
            self.ground_viewer(x, y)
        };
        let id = UnitId(u.unit_id);
        Reveal {
            slot: u.slot,
            unit_id: u.unit_id,
            player: u.player,
            air: u.flags & AIR != 0,
            x,
            y,
            range: u32::from(sight_range(id, state)),
            viewer,
            // Assumed: no parasites and no flag carriers.
            mask: reveal_mask(id, OrderId(u.order), u.player, 0, shared, false),
            why,
            ignore_terrain: false,
        }
    }

    /// Sight state from the unit's flags. Assumed: not blind, no sight upgrade, and an
    /// unfinished building is not a morphing Zerg building.
    pub fn state(u: &UnitSnap) -> SightState {
        SightState {
            unfinished_building: u.flags & GROUNDED_BUILDING != 0 && u.flags & COMPLETED == 0,
            ..SightState::default()
        }
    }

    /// Game start (vision.md 1.10, unit-creation.md 3 step 10 and 4.3, placement.md 1.10): a
    /// building reveals when created, not yet finished (range 4), at its position; a
    /// non-building is created with its sprite hidden, so it reveals only when shown after
    /// placement, finished, at its placed position. Units in list order.
    pub fn init_reveals(&self, s: &Snapshot, shared: &[u32; 12]) -> Vec<Reveal> {
        let mut out = Vec::new();
        for &slot in &s.unit_lists.active {
            let Some(u) = s.unit(slot) else { continue };
            let r = if u.flags & GROUNDED_BUILDING != 0 {
                let state = SightState {
                    unfinished_building: true,
                    ..SightState::default()
                };
                self.reveal(u, state, shared, "created (unfinished building)")
            } else {
                self.reveal(u, Self::state(u), shared, "shown")
            };
            out.push(r);
        }
        out
    }

    /// The reveals of the object step from `a` to `b` (vision.md 1.3): on a refresh step every
    /// active unit; otherwise each active unit whose tile changed, or that is new.
    pub fn step_reveals(
        &self,
        a: &Snapshot,
        b: &Snapshot,
        shared: &[u32; 12],
        refresh: bool,
        at_previous: bool,
    ) -> Vec<Reveal> {
        let mut out = Vec::new();
        for &slot in &b.unit_lists.active {
            let Some(u) = b.unit(slot) else { continue };
            if NO_REVEAL_STATES.contains(&u.movement_state) {
                continue;
            }
            let before = a.unit(slot).filter(|p| p.unit_id == u.unit_id);
            let tile = |v: &UnitSnap| {
                (
                    i32::from(v.flingy.position.x) >> 5,
                    i32::from(v.flingy.position.y) >> 5,
                )
            };
            let (why, at) = match before {
                _ if refresh => ("refresh", u),
                None => ("new unit", u),
                Some(p) if tile(p) != tile(u) => {
                    ("crossed a tile", if at_previous { p } else { u })
                }
                Some(_) => continue,
            };
            out.push(self.reveal(at, Self::state(u), shared, why));
        }
        out
    }

    /// The weaker invariants of a step without a refresh: no vision bit is set again, and every
    /// newly cleared bit lies in the square some reveal of the step can reach.
    pub fn newly_cleared_explained(&self, a: &[u16], b: &[u16], reveals: &[Reveal]) -> String {
        let w = usize::from(self.width);
        let (mut set_again, mut cleared, mut unexplained) = (0, 0, 0);
        for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
            set_again += (!x & y).count_ones();
            let c = x & !y;
            if c == 0 {
                continue;
            }
            cleared += c.count_ones();
            let (tx, ty) = ((i % w) as i32, (i / w) as i32);
            let reached = reveals.iter().any(|r| {
                let reach = r.range as i32 + 1;
                (tx - r.x / 32).abs() <= reach && (ty - r.y / 32).abs() <= reach
            });
            if !reached {
                unexplained += c.count_ones();
            }
        }
        format!(
            "{cleared} bits newly cleared ({unexplained} outside every reveal's square), {set_again} set again"
        )
    }

    /// One differing tile, with the reveals whose square reaches it.
    pub fn explain(&self, i: usize, want: u16, got: u16, reveals: &[Reveal]) -> String {
        let w = usize::from(self.width);
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        let diff = want ^ got;
        let players = |bits: u16| -> Vec<u32> { (0..8).filter(|p| bits >> p & 1 != 0).collect() };
        let near: Vec<String> = reveals
            .iter()
            .filter(|r| {
                let reach = r.range as i32 + 1;
                (x - r.x / 32).abs() <= reach && (y - r.y / 32).abs() <= reach
            })
            .map(|r| {
                format!(
                    "slot {} unit {:#x} ({},{}) d=({},{}) r{} {:?} mask {:?} {}",
                    r.slot,
                    r.unit_id,
                    r.x,
                    r.y,
                    x - r.x / 32,
                    y - r.y / 32,
                    r.range,
                    r.viewer,
                    r.mask,
                    r.why
                )
            })
            .collect();
        format!(
            "tile ({x},{y}) flags {:#010x}: want {want:#06x} got {got:#06x}, visible differs for {:?}, explored for {:?}; reveals reaching it: [{}]",
            self.flags[i] & 0xffff_0000,
            players(diff & 0xff),
            players(diff >> 8),
            near.join(" | ")
        )
    }
}
