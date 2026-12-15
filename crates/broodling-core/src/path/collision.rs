//! FixCollision's choice of response (spec 1.11, `step_unit_movement_fix_collision`), as a function
//! over the two units' plain state. Movement applies the response.

use super::Extents;
use super::slide::{blocker_side, direction_distance};
use crate::finder::FinderBox;
use crate::geom::{Point, approximate_distance, xy_direction};

/// The response, with the rank the hold-back compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Response {
    /// Stop, clear immovable, AtMoveTarget. Rank -2.
    Stop,
    /// Stop as immovable, AtMoveTarget. Rank -1.
    StopImmovable,
    /// Rank 0.
    Repath,
    /// Rank 1.
    RepathMovers,
    /// TurnAndStart with speed 0. Rank 2.
    TurnAndStart,
    /// Rank 3.
    WaitFree,
    /// Store the dodge unit and slide direction in the path. Rank 4.
    SlidePrep(u8),
}

impl Response {
    pub const fn rank(self) -> i32 {
        match self {
            Self::Stop => -2,
            Self::StopImmovable => -1,
            Self::Repath => 0,
            Self::RepathMovers => 1,
            Self::TurnAndStart => 2,
            Self::WaitFree => 3,
            Self::SlidePrep(_) => 4,
        }
    }
}

/// The dodge unit `b` as the ranking reads it. The engine has already checked it exists, is
/// not hidden, is a ground pather that collides, is not the mover and blocks it (else
/// FollowPath).
#[derive(Clone, Copy, Debug)]
pub struct Dodge {
    /// Its current collision box.
    pub collision_box: FinderBox,
    pub position: Point,
    pub extents: Extents,
    pub move_target: Point,
    pub collision_counter: u8,
    /// Flingy flag 2.
    pub moving: bool,
    pub movement_direction: u8,
    pub movement_state: u8,
    pub at_move_target: bool,
}

/// The mover as the ranking reads it.
#[derive(Clone, Copy, Debug)]
pub struct Mover {
    pub position: Point,
    pub collision_box: FinderBox,
    pub extents: Extents,
    pub move_target: Point,
    pub next_waypoint: Point,
    /// Has a move-target unit.
    pub has_target_unit: bool,
    /// `unit_is_within_distance_of_unit(.., 0)` of the move-target unit.
    pub touches_target_unit: bool,
}

/// `unit_is_within_distance_of_unit` with distance 0: boxes that overlap or touch.
pub fn within_zero(a: FinderBox, b: FinderBox) -> bool {
    let gap = |al: i32, ar: i32, bl: i32, br: i32| {
        let g = al - (br + 1);
        if g < 0 { (bl - (ar + 1)).max(0) } else { g }
    };
    approximate_distance(
        gap(a.left, a.right, b.left, b.right),
        gap(a.top, a.bottom, b.top, b.bottom),
    ) <= 0
}

/// `unit_bounds_overlap_unit_type_at_position`: `b`'s box against a type box at `p`.
pub fn overlaps_type_at(b: FinderBox, e: Extents, p: Point) -> bool {
    let (x, y) = (i32::from(p.x), i32::from(p.y));
    b.left - i32::from(e.right) <= x
        && x <= b.right + i32::from(e.left)
        && b.top - i32::from(e.bottom) <= y
        && y <= b.bottom + i32::from(e.top)
}

/// The ranking. `slide` is spec 1.9's blocker slide, asked only where the rule needs it.
pub fn rank(m: &Mover, b: &Dodge, slide: impl FnOnce() -> Option<u8>) -> Response {
    if m.has_target_unit && m.touches_target_unit {
        return Response::Stop;
    }
    let b_at_own = |p: Point| overlaps_type_at(b.extents.box_at(b.move_target), m.extents, p);
    if overlaps_type_at(b.collision_box, m.extents, m.move_target) {
        if !(b.collision_counter < 30 && !b_at_own(m.move_target)) {
            return if m.has_target_unit {
                Response::Repath
            } else {
                Response::StopImmovable
            };
        }
        return rule5(m, b);
    }
    if !overlaps_type_at(b.collision_box, m.extents, m.next_waypoint) {
        let bd = b.movement_direction;
        if b.moving {
            let s = blocker_side(b.collision_box, m.collision_box);
            let wait = match s {
                0 => bd <= 64 || bd >= 192,
                1 => bd <= 128,
                2 => (64..=192).contains(&bd),
                _ => bd == 0 || bd >= 128,
            };
            if wait {
                return Response::WaitFree;
            }
        }
        let state = if b.collision_counter > 2 {
            0x1d
        } else {
            b.movement_state
        };
        if b.at_move_target || !b.moving || state == 0x1d {
            return match slide() {
                Some(d) => Response::SlidePrep(d),
                None => Response::TurnAndStart,
            };
        }
        return if !(0x19..=0x1a).contains(&state) {
            Response::RepathMovers
        } else {
            Response::WaitFree
        };
    }
    if b.collision_counter >= 30 || b_at_own(m.next_waypoint) {
        return Response::Repath;
    }
    rule5(m, b)
}

fn rule5(m: &Mover, b: &Dodge) -> Response {
    let dir = xy_direction(
        i32::from(b.position.x) - i32::from(m.position.x),
        i32::from(b.position.y) - i32::from(m.position.y),
    );
    let card = match b.movement_direction {
        0..32 => 0,
        32..96 => 64,
        96..160 => 128,
        160..224 => 192,
        _ => 0,
    };
    if direction_distance(dir, card) > 64 {
        Response::RepathMovers
    } else {
        Response::WaitFree
    }
}

/// The hold-back: a path under 7 frames old applies nothing for ranks 0 to 2 (the stops, -2
/// and -1, compare unsigned and are never held).
pub fn held_back(r: Response, frame: u32, start_frame: u32) -> bool {
    frame.wrapping_sub(start_frame) < 7 && (r.rank() as u32) <= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: Extents = Extents::new(8, 8, 8, 8);

    fn mover(p: (i16, i16), target: (i16, i16), next: (i16, i16)) -> Mover {
        let position = Point::new(p.0, p.1);
        Mover {
            position,
            collision_box: E.box_at(position),
            extents: E,
            move_target: Point::new(target.0, target.1),
            next_waypoint: Point::new(next.0, next.1),
            has_target_unit: false,
            touches_target_unit: false,
        }
    }

    fn dodge(p: (i16, i16)) -> Dodge {
        let position = Point::new(p.0, p.1);
        Dodge {
            collision_box: E.box_at(position),
            position,
            extents: E,
            move_target: position,
            collision_counter: 0,
            moving: false,
            movement_direction: 0,
            movement_state: 0,
            at_move_target: true,
        }
    }

    #[test]
    fn touching_counts_as_within_zero() {
        let a = E.box_at(Point::new(100, 100));
        assert!(within_zero(a, E.box_at(Point::new(117, 100))));
        assert!(!within_zero(a, E.box_at(Point::new(118, 100))));
    }

    #[test]
    fn a_blocker_at_the_destination_stops_or_repaths() {
        let m = mover((100, 100), (120, 100), (110, 100));
        let mut b = dodge((120, 100));
        b.collision_counter = 30;
        assert_eq!(rank(&m, &b, || None), Response::StopImmovable);
        let mut mt = m;
        mt.has_target_unit = true;
        assert_eq!(rank(&mt, &b, || None), Response::Repath);
        mt.touches_target_unit = true;
        assert_eq!(rank(&mt, &b, || None), Response::Stop);
    }

    #[test]
    fn an_idle_blocker_off_the_next_waypoint_is_slid_around() {
        let m = mover((100, 100), (300, 100), (100, 60));
        let b = dodge((117, 100));
        assert_eq!(rank(&m, &b, || Some(0x40)), Response::SlidePrep(0x40));
        assert_eq!(rank(&m, &b, || None), Response::TurnAndStart);
    }

    #[test]
    fn a_moving_blocker_going_away_is_waited_for() {
        let m = mover((100, 100), (300, 100), (100, 60));
        let mut b = dodge((117, 100));
        b.moving = true;
        b.at_move_target = false;
        b.movement_direction = 64;
        assert_eq!(rank(&m, &b, || unreachable!()), Response::WaitFree);
        b.movement_direction = 192;
        b.movement_state = 0x10;
        assert_eq!(rank(&m, &b, || unreachable!()), Response::RepathMovers);
        b.movement_state = 0x19;
        assert_eq!(rank(&m, &b, || unreachable!()), Response::WaitFree);
    }

    #[test]
    fn rule_five_compares_with_the_cardinal_heading() {
        let m = mover((100, 100), (300, 100), (117, 100));
        let mut b = dodge((117, 100));
        b.move_target = Point::new(400, 400);
        b.movement_direction = 70; // rounds to 64, toward b from m: wait
        assert_eq!(rank(&m, &b, || unreachable!()), Response::WaitFree);
        b.movement_direction = 200; // rounds to 192, against: repath
        assert_eq!(rank(&m, &b, || unreachable!()), Response::RepathMovers);
    }

    #[test]
    fn hold_back_spares_the_stops() {
        assert!(held_back(Response::Repath, 10, 5));
        assert!(!held_back(Response::Repath, 12, 5));
        assert!(!held_back(Response::Stop, 10, 5));
        assert!(!held_back(Response::WaitFree, 10, 5));
    }
}
