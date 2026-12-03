//! Round 3's terrain stations: points on three Blizzard melee maps, picked offline from each
//! map's terrain and committed as coordinates only (no map bytes).
//!
//! How they were picked: a probe (not committed) built a blank scenario's replay on each map, read
//! its terrain through `broodling_load::game_setup_from_replay` and
//! `broodling_core::terrain::Terrain`, and looked at the map minitile by minitile (8 px): walkable
//! or not, and the class (low, mid, high) of the region under it. Clearance is the distance to the
//! nearest unwalkable minitile, or to one of another class.
//!
//! - A **ramp** is where walkable regions of different classes touch. Its ends are the nearest
//!   minitiles on either side with 48 px of clearance in their own class (`a` on top, `b` at the
//!   bottom); `mid` is the middle of the boundary. The ramps here are 48 to 64 px wide.
//! - A **cliff** pairs a high point with a lower one 96 to 160 px away, both with 40 px of
//!   clearance, whose walk around through the nearest crossing is at least four times as long
//!   (`a` high, `b` low, `mid` between).
//! - A **choke** joins two open areas (clearance 40 px or more) of one class through a passage
//!   of clearance 16 to 32 px, that is 32 to 64 px wide, within 192 px; `mid` is its middle and `a`
//!   and `b` the nearest points of each area with 48 px of clearance.
//! - **Spots** are the top-left tiles of a 4 by 3 tile footprint near each end, walkable,
//!   buildable and of the end's class, 96 to 224 px from it on the side away from `mid`; (0, 0)
//!   where none was found.
//! - **Bases** are worker station origins (`super::workers`): the rectangle from (x - 224, y - 16)
//!   to (x + 224, y + 368) is walkable and of one class, and origins are 704 px apart in x or y.
//!
//! Every point is at least 128 px from the map's edges. Before the sites were kept, a lone
//! Zergling and a lone Dragoon were sent across every ramp and choke both ways in the engine, and
//! each arrived within 120 frames.

/// What a site is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SiteKind {
    Ramp,
    Cliff,
    Choke,
}

use SiteKind::{Choke, Cliff, Ramp};

/// A pixel position.
pub(super) type Point = (i32, i32);

/// A station's place: its two ends, the point between them and a building spot by each end.
#[derive(Clone, Copy, Debug)]
pub(super) struct Site {
    pub kind: SiteKind,
    /// The ramp's top, the cliff's high side, or one side of the choke.
    pub a: Point,
    /// The ramp's bottom, the cliff's low side, or the choke's other side.
    pub b: Point,
    pub mid: Point,
    /// Top-left tiles of a 4 by 3 footprint by `a` and by `b`; (0, 0) for none.
    pub spots: [Point; 2],
}

const fn site(kind: SiteKind, a: Point, b: Point, mid: Point, spots: [Point; 2]) -> Site {
    Site {
        kind,
        a,
        b,
        mid,
        spots,
    }
}

/// A map, its size in pixels, its sites and its worker bases.
pub(super) struct MapSites {
    pub file: &'static str,
    pub width: i32,
    pub height: i32,
    pub sites: &'static [Site],
    pub bases: &'static [Point],
}

pub(super) const MAPS: [MapSites; 3] = [
    MapSites {
        file: "ladder/(4)Lost Temple.scm",
        width: 4096,
        height: 4096,
        sites: &LOST_TEMPLE,
        bases: &[
            (1760, 176),
            (2880, 656),
            (3616, 784),
            (1952, 944),
            (928, 1520),
            (672, 2320),
            (2080, 2352),
            (1376, 3376),
        ],
    },
    MapSites {
        file: "ladder/(4)Proving Grounds.scm",
        width: 4096,
        height: 4096,
        sites: &PROVING_GROUNDS,
        bases: &[
            (448, 176),
            (3552, 176),
            (1376, 720),
            (384, 3280),
            (3680, 3280),
        ],
    },
    MapSites {
        file: "(2)River Crossing.scm",
        width: 3072,
        height: 8192,
        sites: &RIVER_CROSSING,
        bases: &[
            (480, 176),
            (1184, 176),
            (1888, 176),
            (608, 1328),
            (1312, 1712),
            (2656, 2096),
            (1440, 2416),
            (1504, 3120),
            (608, 3152),
            (2656, 3376),
            (1888, 4272),
            (864, 4464),
            (2592, 5136),
            (1376, 5168),
            (1504, 5872),
            (2528, 5872),
            (384, 6064),
            (1696, 6576),
            (928, 7152),
            (2400, 7216),
        ],
    },
];

#[rustfmt::skip] // One site a line, as the probe printed them.
const LOST_TEMPLE: [Site; 21] = [
    site(Ramp, (3636, 1676), (3508, 1804), (3568, 1794), [(114, 49), (108, 58)]),
    site(Ramp, (372, 2028), (244, 2156), (298, 2140), [(12, 60), (6, 69)]),
    site(Ramp, (1868, 3468), (1996, 3596), (1936, 3586), [(54, 105), (60, 114)]),
    site(Ramp, (2572, 556), (2700, 684), (2645, 668), [(76, 14), (82, 23)]),
    site(Cliff, (2660, 292), (2788, 196), (2724, 244), [(78, 8), (88, 6)]),
    site(Cliff, (3364, 900), (3228, 836), (3296, 868), [(105, 29), (96, 26)]),
    site(Cliff, (3172, 1124), (3092, 1028), (3132, 1076), [(99, 36), (93, 28)]),
    site(Cliff, (356, 1956), (300, 1852), (328, 1904), [(13, 60), (5, 54)]),
    site(Cliff, (612, 1988), (588, 1836), (600, 1912), [(19, 63), (14, 54)]),
    site(Cliff, (900, 2340), (996, 2236), (948, 2288), [(28, 74), (32, 67)]),
    site(Cliff, (420, 2372), (348, 2268), (384, 2320), [(13, 75), (5, 69)]),
    site(Cliff, (132, 2404), (132, 2268), (132, 2336), [(4, 76), (4, 67)]),
    site(Cliff, (1124, 2532), (1252, 2436), (1188, 2484), [(30, 78), (40, 76)]),
    site(Cliff, (1636, 3172), (1580, 3068), (1608, 3120), [(51, 100), (45, 92)]),
    site(Cliff, (1924, 3364), (2012, 3260), (1968, 3312), [(55, 104), (64, 100)]),
    site(Cliff, (1188, 3396), (1132, 3292), (1160, 3344), [(37, 107), (31, 99)]),
    site(Cliff, (932, 3460), (884, 3356), (908, 3408), [(29, 109), (28, 101)]),
    site(Choke, (740, 300), (604, 412), (676, 324), [(24, 6), (16, 15)]),
    site(Choke, (492, 532), (284, 700), (388, 620), [(16, 13), (4, 16)]),
    site(Choke, (3684, 3516), (3476, 3692), (3580, 3588), [(112, 105), (0, 0)]),
    site(Choke, (3428, 3732), (3556, 3900), (3484, 3836), [(0, 0), (114, 117)]),
];

#[rustfmt::skip] // One site a line, as the probe printed them.
const PROVING_GROUNDS: [Site; 19] = [
    site(Ramp, (2612, 1292), (2484, 1420), (2538, 1403), [(82, 37), (76, 46)]),
    site(Ramp, (1292, 1644), (1420, 1772), (1360, 1762), [(36, 48), (42, 57)]),
    site(Ramp, (1548, 2412), (1676, 2540), (1621, 2524), [(44, 72), (50, 81)]),
    site(Ramp, (2764, 2316), (2892, 2444), (2832, 2434), [(80, 71), (92, 75)]),
    site(Cliff, (2788, 996), (2740, 892), (2764, 944), [(87, 32), (86, 24)]),
    site(Cliff, (3044, 1092), (3084, 956), (3064, 1024), [(95, 35), (90, 25)]),
    site(Cliff, (1252, 1188), (1204, 1084), (1228, 1136), [(39, 38), (38, 30)]),
    site(Cliff, (996, 1252), (940, 1148), (968, 1200), [(31, 40), (25, 32)]),
    site(Cliff, (1508, 1252), (1468, 1124), (1488, 1188), [(47, 40), (47, 33)]),
    site(Cliff, (3204, 1316), (3348, 1252), (3276, 1284), [(95, 40), (106, 38)]),
    site(Cliff, (1700, 1540), (1812, 1436), (1756, 1488), [(48, 44), (58, 43)]),
    site(Cliff, (2468, 2244), (2556, 2132), (2512, 2188), [(77, 71), (81, 65)]),
    site(Cliff, (1380, 2340), (1324, 2236), (1352, 2288), [(39, 74), (36, 69)]),
    site(Cliff, (1124, 2532), (1004, 2444), (1064, 2488), [(35, 80), (26, 76)]),
    site(Cliff, (2980, 2628), (2924, 2524), (2952, 2576), [(89, 83), (90, 74)]),
    site(Cliff, (2692, 2660), (2772, 2556), (2732, 2608), [(84, 84), (90, 76)]),
    site(Cliff, (932, 2756), (804, 2684), (868, 2720), [(30, 86), (20, 83)]),
    site(Cliff, (1476, 2756), (1556, 2652), (1516, 2704), [(41, 85), (50, 81)]),
    site(Choke, (2452, 3692), (2596, 3836), (2524, 3756), [(71, 114), (74, 120)]),
];

#[rustfmt::skip] // One site a line, as the probe printed them.
const RIVER_CROSSING: [Site; 28] = [
    site(Ramp, (460, 4620), (588, 4748), (533, 4732), [(10, 141), (16, 150)]),
    site(Ramp, (332, 3020), (460, 3148), (405, 3131), [(6, 91), (12, 100)]),
    site(Ramp, (2868, 3148), (2740, 3276), (2800, 3266), [(86, 94), (84, 104)]),
    site(Ramp, (2740, 4492), (2612, 4620), (2672, 4610), [(88, 139), (80, 146)]),
    site(Cliff, (2788, 1828), (2732, 1732), (2760, 1780), [(87, 58), (85, 50)]),
    site(Cliff, (2596, 2052), (2460, 1980), (2528, 2016), [(81, 65), (73, 58)]),
    site(Cliff, (132, 2276), (132, 2140), (132, 2208), [(4, 72), (4, 63)]),
    site(Cliff, (2340, 2628), (2204, 2564), (2272, 2596), [(74, 79), (64, 80)]),
    site(Cliff, (324, 2756), (420, 2652), (372, 2704), [(10, 87), (13, 79)]),
    site(Cliff, (2020, 2788), (1964, 2684), (1992, 2736), [(63, 88), (57, 80)]),
    site(Cliff, (580, 2820), (588, 2684), (584, 2752), [(18, 89), (14, 80)]),
    site(Cliff, (868, 2820), (900, 2700), (884, 2760), [(22, 87), (27, 80)]),
    site(Cliff, (2372, 3268), (2468, 3396), (2420, 3332), [(70, 98), (77, 107)]),
    site(Cliff, (2724, 4452), (2732, 4324), (2728, 4388), [(88, 139), (78, 134)]),
    site(Cliff, (452, 4548), (532, 4444), (492, 4496), [(9, 141), (18, 137)]),
    site(Cliff, (2852, 4804), (2780, 4700), (2816, 4752), [(85, 151), (81, 146)]),
    site(Cliff, (2596, 4900), (2612, 4780), (2604, 4840), [(82, 153), (82, 146)]),
    site(Cliff, (932, 5060), (884, 4956), (908, 5008), [(25, 159), (28, 151)]),
    site(Cliff, (1828, 5060), (1780, 4956), (1804, 5008), [(57, 159), (56, 151)]),
    site(Cliff, (228, 5092), (340, 4988), (284, 5040), [(3, 160), (11, 152)]),
    site(Cliff, (548, 5124), (500, 5020), (524, 5072), [(13, 161), (16, 153)]),
    site(Cliff, (2468, 5124), (2412, 5020), (2440, 5072), [(77, 161), (71, 153)]),
    site(Cliff, (2052, 5188), (2132, 5052), (2092, 5120), [(64, 163), (67, 154)]),
    site(Cliff, (932, 5636), (1044, 5532), (988, 5584), [(24, 175), (33, 169)]),
    site(Cliff, (1956, 5700), (1820, 5636), (1888, 5668), [(62, 178), (52, 176)]),
    site(Cliff, (1060, 5892), (1124, 5756), (1092, 5824), [(28, 183), (35, 176)]),
    site(Choke, (524, 5764), (468, 5708), (500, 5740), [(14, 182), (0, 0)]),
    site(Choke, (244, 740), (332, 684), (300, 716), [(4, 19), (12, 20)]),
];
