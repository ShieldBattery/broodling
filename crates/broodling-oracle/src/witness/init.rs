//! Claims about the unit pool right after initialization (kernel spec 5.1 and 5.3).

use super::snap::Snap;
use super::{Claim, Outcome, listed};
use broodling_core::list::{Link, Slot};
use broodling_core::unit_pool::UnitPool;

const FREE_LIST: &str = "kernel 5.1 free list order at init";
const ALLOCATION: &str = "kernel 5.1 allocation order at init";
const COUNTERS: &str = "kernel 5.3 use counters at init";

pub fn claims(snaps: &[Snap]) -> Vec<Claim> {
    let Some(init) = snaps.iter().find(|s| s.is_init()) else {
        let skipped = |name| {
            Claim::new(
                name,
                Outcome::Skipped("no `init` dump (step 0) in the directory".into()),
            )
        };
        return vec![skipped(FREE_LIST), skipped(ALLOCATION), skipped(COUNTERS)];
    };
    vec![
        Claim::new(FREE_LIST, free_list(init)),
        Claim::new(ALLOCATION, allocation(init)),
        Claim::new(COUNTERS, counters(init)),
    ]
}

/// Replay "allocate K units, none freed" with `broodling_core::unit_pool` and compare the
/// resulting free list with the observed one.
fn free_list(init: &Snap) -> Outcome {
    let in_use = init.in_use().len();
    let mut links = vec![Link::UNLINKED; init.capacity];
    let mut pool = UnitPool::new(init.capacity as u32, &mut links);
    for n in 0..in_use {
        if pool.allocate(&mut links).is_none() {
            return Outcome::Fail(format!("the model ran out of slots after {n} allocations"));
        }
    }
    let expected: Vec<usize> = pool.free_list().iter(&links).map(Slot::index).collect();
    let note = if init.unit_count as usize == in_use {
        String::new()
    } else {
        format!(
            "; unit_count is {} but {in_use} slots are off the free list",
            init.unit_count
        )
    };
    if expected == init.free {
        return Outcome::Pass(format!(
            "N={}, K={in_use} allocations from 0,N-1,..,1 leave {} free slots, head {:?} tail {:?}, \
             identical to the observed list{note}",
            init.capacity,
            expected.len(),
            expected.first(),
            expected.last(),
        ));
    }
    let first_diff = expected
        .iter()
        .zip(&init.free)
        .position(|(e, o)| e != o)
        .unwrap_or(expected.len().min(init.free.len()));
    // A slot freed during initialization would have been used (counter != 0) and would sit
    // second in the list at the moment it was freed.
    let used_but_free: Vec<String> = init
        .free
        .iter()
        .enumerate()
        .filter(|&(_, &s)| init.units[s].use_counter != 0)
        .map(|(pos, &s)| {
            format!(
                "slot {s} at list position {pos} (counter {})",
                init.units[s].use_counter
            )
        })
        .collect();
    Outcome::Fail(format!(
        "N={}, K={in_use}: expected {} free slots starting {:?}, observed {} starting {:?}; \
         first difference at position {first_diff} (expected {:?}, observed {:?}); free slots \
         that have been used before: [{}]{note}",
        init.capacity,
        expected.len(),
        &expected[..expected.len().min(5)],
        init.free.len(),
        &init.free[..init.free.len().min(5)],
        expected.get(first_diff),
        init.free.get(first_diff),
        listed(&used_but_free, 6),
    ))
}

/// The slots in use must be slot 0 and then the top of the pool downwards.
fn allocation(init: &Snap) -> Outcome {
    let in_use = init.in_use();
    let k = in_use.len();
    let n = init.capacity;
    // Ascending: slot 0, then the top `k - 1` slots.
    let mut expected_sorted = Vec::new();
    if k > 0 {
        expected_sorted.push(0);
        expected_sorted.extend(n - (k - 1)..n);
    }
    if in_use == expected_sorted {
        return Outcome::Pass(format!(
            "{k} slots in use: 0 and {}..={} (contiguous from the top of N={n})",
            n - k + 1,
            n - 1
        ));
    }
    let unexpected: Vec<usize> = in_use
        .iter()
        .copied()
        .filter(|s| !expected_sorted.contains(s))
        .collect();
    let missing: Vec<usize> = expected_sorted
        .iter()
        .copied()
        .filter(|s| !in_use.contains(s))
        .collect();
    Outcome::Fail(format!(
        "K={k}, N={n}: in use but not in {{0, N-1, ..}}: [{}]; expected but free: [{}]",
        listed(&unexpected, 8),
        listed(&missing, 8)
    ))
}

/// In-use slots hold counter 1 and free slots 0 on a fresh game.
fn counters(init: &Snap) -> Outcome {
    let free = init.on_free_list();
    let mut in_use_other = Vec::new();
    let mut free_nonzero = Vec::new();
    let (mut in_use_ones, mut free_zeros) = (0usize, 0usize);
    for (slot, u) in init.units.iter().enumerate() {
        match (free[slot], u.use_counter) {
            (false, 1) => in_use_ones += 1,
            (false, c) => in_use_other.push(format!("slot {slot}={c}")),
            (true, 0) => free_zeros += 1,
            (true, c) => free_nonzero.push(format!("slot {slot}={c}")),
        }
    }
    if in_use_other.is_empty() && free_nonzero.is_empty() {
        return Outcome::Pass(format!(
            "{in_use_ones} in-use slots all have counter 1; {free_zeros} free slots all have 0"
        ));
    }
    Outcome::Fail(format!(
        "{in_use_ones} in-use slots have counter 1, {free_zeros} free slots have 0; in use with \
         another counter ({}): [{}]; free with a nonzero counter (used then freed, {}): [{}]",
        in_use_other.len(),
        listed(&in_use_other, 6),
        free_nonzero.len(),
        listed(&free_nonzero, 6),
    ))
}
