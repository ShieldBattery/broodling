//! Claims of the unit-finder spec (`docs/spec/unit-finder.md`) against real dumps.
//!
//! - 1, 2.1, 2.2: on every dump the arrays are sorted, every unit's stored indices point at its own
//!   entries, its four coordinates are its finder box, and the units outside the finder are the
//!   ones the spec names.
//! - 3.1: at `init` the arrays are what inserting every unit in creation order builds.
//! - 3.3: between consecutive dumps the later arrays are what moving, removing and inserting
//!   units in the earlier dump's active list order makes of the earlier ones.
//!
//! Nothing is loosened to make a claim pass: a FAIL says what the dump shows.

mod alt;
mod moves;

use super::{Claim, Loaded, Outcome, listed};
use crate::snapshot::{Snapshot, UnitSnap};
use alt::{Alt, E, Ties};
use broodling_core::finder::{Finder, FinderBox, max_extents};
use broodling_core::list::Slot;
use broodling_rules::generated::units::BOUNDS;
use std::collections::BTreeMap;

/// The result of one check, before it is named.
pub enum Check {
    Pass(String),
    Fail(String),
}

impl Check {
    fn claim(self, name: String) -> Claim {
        Claim::new(
            &name,
            match self {
                Self::Pass(t) => Outcome::Pass(t),
                Self::Fail(t) => Outcome::Fail(t),
            },
        )
    }
}

/// Whether the dump has the unit in the finder.
fn in_finder(u: &UnitSnap) -> bool {
    u.position_search.is_some()
}

/// The unit's finder box (spec 1) from its position and the rules' collision extents.
fn box_of(u: &UnitSnap) -> Option<FinderBox> {
    let &[l, t, r, b] = BOUNDS.get(usize::from(u.unit_id))?;
    let (x, y) = (
        i32::from(u.flingy.position.x),
        i32::from(u.flingy.position.y),
    );
    Some(FinderBox {
        left: x - i32::from(l),
        top: y - i32::from(t),
        right: x + i32::from(r),
        bottom: y + i32::from(b),
    })
}

fn pairs_of(v: &[(usize, i32)]) -> Vec<(Slot, i32)> {
    v.iter().map(|&(s, c)| (Slot::new(s), c)).collect()
}

/// A [`Finder`] holding the dump's arrays verbatim.
fn adopt(s: &Snapshot) -> Result<Finder, String> {
    let (w, h) = max_extents();
    let indices: Vec<(Slot, [u32; 4])> = s
        .units
        .iter()
        .filter_map(|u| u.position_search.map(|p| (Slot::new(u.slot), p)))
        .collect();
    Finder::from_arrays(
        s.unit_capacity,
        w,
        h,
        &pairs_of(&s.finder.x),
        &pairs_of(&s.finder.y),
        &indices,
    )
    .map_err(|e| format!("{e:?}"))
}

/// The dump's arrays in the throwaway model, with `ties` as its rule.
fn alt_from(s: &Snapshot, ties: Ties) -> Alt {
    let mut high = [vec![false; s.finder.x.len()], vec![false; s.finder.y.len()]];
    for p in s.units.iter().filter_map(|u| u.position_search) {
        high[0][p[1] as usize] = true;
        high[1][p[3] as usize] = true;
    }
    let mut a = Alt::new(ties);
    for (axis, src) in [&s.finder.x, &s.finder.y].into_iter().enumerate() {
        a.axes[axis] = src
            .iter()
            .zip(&high[axis])
            .map(|(&(slot, coord), &h)| E {
                coord,
                slot,
                high: h,
            })
            .collect();
    }
    a
}

/// The first place two arrays differ, if they do.
fn diff_pairs(axis: &str, got: &[(usize, i32)], want: &[(usize, i32)]) -> Option<String> {
    if got == want {
        return None;
    }
    let n = got.iter().zip(want).filter(|(a, b)| a != b).count();
    let at = got
        .iter()
        .zip(want)
        .position(|(a, b)| a != b)
        .unwrap_or(got.len().min(want.len()));
    let window = |v: &[(usize, i32)]| {
        v[at.saturating_sub(1)..(at + 3).min(v.len())]
            .iter()
            .map(|(s, c)| format!("u{s}@{c}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    Some(format!(
        "{axis} array: {} vs {} entries, {n} positions differ, first at {at}: got [{}], want [{}]",
        got.len(),
        want.len(),
        window(got),
        window(want),
    ))
}

/// Whether `f` is the dump's finder state: both arrays and every unit's stored indices.
fn diff_finder(f: &Finder, s: &Snapshot) -> Option<String> {
    let gx: Vec<(usize, i32)> = f.x_entries().map(|(u, c)| (u.index(), c)).collect();
    let gy: Vec<(usize, i32)> = f.y_entries().map(|(u, c)| (u.index(), c)).collect();
    let mut out: Vec<String> = Vec::new();
    out.extend(diff_pairs("x", &gx, &s.finder.x));
    out.extend(diff_pairs("y", &gy, &s.finder.y));
    for u in &s.units {
        let got = f.edge_indices(Slot::new(u.slot));
        if got != u.position_search {
            out.push(format!(
                "unit {} indices {got:?}, want {:?}",
                u.slot, u.position_search
            ));
            break;
        }
    }
    (!out.is_empty()).then(|| out.join("; "))
}

/// Entries whose coordinate equals the previous entry's.
fn tie_count(v: &[(usize, i32)]) -> usize {
    v.windows(2).filter(|w| w[0].1 == w[1].1).count()
}

/// Spec 1, 2.1 and 2.2 on one dump.
fn static_claims(label: &str, s: &Snapshot) -> Vec<Claim> {
    let (x, y) = (&s.finder.x, &s.finder.y);
    let members: Vec<&UnitSnap> = s.units.iter().filter(|u| in_finder(u)).collect();

    // Sorted, counted, and adoptable (every index owned, every entry claimed once).
    let mut problems = Vec::new();
    for (axis, a) in [("x", x), ("y", y)] {
        if let Some(i) = a.windows(2).position(|w| w[1].1 < w[0].1) {
            problems.push(format!("{axis} array unsorted at {}", i + 1));
        }
    }
    if x.len() != y.len() || x.len() != 2 * members.len() {
        problems.push(format!(
            "{} x and {} y entries for {} units in the finder",
            x.len(),
            y.len(),
            members.len()
        ));
    }
    let strangers: Vec<String> = x
        .iter()
        .chain(y)
        .filter(|(slot, _)| s.unit(*slot).is_none())
        .map(|(slot, _)| format!("slot {slot}"))
        .collect();
    if !strangers.is_empty() {
        problems.push(format!(
            "entries of units on no list: {}",
            listed(&strangers, 4)
        ));
    }
    let sorted = if problems.is_empty() {
        Check::Pass(format!(
            "{} entries per array for {} units; x ties {}, y ties {}",
            x.len(),
            members.len(),
            tie_count(x),
            tie_count(y)
        ))
    } else {
        Check::Fail(problems.join("; "))
    };

    // Each unit's indices point at its own entries.
    let mut problems = Vec::new();
    for u in &members {
        let Some(p) = u.position_search else { continue };
        let at = |a: &[(usize, i32)], i: u32| a.get(i as usize).map(|e| e.0);
        let own = [at(x, p[0]), at(x, p[1]), at(y, p[2]), at(y, p[3])];
        if own != [Some(u.slot); 4] {
            problems.push(format!("unit {} indices {p:?} reach {own:?}", u.slot));
        }
    }
    let indices = match (problems.is_empty(), adopt(s)) {
        (true, Ok(_)) => Check::Pass(format!(
            "{} units: all four indices reach the unit's own entries, every entry claimed once",
            members.len()
        )),
        (true, Err(e)) => Check::Fail(format!("indices look right but adoption fails: {e}")),
        (false, _) => Check::Fail(listed(&problems, 4)),
    };

    // Coordinates are the finder box.
    let mut by_type: BTreeMap<u16, (usize, String)> = BTreeMap::new();
    for u in &members {
        let (Some(p), Some(b)) = (u.position_search, box_of(u)) else {
            continue;
        };
        let at = |a: &[(usize, i32)], i: u32| a.get(i as usize).map_or(i32::MIN, |e| e.1);
        let stored = [at(x, p[0]), at(x, p[1]), at(y, p[2]), at(y, p[3])];
        let want = [b.left, b.right, b.top, b.bottom];
        if stored != want {
            let e = by_type.entry(u.unit_id).or_default();
            e.0 += 1;
            if e.1.is_empty() {
                e.1 = format!(
                    "unit {} at {},{}: stored L R T B {stored:?}, box {want:?}",
                    u.slot, u.flingy.position.x, u.flingy.position.y
                );
            }
        }
    }
    let coords = if by_type.is_empty() {
        let types: std::collections::BTreeSet<u16> = members.iter().map(|u| u.unit_id).collect();
        Check::Pass(format!(
            "{} units of {} types: stored L R T B equal position -/+ rules extents",
            members.len(),
            types.len()
        ))
    } else {
        let rows: Vec<String> = by_type
            .iter()
            .map(|(t, (n, ex))| format!("type {t} ({n} units): {ex}"))
            .collect();
        Check::Fail(listed(&rows, 6))
    };

    vec![
        sorted.claim(format!("finder 2.1 sorted and counted [{label}]")),
        indices.claim(format!("finder 2.1 stored indices [{label}]")),
        coords.claim(format!(
            "finder 1 box equals position and extents [{label}]"
        )),
        membership(label, s).claim(format!("finder 2.2 membership [{label}]")),
    ]
}

/// Which units are outside the finder, by list. Hidden units must be out and active ones in.
fn membership(_label: &str, s: &Snapshot) -> Check {
    let l = &s.unit_lists;
    let list_of = |slot: usize| {
        if l.hidden.contains(&slot) {
            "hidden"
        } else if l.dying.contains(&slot) {
            "dying"
        } else if l.revealers.contains(&slot) {
            "revealer"
        } else {
            "active"
        }
    };
    let mut table: BTreeMap<(&str, bool), BTreeMap<u16, usize>> = BTreeMap::new();
    for u in &s.units {
        *table
            .entry((list_of(u.slot), in_finder(u)))
            .or_default()
            .entry(u.unit_id)
            .or_default() += 1;
    }
    let mut problems = Vec::new();
    let mut rows = Vec::new();
    for (&(list, inside), types) in &table {
        let n: usize = types.values().sum();
        let ids: Vec<String> = types.iter().map(|(t, c)| format!("{t}x{c}")).collect();
        rows.push(format!(
            "{list} {} {n} [{}]",
            if inside { "in" } else { "out" },
            listed(&ids, 8)
        ));
        if (list == "hidden" && inside) || (list == "active" && !inside) {
            problems.push(format!(
                "{list} units {} the finder: {n}",
                if inside { "in" } else { "out of" }
            ));
        }
    }
    if problems.is_empty() {
        Check::Pass(rows.join("; "))
    } else {
        Check::Fail(format!(
            "{}; observed: {}",
            problems.join("; "),
            rows.join("; ")
        ))
    }
}

/// The creation rank of a slot: slot 0 first, then the top of the pool downward (kernel 5.1).
fn creation_rank(slot: usize, capacity: usize) -> usize {
    if slot == 0 { 0 } else { capacity - slot }
}

/// Spec 3.1 at `init`: insert every unit in creation order and compare.
fn insertion(s: &Snapshot) -> Check {
    let (w, h) = max_extents();
    let mut members: Vec<&UnitSnap> = s.units.iter().filter(|u| in_finder(u)).collect();
    members.sort_by_key(|u| creation_rank(u.slot, s.unit_capacity));
    let mut f = Finder::new(s.unit_capacity, w, h);
    for u in &members {
        let Some(b) = box_of(u) else {
            return Check::Fail(format!("unit {} has no rules row", u.slot));
        };
        f.insert(Slot::new(u.slot), b);
    }
    // Variants for the report: other orders and the opposite tie rule.
    let build = |ties: Ties, order: &dyn Fn(&&UnitSnap) -> usize| {
        let mut m = members.clone();
        m.sort_by_key(order);
        let mut a = Alt::new(ties);
        for u in m {
            if let Some(b) = box_of(u) {
                a.insert(u.slot, b);
            }
        }
        diff_pairs("x", &a.pairs(0), &s.finder.x).is_none()
            && diff_pairs("y", &a.pairs(1), &s.finder.y).is_none()
    };
    let cap = s.unit_capacity;
    let variants = [
        (
            "creation order, lower_bound",
            build(Ties::Spec, &|u| creation_rank(u.slot, cap)),
        ),
        (
            "creation order, upper_bound",
            build(Ties::Inverted, &|u| creation_rank(u.slot, cap)),
        ),
        (
            "reverse creation order, lower_bound",
            build(Ties::Spec, &|u| usize::MAX - creation_rank(u.slot, cap)),
        ),
        ("slot order, lower_bound", build(Ties::Spec, &|u| u.slot)),
    ];
    let matched: Vec<&str> = variants.iter().filter(|v| v.1).map(|v| v.0).collect();
    match diff_finder(&f, s) {
        None => Check::Pass(format!(
            "{} units inserted in creation order give both arrays and all indices exactly; \
             x ties {}, y ties {}; arrays also matched by: [{}]",
            members.len(),
            tie_count(&s.finder.x),
            tie_count(&s.finder.y),
            matched.join(", ")
        )),
        Some(d) => Check::Fail(format!(
            "{d}; variants that do match: [{}]",
            matched.join(", ")
        )),
    }
}

/// The finder state of two dumps of one step must be identical.
fn same_state(a: &Snapshot, b: &Snapshot) -> Check {
    let units = |s: &Snapshot| -> Vec<(usize, Option<[u32; 4]>)> {
        s.units
            .iter()
            .map(|u| (u.slot, u.position_search))
            .collect()
    };
    if a.finder == b.finder && units(a) == units(b) {
        Check::Pass(format!(
            "{} entries per array identical, indices of {} units identical",
            a.finder.x.len(),
            a.units.len()
        ))
    } else {
        Check::Fail(
            diff_pairs("x", &a.finder.x, &b.finder.x)
                .or_else(|| diff_pairs("y", &a.finder.y, &b.finder.y))
                .unwrap_or_else(|| "per-unit indices differ".into()),
        )
    }
}

const fn boundary_rank(boundary: &str) -> u8 {
    // `frame_end` follows `objects` within a step.
    if matches!(boundary.as_bytes(), b"frame_end") {
        1
    } else {
        0
    }
}

/// Every finder claim over `dumps` (any order, one run's dumps).
pub fn claims(dumps: &[Loaded]) -> Vec<Claim> {
    let mut out = Vec::new();
    let mut snaps = Vec::new();
    for l in dumps {
        match Snapshot::read(&l.dump) {
            Ok(s) => {
                let m = l.dump.meta();
                snaps.push((
                    m.step_index,
                    boundary_rank(&m.boundary),
                    m.boundary.clone(),
                    l.label.clone(),
                    s,
                ));
            }
            Err(e) => out.push(Claim::new(
                &format!("finder read [{}]", l.label),
                Outcome::Skipped(format!("could not decode the dump: {e}")),
            )),
        }
    }
    snaps.sort_by(|a, b| (a.0, a.1, &a.3).cmp(&(b.0, b.1, &b.3)));
    for (_, _, boundary, label, s) in &snaps {
        out.extend(static_claims(label, s));
        if boundary == "init" {
            out.push(insertion(s).claim(format!("finder 3.1 insertion order at init [{label}]")));
        }
    }
    // Consecutive steps, each at its `objects` boundary (or `init` for step 0).
    let primary: Vec<_> = snaps.iter().filter(|s| s.2 != "frame_end").collect();
    for w in primary.windows(2) {
        if w[1].0 == w[0].0 + 1 {
            out.push(
                moves::pair(&w[0].4, &w[1].4)
                    .claim(format!("finder 3.3 moves [{} -> {}]", w[0].3, w[1].3)),
            );
        }
    }
    for e in snaps.iter().filter(|s| s.2 == "frame_end") {
        if let Some(o) = primary.iter().find(|p| p.0 == e.0) {
            out.push(
                same_state(&o.4, &e.4).claim(format!("finder frame_end equals objects [{}]", e.3)),
            );
        }
    }
    if snaps.is_empty() {
        out.push(Claim::new(
            "finder witness",
            Outcome::Skipped("no readable state dumps".into()),
        ));
    }
    out
}
