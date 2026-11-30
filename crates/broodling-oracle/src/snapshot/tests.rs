use super::report::Slots;

#[test]
fn slot_lists_compress_runs_both_ways() {
    let show = |s: &[usize]| Slots(s).to_string();
    assert_eq!(show(&[]), "[]");
    assert_eq!(show(&[5]), "[5]");
    assert_eq!(show(&[4, 5]), "[4 5]");
    assert_eq!(show(&[0, 3141, 3142, 3143, 3144]), "[0 3141..3144]");
    assert_eq!(show(&[9, 8, 7, 1, 2, 3, 5]), "[9..7 1..3 5]");
}
