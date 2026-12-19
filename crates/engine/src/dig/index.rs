//! The library-wide index: which files a rescan has to analyse, which are gone, and which
//! moved (relinked by content hash, so a renamed folder keeps its analysis).
//!
//! The analysis and its cache stay where they always were (the app's background workers and
//! `sample-analysis.json`, keyed by path, file size and modification time, versioned by
//! [`crate::sample_info::VERSION`]); this module adds what a library-wide browser needs on top:
//! the stamps of every file the app's library listing gives (kits and the user's folders), the
//! content hash that recognises a moved file, and the plan of a rescan. A rescan of an
//! unchanged library analyses nothing.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

/// Bytes read from each end of a file for its content hash.
const HASH_SPAN: u64 = 16 * 1024;

/// A file's size and full modification time (nanoseconds since 1970; negative before).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Stamp {
    pub size: u64,
    pub mtime: i128,
}

/// The stamp of a file, or why it cannot be read.
pub fn stamp(path: &Path) -> Result<Stamp, String> {
    let m = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let modified = m.modified().map_err(|e| e.to_string())?;
    let mtime = match modified.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    };
    Ok(Stamp { size: m.len(), mtime })
}

/// FNV-1a over the file's length and the first and last [`HASH_SPAN`] bytes: cheap on a large
/// library and the same for a file however it is renamed or moved.
pub fn content_hash(path: &Path) -> Result<u64, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    eat(&len.to_le_bytes());
    let mut buf = vec![0u8; HASH_SPAN.min(len) as usize];
    f.read_exact(&mut buf).map_err(|e| e.to_string())?;
    eat(&buf);
    if len > HASH_SPAN {
        let tail = HASH_SPAN.min(len - HASH_SPAN);
        f.seek(SeekFrom::End(-(tail as i64))).map_err(|e| e.to_string())?;
        buf.resize(tail as usize, 0);
        f.read_exact(&mut buf).map_err(|e| e.to_string())?;
        eat(&buf);
    }
    Ok(h)
}

/// The stamps of `paths` (as the app's library listing gives them: kits and the user's
/// folders), sorted by path; files that cannot be read are left out (they show as gone).
pub fn stamps(paths: &[String]) -> Vec<(String, Stamp)> {
    let mut out: Vec<(String, Stamp)> = paths.iter().filter_map(|p| stamp(Path::new(p)).ok().map(|s| (p.clone(), s))).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// What the index remembers of one file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Known {
    pub stamp: Stamp,
    /// Content hash, when it was taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<u64>,
}

/// What a rescan has to do.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rescan {
    /// New or changed files: to analyse.
    pub analyse: Vec<String>,
    /// Unchanged files: their cached answers stand.
    pub kept: usize,
    /// Known files no longer there.
    pub gone: Vec<String>,
    /// Files that are a known file moved: (old path, new path). Their answers move with them.
    pub moved: Vec<(String, String)>,
}

/// The library-wide index (versioned; written atomically).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Index {
    pub version: u32,
    pub files: BTreeMap<String, Known>,
}

/// This index's format and the analysis it was made with: anything else is rebuilt.
pub fn version() -> u32 {
    1000 + crate::sample_info::VERSION
}

impl Default for Index {
    fn default() -> Index {
        Index { version: version(), files: BTreeMap::new() }
    }
}

impl Index {
    pub fn new() -> Index {
        Index::default()
    }

    /// The index in `path`; a missing, damaged or old-version file gives an empty index (rebuilt,
    /// never trusted).
    pub fn load(path: &Path) -> Index {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<Index>(&t).ok())
            .filter(|i| i.version == version())
            .unwrap_or_default()
    }

    /// Writes the index to `path` atomically (a temporary file renamed over it).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// Plans a rescan of `listing` (all files under the scanned roots) and updates the index to
    /// it: new and changed files to analyse, unchanged ones kept, missing ones gone, and a new
    /// file whose content hash (from `hash`) matches a gone one of the same size moved. `hash`
    /// is only called for new files that could be a moved one.
    pub fn rescan(&mut self, listing: &[(String, Stamp)], hash: &dyn Fn(&str) -> Option<u64>) -> Rescan {
        let now: HashMap<&str, Stamp> = listing.iter().map(|(p, s)| (p.as_str(), *s)).collect();
        let mut r = Rescan::default();
        let gone: Vec<String> = self.files.keys().filter(|p| !now.contains_key(p.as_str())).cloned().collect();
        // gone files by size, for the moved-file check
        let mut by_size: HashMap<u64, Vec<String>> = HashMap::new();
        for p in &gone {
            by_size.entry(self.files[p].stamp.size).or_default().push(p.clone());
        }
        let mut relinked: HashSet<String> = HashSet::new();
        for (p, s) in listing {
            match self.files.get(p) {
                Some(k) if k.stamp == *s => r.kept += 1,
                Some(_) => {
                    self.files.insert(p.clone(), Known { stamp: *s, hash: None });
                    r.analyse.push(p.clone());
                }
                None => {
                    let mut moved_from = None;
                    if let Some(cands) = by_size.get(&s.size) {
                        let h = hash(p);
                        if let Some(h) = h {
                            for c in cands.iter().filter(|c| !relinked.contains(*c)) {
                                let old = self.files.get(c).and_then(|k| k.hash);
                                if old == Some(h) {
                                    moved_from = Some(c.clone());
                                    break;
                                }
                            }
                        }
                        if let Some(from) = &moved_from {
                            relinked.insert(from.clone());
                            self.files.insert(p.clone(), Known { stamp: *s, hash: h });
                        }
                    }
                    match moved_from {
                        Some(from) => r.moved.push((from, p.clone())),
                        None => {
                            self.files.insert(p.clone(), Known { stamp: *s, hash: None });
                            r.analyse.push(p.clone());
                        }
                    }
                }
            }
        }
        for p in gone {
            self.files.remove(&p);
            if !relinked.contains(&p) {
                r.gone.push(p);
            }
        }
        r
    }

    /// Records a file's content hash (taken when it was analysed), so a later move is known.
    pub fn set_hash(&mut self, path: &str, hash: u64) {
        if let Some(k) = self.files.get_mut(path) {
            k.hash = Some(hash);
        }
    }
}
