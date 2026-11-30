//! Claims about the unit lists and the unit count (kernel spec 2, 3.4 and 5.1).

use super::snap::Snap;
use super::{Claim, Outcome, listed, verdict};

const DISCIPLINE: &str = "kernel 3.4 list discipline";
const COUNT: &str = "kernel 2 unit count vs lists";
const FREE_COUNT: &str = "kernel 5.1 free list size and ends";
const PLAYERS: &str = "unit-creation 3.2 per-player lists";
const ALLOC_HEAD: &str = "kernel 5.1 allocation from the free list head";

pub fn claims(snaps: &[Snap]) -> Vec<Claim> {
    vec![
        Claim::new(DISCIPLINE, discipline(snaps)),
        Claim::new(COUNT, unit_count(snaps)),
        Claim::new(FREE_COUNT, free_list_shape(snaps)),
        Claim::new(PLAYERS, player_lists(snaps)),
        Claim::new(ALLOC_HEAD, allocation_from_head(snaps)),
    ]
}

/// Whether `list` is a well-formed doubly linked chain: the head has no `prev` and each element's
/// `prev` is the one before it. (`next` is what the walk followed, so it agrees by construction;
/// the final element's `next` is null because the walk stopped there.)
fn chain_problems(snap: &Snap, name: &str, list: &[usize], player: bool) -> Vec<String> {
    let prev_of = |s: usize| {
        let u = &snap.units[s];
        if player { u.prev_player } else { u.prev }
    };
    let mut out = Vec::new();
    let mut before = None;
    for &s in list {
        if prev_of(s) != before {
            out.push(format!(
                "{}: {name} slot {s} has prev {:?}, the list has {:?} before it",
                snap.label,
                prev_of(s),
                before
            ));
        }
        before = Some(s);
    }
    out
}

/// Every list's links agree, no unit is on two main lists, and the lists' recorded tails match.
fn discipline(snaps: &[Snap]) -> Outcome {
    let mut problems = Vec::new();
    for snap in snaps {
        let mut membership = vec![Vec::new(); snap.capacity];
        let mut all = snap.main_lists().to_vec();
        all.push(("free", snap.free.as_slice()));
        for (name, list) in &all {
            problems.extend(chain_problems(snap, name, list, false));
            for &s in *list {
                membership[s].push(*name);
            }
        }
        for (slot, lists) in membership.iter().enumerate() {
            if lists.len() > 1 {
                problems.push(format!(
                    "{}: slot {slot} is on {}",
                    snap.label,
                    lists.join(" and ")
                ));
            }
        }
        if snap.active.last().copied() != snap.last_active {
            problems.push(format!(
                "{}: last_active_unit is {:?} but the active list ends at {:?}",
                snap.label,
                snap.last_active,
                snap.active.last()
            ));
        }
    }
    let init = snaps.iter().find(|s| s.is_init()).unwrap_or(&snaps[0]);
    verdict(
        &problems,
        format!(
            "{} dumps: prev/next agree on active, hidden, dying, revealer and free lists, no slot on two \
             lists, last_active_unit matches the active tail; {}: active {}, hidden {}, dying {}, \
             revealer {}, free {}",
            snaps.len(),
            init.label,
            init.active.len(),
            init.hidden.len(),
            init.dying.len(),
            init.revealer.len(),
            init.free.len()
        ),
    )
}

/// A subunit and its parent point at each other.
fn paired(snap: &Snap, slot: usize) -> bool {
    snap.units[slot]
        .subunit
        .is_some_and(|p| snap.units[p].subunit == Some(slot))
}

/// `unit_count` equals the units on the four main lists plus the subunits on none of them.
fn unit_count(snaps: &[Snap]) -> Outcome {
    let mut problems = Vec::new();
    let mut subunits_seen = 0;
    let mut detail = String::new();
    for snap in snaps {
        let free = snap.on_free_list();
        let listed_slots: usize = snap.main_lists().iter().map(|(_, l)| l.len()).sum();
        let mut on_list = vec![false; snap.capacity];
        for (_, l) in snap.main_lists() {
            for &s in l {
                on_list[s] = true;
            }
        }
        let unlisted: Vec<usize> = (0..snap.capacity)
            .filter(|&s| !free[s] && !on_list[s])
            .collect();
        let unpaired: Vec<usize> = unlisted
            .iter()
            .copied()
            .filter(|&s| !paired(snap, s))
            .collect();
        subunits_seen += unlisted.len();
        let expected = listed_slots + unlisted.len() - unpaired.len();
        if !unpaired.is_empty() || snap.unit_count as usize != expected {
            problems.push(format!(
                "{}: unit_count {} vs {listed_slots} listed + {} unlisted subunits; {} in use \
                 on no list and not paired with a subunit: [{}]",
                snap.label,
                snap.unit_count,
                unlisted.len() - unpaired.len(),
                unpaired.len(),
                listed(&unpaired, 6)
            ));
        }
        if snap.is_init() || detail.is_empty() {
            detail = format!(
                "{}: unit_count {} = active {} + hidden {} + dying {} + revealer {} + {} unlisted subunits",
                snap.label,
                snap.unit_count,
                snap.active.len(),
                snap.hidden.len(),
                snap.dying.len(),
                snap.revealer.len(),
                unlisted.len()
            );
        }
    }
    verdict(
        &problems,
        format!(
            "{} dumps agree; {detail}; unlisted subunits seen in all dumps: {subunits_seen}{}",
            snaps.len(),
            if subunits_seen == 0 {
                " (the subunit clause is untested by this data)"
            } else {
                ""
            }
        ),
    )
}

/// The free list holds `capacity - unit_count` slots and `last_free_unit` is its tail.
fn free_list_shape(snaps: &[Snap]) -> Outcome {
    let mut problems = Vec::new();
    for s in snaps {
        let want = s.capacity - (s.unit_count as usize).min(s.capacity);
        if s.free.len() != want {
            problems.push(format!(
                "{}: free list has {} slots, capacity {} - unit_count {} = {want}",
                s.label,
                s.free.len(),
                s.capacity,
                s.unit_count
            ));
        }
        if s.free.last().copied() != s.heads.last_free {
            problems.push(format!(
                "{}: last_free_unit is {:?} but the free list ends at {:?}",
                s.label,
                s.heads.last_free,
                s.free.last()
            ));
        }
    }
    verdict(
        &problems,
        format!(
            "{} dumps: free list length is capacity - unit_count and last_free_unit is its tail",
            snaps.len()
        ),
    )
}

/// Each player's list is consistent, holds only that player's units, and together the lists hold
/// every unit in use exactly once.
fn player_lists(snaps: &[Snap]) -> Outcome {
    let mut problems = Vec::new();
    for snap in snaps {
        let mut seen = vec![0u8; snap.capacity];
        for (p, list) in snap.players.iter().enumerate() {
            problems.extend(chain_problems(
                snap,
                &format!("player {p} list"),
                list,
                true,
            ));
            for &s in list {
                seen[s] = seen[s].saturating_add(1);
                if usize::from(snap.units[s].player) != p {
                    problems.push(format!(
                        "{}: slot {s} owned by player {} is on player {p}'s list",
                        snap.label, snap.units[s].player
                    ));
                }
            }
        }
        let in_use = snap.in_use();
        let missing: Vec<usize> = in_use.iter().copied().filter(|&s| seen[s] == 0).collect();
        let stray: Vec<usize> = (0..snap.capacity)
            .filter(|&s| seen[s] > 1 || (seen[s] == 1 && !in_use.contains(&s)))
            .collect();
        if !missing.is_empty() || !stray.is_empty() {
            problems.push(format!(
                "{}: {} in-use slots on no player list [{}]; {} slots free or on several lists [{}]",
                snap.label,
                missing.len(),
                listed(&missing, 6),
                stray.len(),
                listed(&stray, 6)
            ));
        }
    }
    verdict(
        &problems,
        format!(
            "{} dumps: each player's list is consistent, holds that player's units, and the lists \
             together hold every in-use slot once",
            snaps.len()
        ),
    )
}

/// Between dumps one step apart in which no unit was freed, the newly used slots are the first
/// ones of the earlier free list, in order, and the later free list is what is left.
fn allocation_from_head(snaps: &[Snap]) -> Outcome {
    // frame_end dumps repeat their step's objects dump.
    let chain: Vec<&Snap> = snaps.iter().filter(|s| s.boundary != "frame_end").collect();
    let (mut checked, mut unchanged, mut gaps, mut freed) = (0, 0, 0, 0);
    let mut problems = Vec::new();
    let mut allocated = 0;
    for pair in chain.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (in_a, in_b) = (a.in_use(), b.in_use());
        if in_a.iter().any(|s| !in_b.contains(s)) {
            freed += 1;
            continue;
        }
        let new: Vec<usize> = in_b.iter().copied().filter(|s| !in_a.contains(s)).collect();
        if new.is_empty() {
            unchanged += 1;
            continue;
        }
        let k = new.len();
        let mut expected: Vec<usize> = a.free.iter().take(k).copied().collect();
        expected.sort_unstable();
        let rest_ok = b.free.as_slice() == a.free.get(k..).unwrap_or(&[]);
        if expected == new && rest_ok {
            checked += 1;
            allocated += k;
        } else if b.step.saturating_sub(a.step) > 1 {
            // Units may have been freed and the slot reused in between.
            gaps += 1;
        } else {
            problems.push(format!(
                "{} -> {}: {k} new slots {} but the first {k} free slots were {}; later free list \
                 is the earlier one minus them: {rest_ok}",
                a.label,
                b.label,
                listed(&new, 6),
                listed(&expected, 6)
            ));
        }
    }
    if checked + unchanged + gaps + freed == 0 && problems.is_empty() {
        return Outcome::Skipped("fewer than two dumps".into());
    }
    verdict(
        &problems,
        format!(
            "{checked} dump pairs where {allocated} units were allocated took exactly the head of \
             the free list; {unchanged} pairs with no allocation; {freed} pairs skipped because a \
             unit was freed; {gaps} pairs more than one step apart whose new slots did not match \
             (a free and reuse in between would explain it)"
        ),
    )
}
