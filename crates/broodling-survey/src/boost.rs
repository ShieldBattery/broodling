//! The search for the commands that shorten a worker's trips.
//!
//! A worker's gathering orders act only at its order gate, every ninth frame
//! (`docs/spec/gathering.md` 1.3): a worker that reaches its patch or its town hall between two
//! gates stands until the next. A command activates an order and so restarts the gate's count,
//! which moves every later gate. Given at the right frame of a trip, a Return Cargo (or a right
//! click on the patch the worker is already walking to) puts a gate on the frame the worker
//! arrives, and the wait is gone.
//!
//! A Return Cargo also sends the worker to the town hall anew from where it stands, which can
//! change where it hands in and so the walk back out.
//!
//! Nothing of that is assumed here. A trip, from one pickup to the next, is two legs: back to
//! the town hall and out to the patch. It is searched by playing it: the game is copied, a
//! command given on one frame of a leg, and the copy played on, for every frame of the leg
//! back and, after each, the frames of the leg out. The handing in that comes soonest is not
//! always the best start for the walk out, so a trip is judged whole, by when the worker next
//! starts to mine; the few soonest are played to their pickups and searched on (a beam). One
//! command a leg at most. What the search finds is a floor on what commands can gain.

use broodling_core::Game;
use broodling_rules::OrderId;

use crate::field::{ACTIONS_PER_FRAME, Action, Cast, Field, due};

/// Move to minerals, the order of a worker on its way to a patch.
const MOVE_TO_MINERALS: OrderId = OrderId(0x55);
/// Mining minerals, with its state while the worker digs.
const MINING: OrderId = OrderId(0x57);
const DIGGING: u8 = 5;
/// How far past a trip's start the search looks for its end.
const LOOKAHEAD: u32 = 900;
/// The pickups kept at each step of the search.
pub const BEAM: usize = 1;
/// The trips played from where the worker starts to mine to its pickup, the soonest ones.
const FINISHED: usize = 3;
/// The frames of the leg out that are tried, counted from the handing in. A command there
/// restarts the worker's gate, so frames nine apart do the same: two periods cover every case
/// and the leg's start, where the worker is still turning.
const OUT_FRAMES: u32 = 18;
/// How far behind the soonest a game may be and still be kept: one period of the order gate,
/// past which a later start cannot end sooner.
const BEHIND: u32 = 9;

/// Which legs of a trip may be given a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Legs {
    /// To the patch: a right click on the patch the worker is walking to.
    pub out: bool,
    /// Back to the town hall: Return Cargo.
    pub back: bool,
}

impl Legs {
    /// No commands after the first: the workers left alone.
    pub const NONE: Self = Self {
        out: false,
        back: false,
    };
    /// Return Cargo only, the command players use.
    pub const RETURN: Self = Self {
        out: false,
        back: true,
    };
    /// Both legs.
    pub const BOTH: Self = Self {
        out: true,
        back: true,
    };
}

pub(crate) fn carries(game: &Game, cast: &Cast, worker: u16) -> bool {
    game.units[cast.workers[usize::from(worker)]]
        .worker
        .cargo_flags
        != 0
}

fn digging(game: &Game, cast: &Cast, worker: u16) -> bool {
    let unit = &game.units[cast.workers[usize::from(worker)]];
    unit.order == MINING && unit.order_state == DIGGING
}

/// A point of a worker's trip.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Point {
    /// The worker has its cargo.
    Pickup,
    /// The worker has handed its cargo in.
    Deposit,
    /// The worker has started to dig.
    Dig,
}

/// Plays `game` with the commands of `plan` until `worker` is at `point`; false if the frame
/// counter reaches `limit` first.
fn play_to(
    game: &mut Game,
    cast: &Cast,
    plan: &[(u32, Action)],
    worker: u16,
    point: Point,
    limit: u32,
) -> bool {
    let there = |game: &Game| match point {
        Point::Pickup => carries(game, cast, worker),
        Point::Deposit => !carries(game, cast, worker),
        Point::Dig => digging(game, cast, worker),
    };
    while game.frame < limit {
        cast.step(game, &due(plan, game.frame));
        if there(game) {
            return true;
        }
    }
    false
}

/// The command that may shorten `worker`'s current leg if given now: Return Cargo while it
/// carries, a right click on its patch while it walks there.
fn candidate(game: &Game, cast: &Cast, worker: u16, carrying: bool) -> Option<Action> {
    if carrying {
        return Some(Action::Return { worker });
    }
    let unit = &game.units[cast.workers[usize::from(worker)]];
    if unit.order != MOVE_TO_MINERALS {
        return None;
    }
    cast.patch_of(unit.order_target.unit)
        .map(|patch| Action::Gather { worker, patch })
}

/// A game at a point of the worker's trip, and the commands that brought it there.
struct Node {
    game: Game,
    commands: Vec<(u32, Action)>,
}

/// The soonest games found at one point of a trip, soonest first, one for each place the worker
/// stands and way it faces there.
struct Soonest<'a> {
    cast: &'a Cast,
    worker: u16,
    width: usize,
    kept: Vec<Node>,
    /// Games to reuse.
    spare: &'a mut Vec<Game>,
}

impl Soonest<'_> {
    /// The frame counter a game must be before to be kept: the last kept one's when the list is
    /// full, and never more than [`BEHIND`] past the soonest.
    fn bar(&self, limit: u32) -> u32 {
        let near = self.kept.first().map_or(limit, |n| n.game.frame + BEHIND);
        let last = match self.kept.last() {
            Some(n) if self.kept.len() == self.width => n.game.frame,
            _ => limit,
        };
        limit.min(near).min(last)
    }

    /// Keeps `game` if it is among the soonest. Where a kept game has the worker in the same
    /// place facing the same way, only the sooner of the two stays.
    fn offer(&mut self, game: &Game, commands: impl FnOnce() -> Vec<(u32, Action)>) {
        let slot = self.cast.workers[usize::from(self.worker)];
        let place = |g: &Game| {
            (
                g.units[slot].flingy.exact_position,
                g.units[slot].flingy.facing,
            )
        };
        if game.frame >= self.bar(u32::MAX) {
            return;
        }
        if let Some(i) = self.kept.iter().position(|n| place(&n.game) == place(game)) {
            if self.kept[i].game.frame <= game.frame {
                return;
            }
            self.spare.push(self.kept.remove(i).game);
        }
        let mut kept = self.spare.pop().unwrap_or_else(|| game.copy_buffer());
        kept.copy_from(game);
        let commands = commands();
        let at = self
            .kept
            .partition_point(|n| (n.game.frame, n.commands.len()) <= (game.frame, commands.len()));
        self.kept.insert(
            at,
            Node {
                game: kept,
                commands,
            },
        );
        if self.kept.len() > self.width {
            self.spare.extend(self.kept.pop().map(|n| n.game));
        }
    }
}

/// The search's scratch games.
struct Scratch {
    /// Walks the leg back, a frame at a time.
    back: Game,
    /// A game at its handing in.
    handed: Game,
    /// Walks the leg out.
    out: Game,
    probe: Game,
}

/// The commands for `worker` that make its trips shortest, searched from `field`'s game as it
/// is until the frame counter `until`, with the field's planned commands in play. `legs` says
/// which legs may take a command and `width` how many pickups are searched on ([`BEAM`]).
///
/// The worker must be on its way to a patch of its own, or on a later trip to it.
pub fn search(
    field: &Field,
    worker: u16,
    until: u32,
    legs: Legs,
    width: usize,
) -> Vec<(u32, Action)> {
    let cast = &field.cast;
    let plan = field.planned();
    let buffer = || field.game.copy_buffer();
    let mut scratch = Scratch {
        back: buffer(),
        handed: buffer(),
        out: buffer(),
        probe: buffer(),
    };
    let mut spare = Vec::new();
    let mut root = buffer();
    root.copy_from(&field.game);
    if !carries(&root, cast, worker)
        && !play_to(
            &mut root,
            cast,
            plan,
            worker,
            Point::Pickup,
            field.game.frame + LOOKAHEAD,
        )
    {
        return Vec::new();
    }
    let mut level = vec![Node {
        game: root,
        commands: Vec::new(),
    }];
    let mut found = Vec::new();
    while level.first().is_some_and(|n| n.game.frame < until) {
        let mut pickups = Soonest {
            cast,
            worker,
            width,
            kept: Vec::new(),
            spare: &mut spare,
        };
        for node in &level {
            let limit = node.game.frame + LOOKAHEAD;
            let mut digs = Soonest {
                cast,
                worker,
                width: FINISHED,
                kept: Vec::new(),
                spare: pickups.spare,
            };
            trip(
                &node.game,
                cast,
                plan,
                worker,
                legs,
                limit,
                &mut scratch,
                &mut digs,
            );
            let digs = digs.kept;
            for mut dig in digs {
                if play_to(&mut dig.game, cast, plan, worker, Point::Pickup, limit) {
                    pickups.offer(&dig.game, || {
                        let mut commands = node.commands.clone();
                        commands.append(&mut dig.commands);
                        commands
                    });
                }
                pickups.spare.push(dig.game);
            }
        }
        let kept = pickups.kept;
        spare.extend(level.drain(..).map(|n| n.game));
        level = kept;
        if let Some(best) = level.first() {
            found.clone_from(&best.commands);
        }
    }
    found
}

/// Every way of making one trip from `pickup`, each played to where the worker starts to dig
/// and offered to `digs` with its commands.
#[allow(clippy::too_many_arguments)] // The search's whole context, passed once.
fn trip(
    pickup: &Game,
    cast: &Cast,
    plan: &[(u32, Action)],
    worker: u16,
    legs: Legs,
    limit: u32,
    scratch: &mut Scratch,
    digs: &mut Soonest<'_>,
) {
    let Scratch {
        back,
        handed,
        out,
        probe,
    } = scratch;
    // The leg out from `handed`, with no command and with one on each frame tried.
    let mut leg_out = |handed: &Game, first: Option<(u32, Action)>, digs: &mut Soonest<'_>| {
        let commands = |second: Option<(u32, Action)>| first.into_iter().chain(second).collect();
        probe.copy_from(handed);
        if play_to(probe, cast, plan, worker, Point::Dig, digs.bar(limit)) {
            digs.offer(probe, || commands(None));
        }
        if !legs.out {
            return;
        }
        out.copy_from(handed);
        while out.frame < handed.frame + OUT_FRAMES && out.frame + 1 < digs.bar(limit) {
            let now = due(plan, out.frame);
            match candidate(out, cast, worker, false) {
                Some(action) if now.len() < ACTIONS_PER_FRAME => {
                    probe.copy_from(out);
                    let mut with = now.clone();
                    with.push(action);
                    cast.step(probe, &with);
                    if play_to(probe, cast, plan, worker, Point::Dig, digs.bar(limit)) {
                        digs.offer(probe, || commands(Some((out.frame, action))));
                    }
                }
                _ => {}
            }
            cast.step(out, &now);
            if digging(out, cast, worker) {
                break;
            }
        }
    };
    // The leg back with no command.
    handed.copy_from(pickup);
    if play_to(handed, cast, plan, worker, Point::Deposit, digs.bar(limit)) {
        leg_out(handed, None, digs);
    }
    if !legs.back {
        return;
    }
    // The leg back with a Return Cargo on each of its frames.
    back.copy_from(pickup);
    while back.frame + 1 < digs.bar(limit) {
        let now = due(plan, back.frame);
        match candidate(back, cast, worker, true) {
            Some(action) if now.len() < ACTIONS_PER_FRAME => {
                handed.copy_from(back);
                let mut with = now.clone();
                with.push(action);
                cast.step(handed, &with);
                if !carries(handed, cast, worker)
                    || play_to(handed, cast, plan, worker, Point::Deposit, digs.bar(limit))
                {
                    leg_out(handed, Some((back.frame, action)), digs);
                }
            }
            _ => {}
        }
        cast.step(back, &now);
        if !carries(back, cast, worker) {
            break;
        }
    }
}
