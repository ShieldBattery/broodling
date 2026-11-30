//! The largest collision extents over all unit types (spec 5, `initialize_unit_query_state`).

use broodling_rules::generated::units::BOUNDS;

/// `(max_width, max_height)`: the largest `left + right + 1` and `top + bottom + 1` over all 228
/// unit types, in 16-bit arithmetic. They depend only on the rules.
pub fn max_extents() -> (i16, i16) {
    BOUNDS.iter().fold((0, 0), |(w, h), &[l, t, r, b]| {
        (
            w.max(l.wrapping_add(r).wrapping_add(1)),
            h.max(t.wrapping_add(b).wrapping_add(1)),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extents_from_the_rules() {
        let (w, h) = max_extents();
        println!("unit_query_max_width = {w}, unit_query_max_height = {h}");
        assert_eq!((w, h), (256, 160));
    }

    /// Spec 9: a type with `left = right = 0` would put a unit's `R` entry before its own `L`.
    #[test]
    fn no_unit_type_has_a_zero_extent() {
        for (i, &[l, t, r, b]) in BOUNDS.iter().enumerate() {
            assert!(l != 0 || r != 0, "type {i} has zero x extents");
            assert!(t != 0 || b != 0, "type {i} has zero y extents");
        }
    }
}
