//! Field-by-field comparison of a built [`Terrain`] with the game's, reporting each mismatching
//! field with its count and first instance.

use super::decode::{GameRegion, GameTerrain};
use broodling_core::terrain::{Region, Terrain, flags::bit, regions::SPLIT_BASE};
use std::fmt::Write;

/// Tile flag bits never compared: the low half is vision, owned by the vision subsystem and
/// already changed by the starting units' sight when the init dump is taken.
pub const VISION_BITS: u32 = 0x0000_ffff;

/// The mismatches found, one line per field.
#[derive(Debug, Default)]
pub struct Mismatches {
    pub lines: Vec<String>,
}

impl Mismatches {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Record `count` mismatches of `field` if there are any, with the first one described.
    fn check(&mut self, field: &str, count: usize, first: Option<String>) {
        if count != 0 {
            self.lines.push(format!(
                "{field}: {count} mismatches, first {}",
                first.unwrap_or_default()
            ));
        }
    }
}

impl std::fmt::Display for Mismatches {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for l in &self.lines {
            writeln!(f, "{l}")?;
        }
        Ok(())
    }
}

/// Count the positions where `a` and `b` differ, describing the first.
fn diff<T: PartialEq + std::fmt::Debug>(
    a: impl IntoIterator<Item = T>,
    b: impl IntoIterator<Item = T>,
    at: impl Fn(usize) -> String,
) -> (usize, Option<String>) {
    let mut count = 0;
    let mut first = None;
    for (i, (x, y)) in a.into_iter().zip(b).enumerate() {
        if x != y {
            count += 1;
            first.get_or_insert_with(|| format!("{}: ours {x:?}, game {y:?}", at(i)));
        }
    }
    (count, first)
}

/// What the tile flag comparison leaves out, for the report.
#[derive(Debug, Default, Clone, Copy)]
pub struct FlagExclusions {
    /// Tiles creep spread rewrote at game start (non-zero `creep_original_tiles`); their flags,
    /// tile id and megatile are not compared, their original tile id is.
    pub creep_spread_tiles: usize,
    /// Tiles the game marks occupied, where the occupied bit is not compared.
    pub occupied_tiles: usize,
}

/// Compare the per-tile data: input tile ids, megatiles and the high half of the flags.
///
/// `creep_original` is the game's `creep_original_tiles` (non-zero where creep spread replaced
/// the tile at game start, holding the map's original tile id).
pub fn tiles(
    ours: &Terrain,
    game: &GameTerrain,
    creep_original: &[u16],
    out: &mut Mismatches,
) -> FlagExclusions {
    let w = game.width;
    let at = |i: usize| format!("tile ({}, {})", i % w, i / w);
    let spread = |i: usize| creep_original.get(i).is_some_and(|&v| v != 0);
    let mut ex = FlagExclusions::default();

    // Where creep spread replaced a tile, the game keeps the original id aside.
    let game_id = |i: usize| {
        if spread(i) {
            creep_original[i]
        } else {
            game.tile_ids[i]
        }
    };
    let (n, f) = diff(
        ours.tile_ids().iter().copied(),
        (0..game.tile_ids.len()).map(game_id),
        at,
    );
    out.check("tile id (original where creep spread)", n, f);

    let skip = |i: usize| spread(i);
    let (n, f) = diff(
        ours.megatiles()
            .iter()
            .enumerate()
            .map(|(i, &m)| (!skip(i)).then_some(m)),
        game.megatiles
            .iter()
            .enumerate()
            .map(|(i, &m)| (!skip(i)).then_some(m)),
        at,
    );
    out.check("megatile", n, f);

    let mask = |i: usize, game_flags: u32| {
        let mut m = !VISION_BITS;
        if game_flags & bit::OCCUPIED != 0 {
            m &= !bit::OCCUPIED;
        }
        if skip(i) {
            m = 0;
        }
        m
    };
    for (i, &g) in game.tile_flags.iter().enumerate() {
        ex.creep_spread_tiles += usize::from(skip(i));
        ex.occupied_tiles += usize::from(!skip(i) && g & bit::OCCUPIED != 0);
    }
    let (n, f) = diff(
        ours.tile_flags()
            .iter()
            .zip(&game.tile_flags)
            .enumerate()
            .map(|(i, (&o, &g))| Hex(o & mask(i, g))),
        game.tile_flags
            .iter()
            .enumerate()
            .map(|(i, &g)| Hex(g & mask(i, g))),
        at,
    );
    out.check("tile flags (masked)", n, f);
    // Per-bit breakdown, to say which bits disagree.
    if n != 0 {
        let mut by_bit = String::new();
        for b in 16..32 {
            let m = 1u32 << b;
            let c = ours
                .tile_flags()
                .iter()
                .zip(&game.tile_flags)
                .enumerate()
                .filter(|&(i, (&o, &g))| (o ^ g) & m & mask(i, g) != 0)
                .count();
            if c != 0 {
                let _ = write!(by_bit, " {m:#010x}x{c}");
            }
        }
        out.lines
            .push(format!("  tile flag bits differing:{by_bit}"));
    }
    ex
}

#[derive(PartialEq)]
struct Hex(u32);

impl std::fmt::Debug for Hex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#010x}", self.0)
    }
}

/// Compare the region graph: count, every region field, neighbour lists, the tile map and the
/// split entries.
pub fn regions(ours: &Terrain, game: &GameTerrain, out: &mut Mismatches) {
    let r = ours.regions();
    let (ro, rg) = (r.regions(), &game.regions);
    if ro.len() != rg.len() {
        out.lines.push(format!(
            "region count: ours {}, game {}",
            ro.len(),
            rg.len()
        ));
    }
    let at = |i: usize| format!("region {i}");
    let mut field = |name: &str, o: Vec<String>, g: Vec<String>| {
        let (n, f) = diff(o, g, at);
        out.check(name, n, f);
    };
    let ours = |f: fn(&Region) -> String| ro.iter().map(f).collect::<Vec<_>>();
    let theirs = |f: fn(&GameRegion) -> String| rg.iter().map(f).collect::<Vec<_>>();
    field(
        "region class",
        ours(|o| format!("{:#x}", o.class)),
        theirs(|g| format!("{:#x}", g.class)),
    );
    field(
        "region tile count",
        ours(|o| o.tile_count.to_string()),
        theirs(|g| g.tile_count.to_string()),
    );
    field(
        "region priority",
        ours(|o| o.priority.to_string()),
        theirs(|g| g.priority.to_string()),
    );
    field(
        "region area",
        ours(|o| format!("{:?}", o.area)),
        theirs(|g| format!("{:?}", g.area)),
    );
    field(
        "region center",
        ours(|o| format!("{:#x?}", o.center)),
        theirs(|g| format!("{:#x?}", g.center)),
    );
    field(
        "region group",
        ours(|o| format!("{:#x}", o.group)),
        theirs(|g| format!("{:#x}", g.group)),
    );
    let (n, f) = diff(
        (0..ro.len().min(rg.len())).map(|i| r.neighbours(i as u16).to_vec()),
        rg.iter().map(|g| g.neighbours.clone()),
        at,
    );
    out.check("region neighbours (ordered)", n, f);
    let (n, f) = diff(
        (0..ro.len().min(rg.len())).map(|i| r.ground_neighbours(i as u16).len()),
        rg.iter().map(|g| usize::from(g.ground_neighbours)),
        at,
    );
    out.check("region ground neighbour count", n, f);
    let (n, f) = diff(
        (0..ro.len().min(rg.len())).map(|i| r.ignored_neighbours(i as u16)),
        rg.iter().map(|g| g.ignored_neighbours),
        at,
    );
    out.check("region ignored neighbour count", n, f);

    let w = game.width;
    let (n, f) = diff(
        (0..game.height)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| r.tile_entry(x, y)),
        game.tile_regions.iter().copied(),
        |i| format!("tile ({}, {})", i % w, i / w),
    );
    out.check("tile region entry", n, f);
    if game.stray_tile_entries != 0 {
        out.lines.push(format!(
            "tile region entries outside the map: {} non-zero",
            game.stray_tile_entries
        ));
    }

    if r.splits().len() != game.splits.len() {
        out.lines.push(format!(
            "split count: ours {}, game {}",
            r.splits().len(),
            game.splits.len()
        ));
    }
    let (n, f) = diff(
        r.splits()
            .iter()
            .map(|s| (s.mask, s.walkable, s.unwalkable)),
        game.splits
            .iter()
            .map(|s| (s.mask, s.walkable, s.unwalkable)),
        |i| format!("split {i} (entry {:#x})", usize::from(SPLIT_BASE) + i),
    );
    out.check("split entry (mask, walkable, unwalkable)", n, f);
}

/// Compare the four contour arrays entry by entry.
pub fn contours(ours: &Terrain, game: &GameTerrain, out: &mut Mismatches) {
    for (side, g) in game.contours.iter().enumerate() {
        let o = ours.contours().side(side);
        if o.len() != g.len() {
            out.lines.push(format!(
                "contour side {side} count: ours {}, game {}",
                o.len(),
                g.len()
            ));
        }
        let (n, f) = diff(o.iter(), g.iter(), |i| format!("side {side} entry {i}"));
        out.check(&format!("contour side {side} entry"), n, f);
    }
}
