//! Stable replay indices. A replay of a corpus folder is named by an index, never by its file;
//! the index was once its position in the sorted listing, which a replay added to the folder
//! shifts for every replay after it. The manifest fixes each replay's index the first time it is
//! seen, by content, so an index never changes once given: a new replay takes the next index
//! after the highest, and a removed one leaves its index unused.
//!
//! A folder's manifest is `<manifests>/<folder key>.tsv`, one `index<TAB>content key` line per
//! replay, where `<manifests>` is `BROODLING_REPLAY_MANIFESTS` or the repository's
//! `assets/replay-manifests`, and the folder key a hash of the folder's absolute path. A content
//! key is FNV-1a over the file's bytes, its length, and which copy it is among files with the
//! same bytes (in sorted path order). Nothing in it names a file or a player. A folder seen for
//! the first time gets its sorted order, as before the manifest.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The folder holding the manifests.
pub fn manifests_dir() -> PathBuf {
    std::env::var_os("BROODLING_REPLAY_MANIFESTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::repo().join("assets/replay-manifests"))
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The manifest file of a folder.
pub fn manifest_path(dir: &Path) -> PathBuf {
    let abs = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let key = fnv(abs.to_string_lossy().to_lowercase().as_bytes());
    manifests_dir().join(format!("{key:016x}.tsv"))
}

/// Each path (sorted) with its stable index, recording any new one in the folder's manifest.
/// A file that cannot be read gets no index.
pub fn index(dir: &Path, sorted: Vec<PathBuf>) -> Vec<(usize, PathBuf)> {
    index_with(&manifest_path(dir), sorted)
}

/// [`index`] with the manifest at `file`.
fn index_with(file: &Path, sorted: Vec<PathBuf>) -> Vec<(usize, PathBuf)> {
    let mut known: HashMap<String, usize> = HashMap::new();
    if let Ok(text) = std::fs::read_to_string(file) {
        for line in text.lines() {
            if let Some((i, key)) = line.split_once('\t')
                && let Ok(i) = i.parse::<usize>()
            {
                known.insert(key.to_string(), i);
            }
        }
    }
    let mut next = known.values().max().map_or(0, |m| m + 1);
    let mut copies: HashMap<(u64, usize), usize> = HashMap::new();
    let mut added = String::new();
    let mut out = BTreeMap::new();
    for path in sorted {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let content = (fnv(&bytes), bytes.len());
        let copy = copies.entry(content).or_insert(0);
        let key = format!("{:016x}:{}:{copy}", content.0, content.1);
        *copy += 1;
        let i = match known.get(&key) {
            Some(&i) => i,
            None => {
                let i = next;
                next += 1;
                known.insert(key.clone(), i);
                let _ = writeln!(added, "{i}\t{key}");
                i
            }
        };
        out.insert(i, path);
    }
    if !added.is_empty() {
        use std::io::Write as _;
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)
        {
            let _ = f.write_all(added.as_bytes());
        }
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::index_with;
    use std::path::PathBuf;

    #[test]
    fn a_replay_keeps_its_index_when_another_joins_before_it() {
        let dir = std::env::temp_dir().join(format!("broodling-manifest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let write = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).expect("write");
            p
        };
        let manifest = dir.join("manifest.tsv");
        let (b, c) = (write("b.rep", b"bee"), write("c.rep", b"see"));
        let first = index_with(&manifest, vec![b.clone(), c.clone()]);
        assert_eq!(first, vec![(0, b.clone()), (1, c.clone())]);
        // A replay sorting first, and a second copy of an existing one, take the next indices.
        let (a, d) = (write("a.rep", b"ay"), write("d.rep", b"see"));
        let again = index_with(&manifest, vec![a.clone(), b.clone(), c.clone(), d.clone()]);
        assert_eq!(again, vec![(0, b), (1, c), (2, a), (3, d)]);
        let removed: Vec<PathBuf> = again.iter().skip(1).map(|(_, p)| p.clone()).collect();
        let without_b = index_with(&manifest, removed);
        assert_eq!(without_b.first().map(|e| e.0), Some(1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
