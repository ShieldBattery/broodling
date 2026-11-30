//! Compile-time transposition of the generated row listings into dense per-field columns.
//!
//! Generated modules write each entry as a `Row` in a `const ROWS` (readable, and not emitted
//! into the binary) and build every `pub static` column from it with these macros.

/// A column covering every row: `[ROWS[0].field, ROWS[1].field, ...]`.
macro_rules! full_column {
    ($rows:expr, $field:ident, $len:expr) => {{
        let rows = &$rows;
        let mut out = [rows[0].$field; $len];
        let mut i = 0;
        while i < $len {
            out[i] = rows[i].$field;
            i += 1;
        }
        out
    }};
}

/// A column covering rows `first..first + len` of an `Option` field. A `None` inside the range or
/// a `Some` outside it fails compilation.
macro_rules! partial_column {
    ($rows:expr, $count:expr, $field:ident, $first:expr, $len:expr) => {{
        let rows = &$rows;
        let mut out = match rows[$first].$field {
            Some(v) => [v; $len],
            None => panic!("partial column: None inside its range"),
        };
        let mut i = 0;
        while i < $count {
            let inside = i >= $first && i < $first + $len;
            match (rows[i].$field, inside) {
                (Some(v), true) => out[i - $first] = v,
                (None, false) => {}
                (None, true) => panic!("partial column: None inside its range"),
                (Some(_), false) => panic!("partial column: Some outside its range"),
            }
            i += 1;
        }
        out
    }};
}
