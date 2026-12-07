//! Where the bases of a map are: every place a player would put a town hall, and the mineral
//! fields and geysers worked from it.
//!
//! **Resources.** The map's mineral fields and Vespene Geysers. A mineral field holding fewer
//! than [`BLOCKER_MINERALS`] is a blocker, there to be mined out of the way in a few trips: it
//! belongs to no base and does not keep a town hall away, though its footprint stays occupied.
//! Units the starting town halls remove are not on the map ([`SurveyMap::neutral_units`]).
//!
//! **Groups.** Resources whose boxes are within [`LINK`] pixels of each other on both axes are
//! one group, transitively: single linkage, the way the BWTA and BWEM base finders group them.
//! A mineral line is one group; a geyser set apart from its line, or a line with a wide gap,
//! makes more than one, and the joins below put them back together.
//!
//! **Where a town hall may stand** ([`Sites`]): the Build command's placement test for a town
//! hall (`docs/spec/construction.md` 1.1: tile pass C of 1.1.2 and the unit pass of 1.1.5) at a
//! melee game's start, on ground the player has explored:
//!
//! - the 4 by 3 footprint lies on the map (step 1);
//! - no footprint tile is unbuildable, partially walkable or creep (the mask of 1.1.2 C for a
//!   Terran or Protoss town hall, which holds the Zerg one's), or occupied by a neutral
//!   building's footprint (`placement.md` 1.8; the occupied test of 1.1.5);
//! - for each footprint tile with top-left pixel `(X, Y)`, no resource container's box meets
//!   `[X - 96, Y - 96, X + 128, Y + 128)` (1.1.2 C step 3). No resource spans that rectangle, so
//!   the border query's inclusion (`unit-finder.md` 4.1) is plain overlap;
//! - no neutral ground unit other than a building has a box overlapping a footprint tile (1.1.5:
//!   `L < X + 32`, `R > X`, `T < Y + 32`, `B > Y`). Critters count, as they stand at the start.
//!
//! Power and gas do not apply to a town hall, and reachability (1.1 step 2) is not modeled: a
//! site is not checked for being reachable by a worker.
//!
//! **Choosing a site** ([`best_site`]): of the legal sites from which every resource of a group
//! lies within [`REACH`], the one that works them best by [`score`]: the least sum of the
//! distances from the footprint to each resource's box, a geyser counting twice; then the least
//! sum of squared distances between the centers; then the topmost, then the leftmost. The
//! measure is fitted to what mapmakers do, not derived: they put a start location on the best
//! site for its resources, and with a geyser counting twice the choice lands on the start
//! location of each ladder map's main (`tests/bases.rs`), which it does not when a geyser
//! counts as a mineral field does.
//!
//! **Joining groups.** Two groups whose chosen sites overlap cannot both have a town hall there,
//! so they are one base, worked from the site chosen for both, if one exists. A group of geysers
//! alone joins the group of mineral fields nearest it, if one site works both; otherwise it is a
//! base of its own.
//!
//! **Bases.** A group with a geyser is a base; one of mineral fields alone is a base when they
//! hold at least [`BASE_MINERALS`] together, so that walls and scattered blocker fields are not.
//! A group without a legal site is no base.
//!
//! **Start locations** ([`SurveyMap::bases`]): a start location takes the base whose resources
//! come nearest its town hall, and the town hall stands on the start location.

use broodling_core::terrain::flags::bit;
use broodling_rules::generated::units;
use broodling_rules::special_ability;

use crate::map::{Base, GEYSER, SurveyMap, distance_squared, is_mineral_field};

/// A town hall's footprint in tiles (every race's is 4 by 3).
pub const DEPOT_TILES: (i32, i32) = (4, 3);
/// A mineral field holding fewer minerals than this is a blocker: eight trips empty it.
pub const BLOCKER_MINERALS: u32 = 64;
/// Resources whose boxes are this many pixels apart or less on both axes are one group.
pub const LINK: i32 = 128;
/// The farthest a resource worked from a town hall lies from its footprint, in pixels between
/// the boxes on the wider axis: well past the farthest a mapmaker puts one.
pub const REACH: i32 = 256;
/// The fewest minerals a base without a geyser holds.
pub const BASE_MINERALS: u32 = 3000;
/// How much more a geyser's distance counts than a mineral field's in [`score`].
pub const GEYSER_WEIGHT: f64 = 2.0;
/// The farthest the nearest resource of a start location's base lies from the start
/// location's town hall footprint, in pixels between the boxes on the wider axis.
pub const START_REACH: i32 = 128;

/// A mineral field or geyser of the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resource {
    pub unit_id: u16,
    pub pos: (u16, u16),
    pub amount: u32,
}

impl Resource {
    pub const fn is_geyser(&self) -> bool {
        self.unit_id == GEYSER
    }

    /// A mineral field that is mined out of the way rather than mined from.
    pub const fn is_blocker(&self) -> bool {
        is_mineral_field(self.unit_id) && self.amount < BLOCKER_MINERALS
    }

    fn rect(&self) -> Rect {
        Rect::of(self.unit_id, self.pos)
    }
}

/// A box with all edges inclusive, as the unit finder stores a unit's: `x - left` to
/// `x + right`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}

impl Rect {
    fn of(unit_id: u16, (x, y): (u16, u16)) -> Self {
        let [l, t, r, b] = units::BOUNDS[usize::from(unit_id)].map(i32::from);
        let (x, y) = (i32::from(x), i32::from(y));
        Self {
            l: x - l,
            t: y - t,
            r: x + r,
            b: y + b,
        }
    }

    /// The footprint of a town hall with top-left tile `(tx, ty)`.
    const fn depot((tx, ty): (i32, i32)) -> Self {
        Self {
            l: tx * 32,
            t: ty * 32,
            r: tx * 32 + DEPOT_TILES.0 * 32 - 1,
            b: ty * 32 + DEPOT_TILES.1 * 32 - 1,
        }
    }

    /// The gap between two boxes along each axis, 0 where they overlap.
    fn gaps(self, o: Self) -> (i32, i32) {
        (
            (o.l - self.r).max(self.l - o.r).max(0),
            (o.t - self.b).max(self.t - o.b).max(0),
        )
    }

    /// The gap on the wider axis.
    fn gap(self, o: Self) -> i32 {
        let (dx, dy) = self.gaps(o);
        dx.max(dy)
    }

    fn overlaps(self, o: Self) -> bool {
        self.gaps(o) == (0, 0)
    }
}

/// The center of a town hall with top-left tile `(tx, ty)`.
pub const fn depot_center((tx, ty): (u16, u16)) -> (u16, u16) {
    (tx * 32 + 64, ty * 32 + 48)
}

/// The top-left tile of a town hall centered at `(x, y)`.
pub const fn depot_tile((x, y): (u16, u16)) -> (u16, u16) {
    (x.saturating_sub(64) / 32, y.saturating_sub(48) / 32)
}

/// A neutral unit as [`Sites`] sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Obstacle {
    pub unit_id: u16,
    pub pos: (u16, u16),
    /// The resources it holds: a mineral field's decide whether it is a blocker.
    pub amount: u32,
}

/// Where on a map a town hall may stand.
#[derive(Clone, Debug)]
pub struct Sites {
    width: i32,
    height: i32,
    /// Per tile, row-major: whether a town hall's footprint may cover it.
    open: Vec<bool>,
}

impl Sites {
    /// From the map's size in tiles, its tile flags (row-major) and the neutral units standing
    /// at the start.
    pub fn new(width: u16, height: u16, tile_flags: &[u32], units: &[Obstacle]) -> Self {
        let (width, height) = (i32::from(width), i32::from(height));
        let mask = bit::PARTIALLY_WALKABLE | bit::UNBUILDABLE | bit::CREEP | bit::OCCUPIED;
        let mut open: Vec<bool> = tile_flags.iter().map(|f| f & mask == 0).collect();
        open.resize((width * height) as usize, false);
        let mut close = |tx: i32, ty: i32| {
            if (0..width).contains(&tx) && (0..height).contains(&ty) {
                open[(ty * width + tx) as usize] = false;
            }
        };
        for u in units {
            let flags = units::SPECIAL_ABILITY_FLAGS[usize::from(u.unit_id)];
            let r = Rect::of(u.unit_id, u.pos);
            let resource = Resource {
                unit_id: u.unit_id,
                pos: u.pos,
                amount: u.amount,
            };
            if flags & special_ability::RESOURCE_CONTAINER != 0 && !resource.is_blocker() {
                // The tiles whose rectangle the box meets: X > L - 128 and X <= R + 96.
                for ty in (r.t - 127).div_euclid(32)..=(r.b + 96).div_euclid(32) {
                    for tx in (r.l - 127).div_euclid(32)..=(r.r + 96).div_euclid(32) {
                        let (x, y) = (tx * 32, ty * 32);
                        if r.l < x + 128 && r.r >= x - 96 && r.t < y + 128 && r.b >= y - 96 {
                            close(tx, ty);
                        }
                    }
                }
            }
            if flags & special_ability::FLYER != 0 {
                continue;
            }
            if flags & special_ability::BUILDING != 0 {
                let [pw, ph] = units::PLACEBOX_SIZE[usize::from(u.unit_id)].map(i32::from);
                let tx = i32::from(u.pos.0) / 32 - (pw / 32) / 2;
                let ty = i32::from(u.pos.1) / 32 - (ph / 32) / 2;
                for y in ty..ty + ph / 32 {
                    for x in tx..tx + pw / 32 {
                        close(x, y);
                    }
                }
            } else {
                for ty in r.t.div_euclid(32)..=r.b.div_euclid(32) {
                    for tx in r.l.div_euclid(32)..=r.r.div_euclid(32) {
                        let (x, y) = (tx * 32, ty * 32);
                        if r.l < x + 32 && r.r > x && r.t < y + 32 && r.b > y {
                            close(tx, ty);
                        }
                    }
                }
            }
        }
        Self {
            width,
            height,
            open,
        }
    }

    /// Whether a town hall may stand with its top-left tile at `(tx, ty)`.
    pub fn is_legal(&self, (tx, ty): (i32, i32)) -> bool {
        let (w, h) = DEPOT_TILES;
        if tx < 0 || ty < 0 || tx + w > self.width || ty + h > self.height {
            return false;
        }
        (ty..ty + h).all(|y| (tx..tx + w).all(|x| self.open[(y * self.width + x) as usize]))
    }
}

/// Groups resources by single linkage: two belong together when the gap between their boxes is
/// at most `link` pixels on both axes. Each group lists indices into `resources` in order, and
/// the groups are in the order of their first members.
pub fn clusters(resources: &[Resource], link: i32) -> Vec<Vec<usize>> {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut parent: Vec<usize> = (0..resources.len()).collect();
    for i in 0..resources.len() {
        for j in i + 1..resources.len() {
            if resources[i].rect().gap(resources[j].rect()) <= link {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut index = vec![usize::MAX; resources.len()];
    for i in 0..resources.len() {
        let r = root(&mut parent, i);
        if index[r] == usize::MAX {
            index[r] = groups.len();
            groups.push(Vec::new());
        }
        groups[index[r]].push(i);
    }
    groups
}

/// How well a town hall with top-left tile `site` works `resources`: the sum of the distances
/// from its footprint to each resource's box, a geyser's counting [`GEYSER_WEIGHT`] times, then
/// the sum of the squared distances between the centers. Lower is better.
pub fn score(site: (i32, i32), resources: &[Resource]) -> (f64, u64) {
    let hall = Rect::depot(site);
    let c = (i64::from(site.0) * 32 + 64, i64::from(site.1) * 32 + 48);
    let mut edge = 0.0;
    let mut center = 0;
    for r in resources {
        let (dx, dy) = hall.gaps(r.rect());
        let weight = if r.is_geyser() { GEYSER_WEIGHT } else { 1.0 };
        edge += f64::from(dx * dx + dy * dy).sqrt() * weight;
        let (cx, cy) = (i64::from(r.pos.0) - c.0, i64::from(r.pos.1) - c.1);
        center += (cx * cx + cy * cy) as u64;
    }
    (edge, center)
}

/// The legal site that works `resources` best ([`score`], then the topmost, then the
/// leftmost), among those with every resource within [`REACH`] of the footprint.
pub fn best_site(sites: &Sites, resources: &[Resource]) -> Option<(i32, i32)> {
    let (mut l, mut t, mut r, mut b) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for res in resources {
        let x = res.rect();
        l = l.min(x.l.div_euclid(32));
        t = t.min(x.t.div_euclid(32));
        r = r.max(x.r.div_euclid(32));
        b = b.max(x.b.div_euclid(32));
    }
    let reach = REACH / 32 + 1;
    let mut best: Option<((f64, u64), (i32, i32))> = None;
    for ty in t - reach - DEPOT_TILES.1..=b + reach {
        for tx in l - reach - DEPOT_TILES.0..=r + reach {
            let hall = Rect::depot((tx, ty));
            if !sites.is_legal((tx, ty)) || resources.iter().any(|r| hall.gap(r.rect()) > REACH) {
                continue;
            }
            let s = score((tx, ty), resources);
            let better = best
                .as_ref()
                .is_none_or(|(bs, _)| s.0.total_cmp(&bs.0).then(s.1.cmp(&bs.1)).is_lt());
            if better {
                best = Some((s, (tx, ty)));
            }
        }
    }
    best.map(|(_, site)| site)
}

/// Resources worked together and the site chosen for them.
#[derive(Clone, Debug)]
struct Group {
    resources: Vec<Resource>,
    site: Option<(i32, i32)>,
}

impl Group {
    fn new(sites: &Sites, resources: Vec<Resource>) -> Self {
        let site = best_site(sites, &resources);
        Self { resources, site }
    }

    /// The two groups as one, if a site works them both.
    fn joined(&self, sites: &Sites, other: &Self) -> Option<Self> {
        let resources = [&self.resources[..], &other.resources].concat();
        let site = best_site(sites, &resources)?;
        Some(Self {
            resources,
            site: Some(site),
        })
    }

    fn has_minerals(&self) -> bool {
        self.resources.iter().any(|r| !r.is_geyser())
    }

    /// The least gap between a resource of this group and one of `other`.
    fn gap(&self, other: &Self) -> i32 {
        let gaps = self
            .resources
            .iter()
            .flat_map(|a| other.resources.iter().map(move |b| a.rect().gap(b.rect())));
        gaps.min().unwrap_or(i32::MAX)
    }

    fn is_base(&self) -> bool {
        let minerals: u32 = self
            .resources
            .iter()
            .filter(|r| !r.is_geyser())
            .map(|r| r.amount)
            .sum();
        self.site.is_some()
            && (minerals >= BASE_MINERALS || self.resources.iter().any(Resource::is_geyser))
    }
}

/// Joins groups whose sites overlap until no pair that a site works together does: the first
/// such pair in order, the later into the earlier.
fn join_overlapping(sites: &Sites, groups: &mut Vec<Group>) {
    let mut apart = Vec::new();
    'search: loop {
        for i in 0..groups.len() {
            for j in i + 1..groups.len() {
                let (Some(a), Some(b)) = (groups[i].site, groups[j].site) else {
                    continue;
                };
                if !Rect::depot(a).overlaps(Rect::depot(b)) || apart.contains(&(a, b)) {
                    continue;
                }
                match groups[i].joined(sites, &groups[j]) {
                    Some(g) => {
                        groups[i] = g;
                        groups.remove(j);
                        continue 'search;
                    }
                    None => apart.push((a, b)),
                }
            }
        }
        return;
    }
}

/// A base as found: its town hall's top-left tile and the resources worked from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub site: (u16, u16),
    pub resources: Vec<Resource>,
}

/// The bases of `resources` on `sites`, start locations not considered, ordered by the town
/// hall's row, then column.
pub fn find_bases(sites: &Sites, resources: &[Resource]) -> Vec<Found> {
    let patches: Vec<Resource> = resources
        .iter()
        .filter(|r| !r.is_blocker())
        .copied()
        .collect();
    let mut groups: Vec<Group> = clusters(&patches, LINK)
        .into_iter()
        .map(|g| Group::new(sites, g.iter().map(|&i| patches[i]).collect()))
        .collect();
    join_overlapping(sites, &mut groups);

    let (mut groups, geysers): (Vec<Group>, Vec<Group>) =
        groups.into_iter().partition(Group::has_minerals);
    for g in geysers {
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by_key(|&i| (groups[i].gap(&g), i));
        let joined = order
            .into_iter()
            .find_map(|i| Some((i, groups[i].joined(sites, &g)?)));
        match joined {
            Some((i, joined)) => groups[i] = joined,
            None => groups.push(g),
        }
    }
    join_overlapping(sites, &mut groups);

    let mut found: Vec<Found> = groups
        .into_iter()
        .filter(Group::is_base)
        .filter_map(|g| {
            let (tx, ty) = g.site?;
            Some(Found {
                site: (tx as u16, ty as u16),
                resources: g.resources,
            })
        })
        .collect();
    found.sort_by_key(|f| (f.site.1, f.site.0));
    found
}

impl SurveyMap {
    /// The map's mineral fields and geysers, in file order.
    pub fn resources(&self) -> Vec<Resource> {
        self.neutral_units()
            .filter(|u| is_mineral_field(u.unit_id) || u.unit_id == GEYSER)
            .map(|u| Resource {
                unit_id: u.unit_id,
                pos: (u.x, u.y),
                amount: u.resources,
            })
            .collect()
    }

    /// Where a town hall may stand at the start of a melee game.
    pub fn sites(&self) -> Sites {
        let units: Vec<Obstacle> = self
            .neutral_units()
            .map(|u| Obstacle {
                unit_id: u.unit_id,
                pos: (u.x, u.y),
                amount: u.resources,
            })
            .collect();
        Sites::new(
            self.setup.width,
            self.setup.height,
            self.terrain.tile_flags(),
            &units,
        )
    }

    /// Every base as found from the resources alone, start locations not considered, by the
    /// town hall's row, then column.
    pub fn expansions(&self) -> Vec<Base> {
        find_bases(&self.sites(), &self.resources())
            .into_iter()
            .map(|f| base(depot_center(f.site), None, &f.resources))
            .collect()
    }

    /// Every base of the map: those of the start locations first, in file order, then the
    /// others by the town hall's row, then column.
    ///
    /// A start location's base is the one found whose resources come nearest the start
    /// location's town hall footprint, within [`START_REACH`] pixels; its town hall stands on
    /// the start location. A start location with no resources that near has no base.
    pub fn bases(&self) -> Vec<Base> {
        let mut others = find_bases(&self.sites(), &self.resources());
        let mut bases = Vec::new();
        for (i, s) in self.start_locations().enumerate() {
            let (tx, ty) = depot_tile((s.x, s.y));
            let hall = Rect::depot((i32::from(tx), i32::from(ty)));
            let nearest = others
                .iter()
                .enumerate()
                .filter_map(|(j, f)| {
                    let gap = f.resources.iter().map(|r| hall.gap(r.rect())).min()?;
                    Some((gap, j))
                })
                .filter(|&(gap, _)| gap <= START_REACH)
                .min();
            if let Some((_, j)) = nearest {
                let f = others.remove(j);
                bases.push(base((s.x, s.y), Some(i as u8), &f.resources));
            }
        }
        bases.extend(
            others
                .into_iter()
                .map(|f| base(depot_center(f.site), None, &f.resources)),
        );
        bases
    }
}

/// A base from its town hall's center and the resources worked from it: mineral fields nearest
/// the town hall first, geysers in the order given.
pub fn base(depot: (u16, u16), start: Option<u8>, resources: &[Resource]) -> Base {
    let mut minerals: Vec<_> = resources
        .iter()
        .filter(|r| !r.is_geyser())
        .map(|r| r.pos)
        .collect();
    minerals.sort_by_key(|&m| (distance_squared(depot, m), m));
    let geysers = resources
        .iter()
        .filter(|r| r.is_geyser())
        .map(|r| r.pos)
        .collect();
    Base {
        depot,
        start,
        minerals,
        geysers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINERAL: u16 = 0xb0;
    const CRITTER: u16 = 0x5a;

    fn mineral(x: u16, y: u16, amount: u32) -> Resource {
        Resource {
            unit_id: MINERAL,
            pos: (x, y),
            amount,
        }
    }

    fn geyser(x: u16, y: u16) -> Resource {
        Resource {
            unit_id: GEYSER,
            pos: (x, y),
            amount: 5000,
        }
    }

    /// Open buildable ground, `size` tiles square, holding `resources` and `others`.
    fn open(size: u16, resources: &[Resource], others: &[(u16, (u16, u16))]) -> Sites {
        let flags = vec![0; usize::from(size) * usize::from(size)];
        let mut units: Vec<Obstacle> = resources
            .iter()
            .map(|r| Obstacle {
                unit_id: r.unit_id,
                pos: r.pos,
                amount: r.amount,
            })
            .collect();
        units.extend(others.iter().map(|&(unit_id, pos)| Obstacle {
            unit_id,
            pos,
            amount: 0,
        }));
        Sites::new(size, size, &flags, &units)
    }

    #[test]
    fn a_resource_keeps_a_town_hall_three_tiles_away() {
        // The field's box is x 288..=351, y 304..=335: tiles 9 and 10 of row 9 and 10.
        let sites = open(30, &[mineral(320, 320, 1500)], &[]);
        assert!(sites.is_legal((14, 9)));
        assert!(!sites.is_legal((13, 9)));
        assert!(sites.is_legal((2, 9)));
        assert!(!sites.is_legal((3, 9)));
        // Below: the box's bottom 335 must stay under Y - 96 for the hall's top row Y.
        assert!(sites.is_legal((9, 14)));
        assert!(!sites.is_legal((9, 13)));
        // Above: its top 304 must reach Y + 128 of the hall's bottom row or past it.
        assert!(sites.is_legal((9, 3)));
        assert!(!sites.is_legal((9, 4)));
    }

    #[test]
    fn a_blocker_keeps_only_its_footprint() {
        let sites = open(30, &[mineral(320, 320, 8)], &[]);
        assert!(sites.is_legal((11, 9)));
        assert!(!sites.is_legal((10, 9)));
        assert!(sites.is_legal((5, 10)));
        assert!(!sites.is_legal((6, 10)));
    }

    #[test]
    fn terrain_bounds_and_ground_units_close_tiles() {
        let mut flags = vec![0; 30 * 30];
        flags[10 * 30 + 10] = bit::UNBUILDABLE;
        let sites = Sites::new(30, 30, &flags, &[]);
        assert!(!sites.is_legal((7, 8)));
        assert!(sites.is_legal((6, 8)));
        assert!(sites.is_legal((26, 27)));
        assert!(!sites.is_legal((27, 27)));
        assert!(!sites.is_legal((-1, 0)));

        // A critter standing at (480, 480) overlaps tile (15, 15).
        let sites = open(30, &[], &[(CRITTER, (480, 480))]);
        assert!(!sites.is_legal((12, 13)));
        assert!(sites.is_legal((16, 16)));
    }

    #[test]
    fn single_linkage_joins_through_neighbors() {
        // Boxes 64 wide: 128 apart is linked, 129 is not.
        let r = [
            mineral(100, 100, 1500),
            mineral(291, 100, 1500),
            mineral(482, 100, 1500),
            mineral(674, 100, 1500),
        ];
        assert_eq!(clusters(&r, LINK), vec![vec![0, 1, 2], vec![3]]);
    }

    #[test]
    fn a_line_is_worked_from_the_middle_three_tiles_off() {
        let line: Vec<Resource> = (0..4).map(|i| mineral(320 + 64 * i, 96, 1500)).collect();
        let sites = open(30, &line, &[]);
        assert_eq!(best_site(&sites, &line), Some((11, 7)));
    }

    #[test]
    fn geysers_count_twice() {
        let site = (5, 5);
        // The hall spans x 160..=287; the geyser's box begins 97 pixels past it.
        let near = [geyser(287 + 97 + 64, 208)];
        let (edge, _) = score(site, &near);
        assert_eq!(edge, 2.0 * 97.0);
    }

    #[test]
    fn what_makes_a_base() {
        // A wall of blockers, a lone full field and a mineral-only pair are no bases; a line with
        // a geyser set apart is one base, worked from between them.
        let mut resources: Vec<Resource> = (0..6).map(|i| mineral(1600 + 64 * i, 160, 8)).collect();
        resources.push(mineral(160, 1600, 1500));
        resources.extend([mineral(1600, 1600, 1400), mineral(1664, 1600, 1400)]);
        let line: Vec<Resource> = (0..8).map(|i| mineral(320, 320 + 32 * i, 1500)).collect();
        resources.extend(&line);
        resources.push(geyser(800, 400));
        let sites = open(64, &resources, &[]);
        let found = find_bases(&sites, &resources);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].resources.len(), 9);
        let (tx, _) = found[0].site;
        // The line's boxes end at x 351 and the geyser's begins at 736, so the hall's left
        // column may be 14 to 16; eight fields outweigh the geyser counted twice.
        assert_eq!(tx, 14);
    }

    #[test]
    fn depot_tiles_and_centers_agree() {
        assert_eq!(depot_center((7, 6)), (288, 240));
        assert_eq!(depot_tile((288, 240)), (7, 6));
    }
}
