//! Round 4's start locations (`super::games`): each round 3 map's start locations and the
//! resources of the base at each, read from the map's `UNIT` by a probe (not committed) and
//! committed as coordinates only. Every mineral field holds 1500 and every geyser 5000, as the
//! maps place them.
//!
//! A start's four workers stand where the start puts them, which the same probe read from the
//! engine's start on every start of these maps: in a row 56 px below a Command Center or Nexus,
//! and around the Hatchery's larvae for Zerg. A `unit` line at each of those points names the
//! worker there.

use super::sites::Point;

/// A start location and its base's resources: mineral fields (type and position) and geyser.
pub(super) struct Start {
    pub at: Point,
    pub minerals: &'static [(u16, Point)],
    pub geyser: Point,
}

/// A map with its start locations, in `super::sites::MAPS` order.
pub(super) struct MapStarts {
    pub file: &'static str,
    pub starts: &'static [Start],
}

/// The starting workers' offsets from the start location, by race.
pub(super) const WORKER_OFFSETS: [[Point; 4]; 3] = [
    [(64, 18), (48, 48), (24, 48), (-40, 48)],
    [(24, 56), (0, 56), (-24, 56), (-48, 56)],
    [(24, 56), (0, 56), (-24, 56), (-48, 56)],
];

/// The Hatchery's two starting larvae stand together this far below the start.
pub(super) const LARVA_OFFSET: Point = (0, 42);

pub(super) const MAPS: [MapStarts; 3] = [
    MapStarts {
        file: "ladder/(4)Lost Temple.scm",
        starts: &[
            Start {
                at: (2016, 240),
                minerals: &[
                    (0xb1, (2048, 48)),
                    (0xb1, (1920, 48)),
                    (0xb0, (1984, 48)),
                    (0xb2, (2112, 48)),
                    (0xb1, (2144, 80)),
                    (0xb1, (2016, 80)),
                    (0xb0, (1888, 80)),
                    (0xb1, (1824, 112)),
                ],
                geyser: (1792, 224),
            },
            Start {
                at: (3808, 912),
                minerals: &[
                    (0xb1, (4000, 784)),
                    (0xb0, (4032, 816)),
                    (0xb0, (4032, 880)),
                    (0xb1, (4000, 912)),
                    (0xb2, (4032, 944)),
                    (0xb1, (4032, 1008)),
                    (0xb0, (4000, 1040)),
                    (0xb2, (3968, 1072)),
                ],
                geyser: (3776, 736),
            },
            Start {
                at: (288, 2864),
                minerals: &[
                    (0xb2, (96, 2736)),
                    (0xb1, (64, 2768)),
                    (0xb0, (64, 2832)),
                    (0xb1, (96, 2864)),
                    (0xb2, (64, 2896)),
                    (0xb1, (64, 2928)),
                    (0xb1, (96, 2992)),
                    (0xb0, (128, 3024)),
                ],
                geyser: (288, 2688),
            },
            Start {
                at: (960, 3856),
                minerals: &[
                    (0xb1, (768, 3952)),
                    (0xb2, (768, 3984)),
                    (0xb2, (992, 4016)),
                    (0xb0, (928, 4016)),
                    (0xb2, (1088, 4016)),
                    (0xb1, (832, 4016)),
                    (0xb1, (1024, 4048)),
                    (0xb1, (864, 4048)),
                ],
                geyser: (736, 3840),
            },
        ],
    },
    MapStarts {
        file: "ladder/(4)Proving Grounds.scm",
        starts: &[
            Start {
                at: (512, 304),
                minerals: &[
                    (0xb1, (416, 112)),
                    (0xb0, (352, 144)),
                    (0xb1, (320, 176)),
                    (0xb2, (320, 208)),
                    (0xb0, (288, 240)),
                    (0xb1, (320, 272)),
                    (0xb1, (288, 304)),
                    (0xb0, (320, 336)),
                ],
                geyser: (608, 128),
            },
            Start {
                at: (3840, 560),
                minerals: &[
                    (0xb0, (3936, 368)),
                    (0xb0, (3808, 368)),
                    (0xb2, (3872, 368)),
                    (0xb1, (4000, 400)),
                    (0xb1, (3840, 400)),
                    (0xb1, (3744, 400)),
                    (0xb1, (4032, 432)),
                    (0xb2, (4032, 464)),
                ],
                geyser: (3936, 736),
            },
            Start {
                at: (384, 3632),
                minerals: &[
                    (0xb1, (256, 3472)),
                    (0xb2, (192, 3504)),
                    (0xb0, (160, 3536)),
                    (0xb1, (192, 3568)),
                    (0xb2, (160, 3632)),
                    (0xb0, (192, 3664)),
                    (0xb0, (160, 3696)),
                    (0xb2, (192, 3728)),
                ],
                geyser: (480, 3808),
            },
            Start {
                at: (3584, 3728),
                minerals: &[
                    (0xb0, (3776, 3728)),
                    (0xb1, (3808, 3760)),
                    (0xb2, (3776, 3792)),
                    (0xb0, (3808, 3824)),
                    (0xb1, (3776, 3856)),
                    (0xb1, (3648, 3888)),
                    (0xb0, (3744, 3888)),
                    (0xb1, (3680, 3920)),
                ],
                geyser: (3520, 3904),
            },
        ],
    },
    MapStarts {
        file: "(2)River Crossing.scm",
        starts: &[
            Start {
                at: (1504, 7984),
                minerals: &[
                    (0xb0, (1312, 7920)),
                    (0xb1, (1280, 7952)),
                    (0xb2, (1248, 7984)),
                    (0xb2, (1280, 8016)),
                    (0xb1, (1312, 8048)),
                    (0xb0, (1312, 8080)),
                ],
                geyser: (1728, 7968),
            },
            Start {
                at: (1536, 144),
                minerals: &[
                    (0xb0, (1728, 80)),
                    (0xb1, (1760, 112)),
                    (0xb2, (1728, 144)),
                    (0xb1, (1728, 176)),
                    (0xb0, (1760, 208)),
                    (0xb0, (1728, 240)),
                ],
                geyser: (1312, 128),
            },
        ],
    },
];
