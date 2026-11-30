use super::*;
use crate::testkit::{Model, csv_and_bin};

/// Countdowns after `step` object steps, written out by hand from spec 3.6 and 3.7.
fn at_step(mut m: Model, step: u32) -> Model {
    let (vision, order, secondary) = match step {
        0 => (1, 10, 150),
        1 => (0, 9, 149),
        2 => (99, 8, 148),
        10 => (91, 150, 140),
        101 => (0, 59, 49),
        102 => (99, 58, 48),
        other => panic!("no table entry for step {other}"),
    };
    m.vision = vision;
    m.order_timer = order;
    m.secondary_timer = secondary;
    m.at(step, if step == 0 { "init" } else { "objects" })
}

fn good() -> Vec<Loaded> {
    let m = Model::fresh(10, 4);
    [0, 1, 2, 10, 101, 102]
        .into_iter()
        .map(|s| at_step(m.clone(), s).loaded(&format!("s{s}")))
        .collect()
}

fn find<'a>(claims: &'a [Claim], name: &str) -> &'a Claim {
    let hits: Vec<_> = claims.iter().filter(|c| c.name.contains(name)).collect();
    assert_eq!(hits.len(), 1, "claims matching {name:?}: {hits:?}");
    hits[0]
}

fn assert_pass(claims: &[Claim], name: &str) {
    let c = find(claims, name);
    assert!(matches!(c.outcome, Outcome::Pass(_)), "{c}");
}

fn assert_fail(claims: &[Claim], name: &str, needle: &str) {
    let c = find(claims, name);
    match &c.outcome {
        Outcome::Fail(t) => assert!(t.contains(needle), "{c} should mention {needle:?}"),
        _ => panic!("expected a FAIL: {c}"),
    }
}

#[test]
fn a_game_that_follows_the_spec_passes_everything() {
    let claims = witness_kernel(&good());
    for c in &claims {
        assert!(matches!(c.outcome, Outcome::Pass(_)), "{c}");
    }
    assert!(claims.len() >= 12);
}

#[test]
fn the_model_free_list_is_what_core_produces() {
    // 0, N-1, ..., 1 with 4 allocated leaves 6,5,...,1 free of N=10.
    let claims = witness_kernel(&good());
    let Outcome::Pass(t) = &find(&claims, "free list order at init").outcome else {
        panic!()
    };
    assert!(t.contains("head Some(6) tail Some(1)"), "{t}");
}

#[test]
fn a_slot_freed_during_init_is_a_fail_that_names_it() {
    // Slot 9 was used, freed and reinserted second: 6, 9, 5, 4, ...
    let mut dumps = good();
    let mut m = Model::fresh(10, 3);
    m.counter[9] = 1;
    let free = [6, 9, 5, 4, 3, 2, 1];
    m.set_main(&free, |m| &mut m.free);
    m.last_free = Some(1);
    m.set_main(&[0, 8, 7], |m| &mut m.active);
    m.last_active = Some(7);
    m.unit_count = 3;
    dumps[0] = Loaded {
        label: "init".into(),
        dump: m.build(),
    };
    let claims = witness_kernel(&dumps);
    assert_fail(
        &claims,
        "free list order at init",
        "slot 9 at list position 1",
    );
}

#[test]
fn allocation_order_and_counters_are_checked_at_init() {
    let mut m = Model::fresh(10, 4);
    m.counter[0] = 2;
    m.counter[3] = 1;
    let claims = witness_kernel(&[m.loaded("init")]);
    assert_fail(&claims, "use counters at init", "slot 0=2");
    assert_fail(&claims, "use counters at init", "slot 3=1");

    // Slot 5 in use instead of 7: not contiguous from the top.
    let mut m = Model::fresh(10, 4);
    m.set_main(&[0, 9, 8, 5], |m| &mut m.active);
    m.last_active = Some(5);
    m.set_main(&[7, 6, 4, 3, 2, 1], |m| &mut m.free);
    let claims = witness_kernel(&[m.loaded("init")]);
    assert_fail(&claims, "allocation order at init", "in use but not in");
}

#[test]
fn without_an_init_dump_the_init_claims_are_skipped() {
    let dumps: Vec<Loaded> = good().into_iter().skip(1).collect();
    let claims = witness_kernel(&dumps);
    for name in ["free list order", "allocation order", "use counters"] {
        assert!(matches!(find(&claims, name).outcome, Outcome::Skipped(_)));
    }
    assert_pass(&claims, "vision_update_counter");
}

#[test]
fn no_dumps_is_one_skipped_line() {
    let claims = witness_kernel(&[]);
    assert_eq!(claims.len(), 1);
    assert!(matches!(claims[0].outcome, Outcome::Skipped(_)));
}

#[test]
fn a_wrong_countdown_fails_only_its_own_claim() {
    let mut dumps = good();
    let mut m = at_step(Model::fresh(10, 4), 1);
    m.vision = 1;
    dumps[1] = m.loaded("s1");
    let claims = witness_kernel(&dumps);
    assert_fail(
        &claims,
        "vision_update_counter",
        "s1 (step 1): observed 1, spec says 0",
    );
    assert_fail(&claims, "core cadence", "s1");
    assert_pass(&claims, "3.7 order_timer_reset");
    assert_pass(&claims, "secondary_order_timer_reset");

    let mut m = at_step(Model::fresh(10, 4), 10);
    m.order_timer = 1;
    dumps[3] = m.loaded("s10");
    let claims = witness_kernel(&dumps);
    assert_fail(
        &claims,
        "3.7 order_timer_reset",
        "observed 1, spec says 150",
    );
}

#[test]
fn the_frame_counter_is_read_from_the_game_bytes_and_the_csv() {
    let mut dumps = good();
    let mut m = at_step(Model::fresh(10, 4), 10);
    m.frame = 9; // bytes say 9, csv sim_frame is written from the same field
    dumps[3] = m.loaded("s10");
    let claims = witness_kernel(&dumps);
    assert_fail(&claims, "frame counter", "s10");
    // Step 1 must read 0, not -1.
    assert_pass(&witness_kernel(&good()), "frame counter");
}

#[test]
fn list_damage_is_a_fail() {
    // prev of slot 8 points at the wrong unit.
    let mut m = Model::fresh(10, 4);
    m.prev[8] = Some(0);
    let claims = witness_kernel(&[m.loaded("init")]);
    assert_fail(&claims, "list discipline", "active slot 8 has prev Some(0)");

    // Slot 9 also on the hidden list.
    let mut m = Model::fresh(10, 4);
    m.hidden = Some(9);
    let claims = witness_kernel(&[m.loaded("init")]);
    assert_fail(&claims, "list discipline", "slot 9 is on active and hidden");

    // last_active_unit stale.
    let mut m = Model::fresh(10, 4);
    m.last_active = Some(0);
    let claims = witness_kernel(&[m.loaded("init")]);
    assert_fail(&claims, "list discipline", "last_active_unit");
}

#[test]
fn unit_count_must_match_the_lists_plus_unlisted_subunits() {
    let mut m = Model::fresh(10, 4);
    m.unit_count = 5;
    let claims = witness_kernel(&[m.loaded("init")]);
    assert_fail(&claims, "unit count vs lists", "unit_count 5");
    assert_fail(&claims, "free list size", "capacity 10 - unit_count 5");

    // A turret in use on no list, paired with its base: counted.
    let mut m = Model::fresh(10, 4);
    m.set_main(&[0, 9, 8], |m| &mut m.active);
    m.last_active = Some(8);
    m.subunit[9] = Some(7);
    m.subunit[7] = Some(9);
    m.prev[7] = None;
    m.next[7] = None;
    m.set_players(1, &[9, 7]);
    let claims = witness_kernel(&[m.loaded("init")]);
    let c = find(&claims, "unit count vs lists");
    assert!(
        matches!(&c.outcome, Outcome::Pass(t) if t.contains("1 unlisted subunits")),
        "{c}"
    );

    // The same unit with no partner is not a subunit.
    m.subunit[7] = None;
    let claims = witness_kernel(&[m.loaded("init")]);
    assert_fail(
        &claims,
        "unit count vs lists",
        "1 in use on no list and not paired",
    );
}

#[test]
fn player_lists_are_checked_against_owners_and_the_in_use_set() {
    let mut m = Model::fresh(10, 4);
    m.player[9] = 1; // listed under player 1 in the model? 9 is odd so already 1
    m.player[8] = 1; // 8 is on player 0's list
    let claims = witness_kernel(&[m.loaded("init")]);
    assert_fail(
        &claims,
        "per-player lists",
        "slot 8 owned by player 1 is on player 0's list",
    );

    let mut m = Model::fresh(10, 4);
    m.set_players(0, &[0, 8]);
    m.set_players(1, &[9]);
    // Slot 7 is on no player list.
    let claims = witness_kernel(&[m.loaded("init")]);
    assert_fail(
        &claims,
        "per-player lists",
        "1 in-use slots on no player list [7]",
    );
}

/// `m` with one more unit taken from the free list's `n`th entry and linked second on the
/// active list.
fn allocate_nth(m: &Model, n: usize, step: u32) -> Model {
    let mut free = vec![];
    let mut cur = m.free;
    while let Some(s) = cur {
        free.push(s);
        cur = m.next[s];
    }
    let slot = free.remove(n);
    let mut active = vec![];
    let mut cur = m.active;
    while let Some(s) = cur {
        active.push(s);
        cur = m.next[s];
    }
    active.insert(1, slot);
    let mut out = m.clone();
    out.set_main(&free, |m| &mut m.free);
    out.set_main(&active, |m| &mut m.active);
    out.last_active = active.last().copied();
    out.last_free = free.last().copied();
    out.unit_count += 1;
    out.counter[slot] = 1;
    out.sprite[slot] = 0x9000;
    out.player[slot] = 0;
    let mut p0: Vec<usize> = active
        .iter()
        .copied()
        .filter(|&s| out.player[s] == 0)
        .collect();
    p0.sort_unstable();
    out.set_players(0, &p0);
    out.at(step, "objects")
}

#[test]
fn a_new_unit_must_come_from_the_head_of_the_free_list() {
    let before = at_step(Model::fresh(10, 4), 1);
    let head = allocate_nth(&before, 0, 2);
    let claims = witness_kernel(&[before.loaded("s1"), head.loaded("s2")]);
    assert_pass(&claims, "allocation from the free list head");

    let second = allocate_nth(&before, 1, 2);
    let claims = witness_kernel(&[before.loaded("s1"), second.loaded("s2")]);
    assert_fail(&claims, "allocation from the free list head", "s1 -> s2");
}

#[test]
fn seeds_must_be_whole_numbers_of_draws_apart() {
    // Each dump's seed is one draw on from the last: found, with the draw count reported.
    let mut seed = Model::fresh(10, 4).seed;
    let dumps: Vec<Loaded> = [0, 1, 2, 10, 101, 102]
        .into_iter()
        .map(|step| {
            let mut m = at_step(Model::fresh(10, 4), step);
            m.seed = seed;
            seed = seed.wrapping_mul(0x015A_4E35).wrapping_add(1);
            m.loaded(&format!("s{step}"))
        })
        .collect();
    let claims = witness_kernel(&dumps);
    let c = find(&claims, "rng seed");
    assert!(
        matches!(&c.outcome, Outcome::Pass(t) if t.contains("0->1:1")),
        "{c}"
    );

    // A seed that is nowhere near the chain is a FAIL naming the dump.
    let mut m = at_step(Model::fresh(10, 4), 2);
    m.seed = 0xdead_beef;
    let mut dumps = dumps;
    dumps[2] = m.loaded("s2");
    assert_fail(&witness_kernel(&dumps), "rng seed", "s2");
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("broodling-oracle-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_directory_is_loaded_skipping_static_dumps_and_reporting_bad_ones() {
    let dir = temp_dir("dir");
    // Write the good sequence as files, rebuilding csv and bin from the models.
    let m = Model::fresh(10, 4);
    for s in [0u32, 1, 2] {
        let d = at_step(m.clone(), s).build();
        let ranges: Vec<(&str, u32, Vec<u8>)> = d
            .ranges()
            .iter()
            .map(|r| (r.name(), r.start(), d.bytes(r).unwrap().to_vec()))
            .collect();
        let step = s.to_string();
        let frame = s.saturating_sub(2).to_string();
        let meta = [
            ("exe_base", "fc0000"),
            ("arch", "32"),
            ("sim_frame", frame.as_str()),
            ("boundary", if s == 0 { "init" } else { "objects" }),
            ("step_index", step.as_str()),
            ("build", "1"),
            ("dump", "state"),
        ];
        let (csv, bin) = csv_and_bin(&meta, &ranges);
        std::fs::write(dir.join(format!("state-s{s}.csv")), csv).unwrap();
        std::fs::write(dir.join(format!("state-s{s}.bin")), bin).unwrap();
    }
    // A static dump is ignored, and a truncated one is reported rather than aborting.
    std::fs::write(dir.join("static-s0.csv"), "garbage").unwrap();
    std::fs::write(
        dir.join("state-bad.csv"),
        "arch,32,0\nname,start,len\na,0,4\n",
    )
    .unwrap();
    std::fs::write(dir.join("state-bad.bin"), [0u8; 2]).unwrap();

    let claims = witness_kernel_dir(&dir).unwrap();
    assert!(matches!(
        find(&claims, "load state-bad").outcome,
        Outcome::Skipped(_)
    ));
    assert_pass(&claims, "free list order at init");
    assert_pass(&claims, "vision_update_counter");
    assert!(claims.iter().all(|c| !c.failed()), "{claims:?}");
    std::fs::remove_dir_all(&dir).unwrap();

    assert!(witness_kernel_dir(&dir).is_err());
}

#[test]
fn display_puts_the_verdict_first() {
    let c = Claim::new("x", Outcome::Pass("ok".into()));
    assert_eq!(c.to_string(), "PASS    x: ok");
    let c = Claim::new("x", Outcome::Fail("bad".into()));
    assert_eq!(c.to_string(), "FAIL    x: bad");
    let c = Claim::new("x", Outcome::Skipped("why".into()));
    assert_eq!(c.to_string(), "SKIPPED x: why");
}
