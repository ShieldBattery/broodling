use super::*;

#[test]
fn shift_follows_capacity() {
    assert_eq!(tag_shift(1700), 11);
    assert_eq!(tag_shift(1701), 13);
    assert_eq!(tag_shift(3400), 13);
}

#[test]
fn split_both_widths() {
    let tag = UnitTag::from_raw((1 << 13) | 3146);
    assert_eq!(
        split_tag(tag, 13),
        TagParts {
            slot: Some(3145),
            use_counter: 1
        }
    );
    // The same bits read at 11 bits are a different unit.
    assert_eq!(split_tag(tag, 11).use_counter, 5);
    let legacy = UnitTag::from_raw((7 << 11) | 5);
    assert_eq!(
        split_tag(legacy, 11),
        TagParts {
            slot: Some(4),
            use_counter: 7
        }
    );
    assert_eq!(split_tag(UnitTag::from_raw(0), 13).slot, None);
}
