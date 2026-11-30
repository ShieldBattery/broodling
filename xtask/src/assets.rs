//! GRP headers and LO overlay-offset files, read from the extracted `unit/` tree and baked next
//! to the images table. Both are addressed by `images.tbl` paths relative to `unit\`.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::names::Names;
use crate::schema::{ParsedTable, Ty};

/// The overlay columns of `images.dat` that name an LO file, in the order they are emitted.
const KINDS: [(&str, &str); 6] = [
    ("attack_overlay", "ATTACK"),
    ("damage_overlay", "DAMAGE"),
    ("special_overlay", "SPECIAL"),
    ("landing_dust_overlay", "LANDING_DUST"),
    ("lift_off_dust_overlay", "LIFT_OFF_DUST"),
    ("shield_overlay", "SHIELD"),
];

/// What the generator found, for the run's summary.
pub struct Report {
    pub images_with_grp: usize,
    /// Image ids whose GRP column is 0 (no file by design).
    pub no_grp: Vec<usize>,
    /// Image ids whose file is missing or too short, with the reason.
    pub bad_grp: Vec<(usize, String)>,
    /// Distinct LO files per kind, in `KINDS` order.
    pub lo_per_kind: [usize; 6],
    pub lo_files: usize,
    /// LO files whose frames share data, one description each.
    pub shared: Vec<String>,
}

/// Every file below `root`, keyed by its lowercase path with `/` separators.
fn index_files(root: &Path) -> Result<HashMap<String, PathBuf>, String> {
    fn walk(dir: &Path, root: &Path, out: &mut HashMap<String, PathBuf>) -> Result<(), String> {
        let entries = fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))?;
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                walk(&path, root, out)?;
            } else {
                let rel = path.strip_prefix(root).expect("below root");
                let key = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
                    .collect::<Vec<_>>()
                    .join("/");
                if out.insert(key.clone(), path).is_some() {
                    return Err(format!("two files differ only by case: {key}"));
                }
            }
        }
        Ok(())
    }
    let mut out = HashMap::new();
    walk(root, root, &mut out)
        .map_err(|e| format!("{e} (extract the unit/ GRP and LO files first, see docs)"))?;
    Ok(out)
}

/// The file at `rel` (a `/` path below `assets`, e.g. `unit/thingy/x.grp`), found
/// case-insensitively.
pub fn find_file(assets: &Path, rel: &str) -> Result<PathBuf, String> {
    let (dir, rest) = rel
        .split_once('/')
        .ok_or("find_file needs a subdirectory")?;
    index_files(&assets.join(dir))?
        .remove(&rest.to_lowercase())
        .ok_or_else(|| format!("{rel} is not extracted under {}", assets.display()))
}

struct Lo {
    path: String,
    frames: u32,
    per_frame: u32,
    offsets: Vec<(i8, i8)>,
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Parses one LO file. A file whose frames sit at the regular positions comes back with no note.
/// A file whose frames share data (several offsets pointing at the same block) is expanded to the
/// full `[frame][index]` table, which is exactly what the game's lookup reads, and comes back with
/// a note saying so. Anything else (a frame outside the data, bytes no frame reads) is an error.
fn parse_lo(path: &str, b: &[u8]) -> Result<(Lo, Option<String>), String> {
    let (frames, per_frame) = u32_at(b, 0)
        .zip(u32_at(b, 4))
        .ok_or_else(|| format!("{path}: shorter than the 8-byte header"))?;
    let frames_n = frames as usize;
    let per = per_frame as usize;
    let data_start = 8 + 4 * frames_n;
    if data_start > b.len() {
        return Err(format!(
            "{path}: offset table runs past the end of the file"
        ));
    }
    let mut covered = vec![false; b.len()];
    let mut offsets = Vec::with_capacity(frames_n * per);
    let mut regular = b.len() == data_start + frames_n * 2 * per;
    let mut distinct = std::collections::BTreeSet::new();
    for frame in 0..frames_n {
        let got =
            u32_at(b, 8 + 4 * frame).ok_or_else(|| format!("{path}: truncated offsets"))? as usize;
        if got != data_start + frame * 2 * per {
            regular = false;
        }
        distinct.insert(got);
        let end = got + 2 * per;
        if got < data_start || end > b.len() {
            return Err(format!(
                "{path}: frame {frame} reads bytes {got}..{end}, outside the data {data_start}..{}",
                b.len()
            ));
        }
        covered[got..end].fill(true);
        offsets.extend(
            b[got..end]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| (p[0] as i8, p[1] as i8)),
        );
    }
    if let Some(at) = (data_start..b.len()).find(|&i| !covered[i]) {
        return Err(format!(
            "{path}: byte {at} is read by no frame (trailing data)"
        ));
    }
    let note = (!regular).then(|| {
        format!(
            "{path}: {frames} frames x {per_frame} entries, {} distinct frame offsets, {} data bytes (a regular file would have {}): frames share data, expanded",
            distinct.len(),
            b.len() - data_start,
            frames_n * 2 * per
        )
    });
    let lo = Lo {
        path: path.to_string(),
        frames,
        per_frame,
        offsets,
    };
    Ok((lo, note))
}

/// Adds the GRP header columns to the images table and returns the source of `lo.rs`.
pub fn bake(
    assets: &Path,
    names: &Names,
    images: &mut ParsedTable<'_>,
) -> Result<(String, Report), String> {
    let files = index_files(&assets.join("unit"))?;
    let find = |tbl_path: &str| files.get(&tbl_path.to_lowercase().replace('\\', "/"));
    let read = |tbl_path: &str| find(tbl_path).map(|p| fs::read(p).map_err(|e| e.to_string()));

    let grp = images.unsigned("grp");
    let count = grp.len();
    let mut report = Report {
        images_with_grp: 0,
        no_grp: Vec::new(),
        bad_grp: Vec::new(),
        lo_per_kind: [0; 6],
        lo_files: 0,
        shared: Vec::new(),
    };

    let (mut frames, mut width, mut height) = (Vec::new(), Vec::new(), Vec::new());
    for (image, &g) in grp.iter().enumerate() {
        let mut header = (0, 0, 0);
        if g == 0 {
            report.no_grp.push(image);
        } else {
            let tbl = names
                .path(g)
                .ok_or_else(|| format!("image {image}: grp {g} is not in images.tbl"))?;
            match read(tbl) {
                None => report
                    .bad_grp
                    .push((image, format!("{tbl}: not extracted"))),
                Some(Err(e)) => report.bad_grp.push((image, format!("{tbl}: {e}"))),
                Some(Ok(b)) if b.len() < 6 => report
                    .bad_grp
                    .push((image, format!("{tbl}: only {} bytes", b.len()))),
                Some(Ok(b)) => {
                    let at = |i: usize| u32::from(u16::from_le_bytes([b[i], b[i + 1]]));
                    header = (at(0), at(2), at(4));
                    report.images_with_grp += 1;
                }
            }
        }
        frames.push(header.0);
        width.push(header.1);
        height.push(header.2);
    }
    images.push_computed("grp_frames", Ty::U16, &frames);
    images.push_computed("grp_width", Ty::U16, &width);
    images.push_computed("grp_height", Ty::U16, &height);

    // LO files, deduplicated by lowercase path and numbered in path order.
    let mut by_path: BTreeMap<String, Lo> = BTreeMap::new();
    let mut columns: Vec<Vec<Option<String>>> = Vec::new();
    let mut problems = Vec::new();
    let mut kinds_of: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (k, (col, label)) in KINDS.iter().enumerate() {
        let mut keys = Vec::new();
        for (image, &v) in images.unsigned(col).iter().enumerate() {
            if v == 0 {
                keys.push(None);
                continue;
            }
            let Some(tbl) = names.path(v) else {
                problems.push(format!("image {image} {col}: {v} is not in images.tbl"));
                keys.push(None);
                continue;
            };
            let key = tbl.to_lowercase();
            if !by_path.contains_key(&key) {
                match read(tbl) {
                    None => problems.push(format!("image {image} {col}: {tbl} not extracted")),
                    Some(Err(e)) => problems.push(format!("{tbl}: {e}")),
                    Some(Ok(b)) => match parse_lo(tbl, &b) {
                        Ok((lo, note)) => {
                            report.shared.extend(note);
                            by_path.insert(key.clone(), lo);
                        }
                        Err(e) => problems.push(e),
                    },
                }
            }
            let kinds = kinds_of.entry(key.clone()).or_default();
            if !kinds.contains(label) {
                kinds.push(label);
                report.lo_per_kind[k] += 1;
            }
            keys.push(Some(key));
        }
        columns.push(keys);
    }
    if !problems.is_empty() {
        problems.sort();
        problems.dedup();
        return Err(format!(
            "LO files that cannot be baked:\n  {}",
            problems.join("\n  ")
        ));
    }
    report.lo_files = by_path.len();
    let numbering: HashMap<&String, usize> =
        by_path.keys().enumerate().map(|(i, k)| (k, i)).collect();

    let mut out = crate::schema::header(
        "the `unit/` LO files named by arr/images.dat and arr/images.tbl",
        "// One static per distinct LO file (a name comment gives its path and which overlay columns\n\
         // use it). `offsets` is laid out `[frame][index]`: entry `frame * per_frame + index`.\n\
         // ATTACK, DAMAGE, SPECIAL, LANDING_DUST, LIFT_OFF_DUST and SHIELD hold, for each image id,\n\
         // the file of that overlay column, or `None` where the column is 0.\n",
    );
    out.push_str("\nuse crate::lo::Lo;\n");
    for (n, (key, lo)) in by_path.iter().enumerate() {
        let used = kinds_of[key].join(", ");
        let _ = writeln!(out, "\n// {} ({used})", lo.path);
        let _ = writeln!(
            out,
            "static F{n}: Lo = Lo {{\n    frames: {},\n    per_frame: {},\n    offsets: &[",
            lo.frames, lo.per_frame
        );
        // One frame per line when it is short, otherwise eight entries per line (a frame of one
        // entry gets eight frames to a line).
        let chunk = if lo.per_frame > 1 {
            (lo.per_frame as usize).min(8)
        } else {
            8
        };
        for line in lo.offsets.chunks(chunk) {
            let items: Vec<String> = line.iter().map(|(x, y)| format!("({x}, {y})")).collect();
            let _ = writeln!(out, "        {},", items.join(", "));
        }
        out.push_str("    ],\n};\n");
    }
    for ((_, label), keys) in KINDS.iter().zip(&columns) {
        let _ = writeln!(
            out,
            "\npub static {label}: [Option<&Lo>; {count}] = [\n    // image ids in rows of 8"
        );
        for line in keys.chunks(8) {
            let items: Vec<String> = line
                .iter()
                .map(|k| match k {
                    Some(k) => format!("Some(&F{})", numbering[k]),
                    None => "None".to_string(),
                })
                .collect();
            let _ = writeln!(out, "    {},", items.join(", "));
        }
        out.push_str("];\n");
    }
    Ok((out, report))
}
