//! The pylon power mask, derived the way the game does at start-up
//! (`initialize_pylon_power_field_mask`, `docs/spec/construction.md` 1.1.4) from the first frame
//! of `unit/thingy/juice01.grp` (image 0x248).

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::schema;

/// The extracted file, relative to the assets directory (matched case-insensitively).
const FILE: &str = "unit/thingy/juice01.grp";

fn u16_at(b: &[u8], at: usize) -> Result<usize, String> {
    b.get(at..at + 2)
        .map(|s| usize::from(u16::from_le_bytes([s[0], s[1]])))
        .ok_or_else(|| format!("juice01.grp: read past the end at {at}"))
}

fn byte_at(b: &[u8], at: usize) -> Result<u8, String> {
    b.get(at)
        .copied()
        .ok_or_else(|| format!("juice01.grp: read past the end at {at}"))
}

/// `pylon_power_source_sample`: whether pixel `(cx - 1, cy)` of the frame is opaque, by walking
/// the row's RLE with `n = cx` and judging the last control byte read.
fn sample(
    b: &[u8],
    table: usize,
    fw: usize,
    fh: usize,
    cx: usize,
    cy: usize,
) -> Result<bool, String> {
    if cx >= fw || cy >= fh {
        return Ok(false);
    }
    let mut at = table + u16_at(b, table + 2 * cy)?;
    let mut n = cx as i64;
    loop {
        let c = byte_at(b, at)?;
        at += 1;
        let (count, data) = if c & 0x80 != 0 {
            (c & 0x7f, 0)
        } else if c & 0x40 != 0 {
            (c & 0x3f, 1)
        } else {
            (c, usize::from(c))
        };
        at += data;
        n -= i64::from(count);
        if n <= 0 {
            return Ok(c & 0x80 == 0);
        }
    }
}

/// Builds `pylon.rs`; returns the source and a one-line summary.
pub fn generate(assets: &Path) -> Result<(String, String), String> {
    let path = crate::assets::find_file(assets, FILE)?;
    let b = fs::read(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    if b.len() < 6 + 8 || u16_at(&b, 0)? < 1 {
        return Err("juice01.grp: no frame 0".into());
    }
    // Frame 0 header at 6: x offset, y offset, width, height, line table offset.
    let fw = usize::from(byte_at(&b, 6 + 2)?);
    let fh = usize::from(byte_at(&b, 6 + 3)?);
    let table = b
        .get(6 + 4..6 + 8)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
        .ok_or("juice01.grp: short frame header")?;
    let (hw, hh) = ((fw + 15) >> 5, (fh + 15) >> 5);
    let (cols, rows) = (2 * hw, 2 * hh);

    let mut mask = vec![false; cols * rows];
    for j in 0..hh {
        for i in 0..hw {
            let on = sample(&b, table, fw, fh, 16 + 32 * i, 16 + 32 * j)?;
            for col in [hw + i, hw - 1 - i] {
                for row in [j, rows - 1 - j] {
                    mask[col + cols * row] = on;
                }
            }
        }
    }
    let lit = mask.iter().filter(|&&m| m).count();
    if lit == 0 || lit == mask.len() {
        return Err("pylon mask is degenerate".into());
    }

    let mut s = schema::header(
        "`unit/thingy/juice01.grp` (image 0x248), frame 0",
        "// The pylon power field: `MASK[row][col]`, `2 * HW / 32` columns by `2 * HH / 32` rows, the\n\
         // top-right quadrant of the frame mirrored both ways. Cell `(col, row)` covers the offsets\n\
         // `dx` in `col * 32 - HW ..= col * 32 - HW + 31` (likewise `dy`) from the pylon's center.\n\
         // `#` marks a powered cell. See `docs/spec/construction.md` 1.1.4.\n",
    );
    let _ = writeln!(s, "\n/// Frame 0's width and height in pixels.");
    let _ = writeln!(s, "pub const FRAME_SIZE: (u32, u32) = ({fw}, {fh});");
    let _ = writeln!(
        s,
        "/// Half the field's width in pixels.\npub const HW: i32 = {};",
        hw * 32
    );
    let _ = writeln!(
        s,
        "/// Half the field's height in pixels.\npub const HH: i32 = {};",
        hh * 32
    );
    let _ = writeln!(s, "/// Mask columns.\npub const COLS: usize = {cols};");
    let _ = writeln!(s, "/// Mask rows.\npub const ROWS: usize = {rows};\n");
    let _ = writeln!(s, "pub static MASK: [[bool; COLS]; ROWS] = [");
    for row in mask.chunks(cols) {
        let art: String = row.iter().map(|&m| if m { '#' } else { '.' }).collect();
        let vals: Vec<&str> = row
            .iter()
            .map(|&m| if m { "true" } else { "false" })
            .collect();
        let _ = writeln!(s, "    // {art}\n    [{}],", vals.join(", "));
    }
    s.push_str("];\n");
    Ok((
        s,
        format!("pylon: frame {fw}x{fh}, mask {cols}x{rows}, {lit} cells powered"),
    ))
}
