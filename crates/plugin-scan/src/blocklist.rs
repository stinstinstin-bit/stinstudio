//! Remembering which modules must not be opened again.
//!
//! # Why this exists, and why it is not optional
//!
//! On the machine step 7 was developed against, roughly twenty of the installed
//! VST3 plugins are licence-protected. Opening one whose licence does not check
//! out does not fail: it puts up a **modal activation dialog** in a separate
//! process and never returns. Out-of-process scanning survives that -- the child
//! is killed at the deadline and the parent is untouched -- but surviving is not
//! the same as being usable:
//!
//! - each such module costs a scan deadline of wall clock, so a scan of that
//!   machine takes minutes rather than seconds;
//! - and each one leaves a dialog on the user's screen. Twenty of them.
//!
//! A host that re-learned this every scan would be unusable on exactly the
//! machines that have the most plugins. So a module that hangs or takes its
//! process down is recorded, and later scans skip it. This is what every shipping
//! DAW does, and it is the difference between a plugin browser that opens and one
//! that does not.
//!
//! # The cost, stated plainly
//!
//! A plugin that is blocked *stays* blocked, including after the user licenses
//! it. [`BlockList::clear`] is the way back, and the file is plain text a user can
//! delete.

use std::collections::{btree_map::Entry, BTreeMap};
use std::path::{Path, PathBuf};

use parking_lot::Mutex;

/// Where StinStudio keeps the small persistent files a scan needs, or `None` when this
/// platform will not say.
///
/// `%LOCALAPPDATA%\WAVE\` on Windows, `$XDG_DATA_HOME`/`~/.local/share/wave`
/// elsewhere. A machine that answers neither simply gets in-memory state, which
/// still fixes the within-one-session half of the problem.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let root = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));

    Some(root?.join("WAVE"))
}

/// Full path of one of StinStudio's scan side files, or `None` -- see [`data_dir`].
pub fn data_file(file_name: &str) -> Option<PathBuf> {
    Some(data_dir()?.join(file_name))
}

/// Modules that must not be opened again.
///
/// Keyed by the module path as the scanner sees it. A [`BTreeMap`] rather than a
/// hash map so the file is written in a stable order and a human can read it.
#[derive(Debug)]
pub struct BlockList {
    blocked: Mutex<BTreeMap<PathBuf, Option<String>>>,
    /// `None` disables persistence: the list still works for this process.
    file: Option<PathBuf>,
}

impl BlockList {
    /// Load the block list named `file_name` from StinStudio's data directory.
    ///
    /// Never fails: a missing, unreadable or malformed file yields an empty list,
    /// because a broken block list must not stop a DAW from starting.
    pub fn load(file_name: &str) -> Self {
        let file = data_file(file_name);
        let blocked = file.as_deref().map(Self::read_file).unwrap_or_default();
        Self { blocked: Mutex::new(blocked), file }
    }

    /// An in-memory list that is never written anywhere. For tests.
    pub fn in_memory() -> Self {
        Self { blocked: Mutex::new(BTreeMap::new()), file: None }
    }

    /// A list backed by an explicit file. For tests, and for a caller that keeps
    /// its plugin database somewhere of its own.
    pub fn with_file(file: impl Into<PathBuf>) -> Self {
        let file = file.into();
        let blocked = Self::read_file(&file);
        Self { blocked: Mutex::new(blocked), file: Some(file) }
    }

    fn read_file(path: &Path) -> BTreeMap<PathBuf, Option<String>> {
        let Ok(text) = std::fs::read_to_string(path) else {
            return BTreeMap::new();
        };
        let mut entries: BTreeMap<_, _> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| (PathBuf::from(line), None))
            .collect();
        for line in text.lines().filter_map(|line| line.strip_prefix("# scan-reason ")) {
            if let Ok((path, reason)) = serde_json::from_str::<(PathBuf, String)>(line) {
                if let Some(slot) = entries.get_mut(&path) {
                    *slot = Some(reason);
                }
            }
        }
        entries
    }

    /// Whether `module` must be skipped.
    pub fn contains(&self, module: &Path) -> bool {
        self.blocked.lock().contains_key(module)
    }

    /// The recorded reason, when available. Legacy and manual blocks may have none.
    pub fn reason(&self, module: &Path) -> Option<String> {
        self.blocked.lock().get(module).cloned().flatten()
    }

    /// Record a module that must not be opened again, and persist the list.
    pub fn block(&self, module: &Path) -> bool {
        self.block_with_reason(module, None)
    }

    /// Reasons are comments so older releases still read the same path-based list.
    pub fn block_with_reason(&self, module: &Path, reason: Option<String>) -> bool {
        let (added, changed) = match self.blocked.lock().entry(module.to_path_buf()) {
            Entry::Vacant(slot) => {
                slot.insert(reason);
                (true, true)
            }
            Entry::Occupied(mut slot) if reason.is_some() && slot.get() != &reason => {
                slot.insert(reason);
                (false, true)
            }
            Entry::Occupied(_) => (false, false),
        };
        if changed {
            self.persist();
        }
        added
    }

    /// Remove one block after an explicit retry returned without crashing.
    pub fn unblock(&self, module: &Path) {
        if self.blocked.lock().remove(module).is_some() {
            self.persist();
        }
    }

    /// Forget everything, so the next scan tries every module again.
    pub fn clear(&self) {
        self.blocked.lock().clear();
        self.persist();
    }

    /// How many modules are blocked.
    pub fn len(&self) -> usize {
        self.blocked.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every blocked module, in path order.
    pub fn entries(&self) -> Vec<PathBuf> {
        self.blocked.lock().keys().cloned().collect()
    }

    /// The file this list is written to, if any.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    fn persist(&self) {
        let Some(file) = self.file.as_ref() else {
            return;
        };
        let mut text = String::from("# Plugin modules skipped by StinStudio. Use Retry in Settings → Plugins to scan one again.\n");
        for (path, reason) in self.blocked.lock().iter() {
            if let Some(reason) = reason {
                if let Ok(json) = serde_json::to_string(&(path, reason)) {
                    text.push_str("# scan-reason ");
                    text.push_str(&json);
                    text.push('\n');
                }
            }
            text.push_str(&path.display().to_string());
            text.push('\n');
        }
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(err) = std::fs::write(file, text) {
            log::debug!("could not write the plugin block list to {}: {err}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::scratch_dir;

    #[test]
    fn an_in_memory_list_blocks_and_forgets_without_touching_the_disk() {
        let list = BlockList::in_memory();
        let module = PathBuf::from(r"C:\plugins\Wedged.vst3");

        assert!(list.is_empty());
        assert!(list.file().is_none());
        assert!(!list.contains(&module));
        assert!(list.block(&module), "blocking is news the first time");
        assert!(!list.block(&module), "and not the second");
        assert!(list.contains(&module));
        assert_eq!(list.len(), 1);
        assert_eq!(list.entries(), vec![module]);

        list.clear();
        assert!(list.is_empty());
    }

    #[test]
    fn a_blocked_module_survives_a_restart() {
        // The whole point: a machine with twenty unlicensed plugins must not pay
        // the timeout for them again on the next launch.
        let dir = scratch_dir("block-persist");
        let file = dir.path().join("blocklist.txt");
        let module = PathBuf::from(r"C:\plugins\Unlicensed.vst3");

        {
            let list = BlockList::with_file(&file);
            list.block(&module);
        }
        assert!(file.exists(), "the list must have been written");

        let reloaded = BlockList::with_file(&file);
        assert!(reloaded.contains(&module));
        assert_eq!(reloaded.len(), 1);

        // ...and clearing it survives a restart too, so a user who licenses the
        // plugin gets it back.
        reloaded.clear();
        assert!(BlockList::with_file(&file).is_empty());
    }

    #[test]
    fn scan_reasons_survive_restart_and_do_not_create_a_block_on_their_own() {
        let dir = scratch_dir("block-reasons");
        let file = dir.path().join("blocklist.txt");
        let module = PathBuf::from(r"C:\plugins\Wedged.vst3");
        let list = BlockList::with_file(&file);
        assert!(list.block_with_reason(&module, Some("timed out\nwithout a reply".into())));
        assert_eq!(BlockList::with_file(&file).reason(&module).as_deref(), Some("timed out\nwithout a reply"));
        assert!(!list.block_with_reason(&module, Some("crashed on retry".into())));
        assert_eq!(BlockList::with_file(&file).reason(&module).as_deref(), Some("crashed on retry"));
        let comments = std::fs::read_to_string(&file).unwrap().lines().filter(|line| line.starts_with('#')).collect::<Vec<_>>().join("\n");
        std::fs::write(&file, comments).unwrap();
        assert!(!BlockList::with_file(&file).contains(&module));
    }

    #[test]
    fn comments_and_blank_lines_in_the_file_are_ignored() {
        let dir = scratch_dir("block-comments");
        let file = dir.path().join("blocklist.txt");
        std::fs::write(&file, "# a comment\n\n   \nC:\\plugins\\One.vst3\n  C:\\plugins\\Two.vst3  \n").unwrap();

        let list = BlockList::with_file(&file);
        assert_eq!(list.len(), 2);
        assert!(list.contains(Path::new(r"C:\plugins\One.vst3")));
        assert!(list.contains(Path::new(r"C:\plugins\Two.vst3")));
    }

    #[test]
    fn a_missing_or_unreadable_file_is_an_empty_list_rather_than_a_failure() {
        // A broken block list must never stop the DAW from starting.
        let missing = std::env::temp_dir().join("wave-no-such-blocklist-2f9a.txt");
        let _ = std::fs::remove_file(&missing);
        assert!(BlockList::with_file(&missing).is_empty());
    }

    #[test]
    fn the_default_location_is_under_the_users_application_data() {
        // `None` is legal (a machine that will not say where its app data lives),
        // in which case the list is in-memory only.
        if let Some(path) = data_file("vst3-blocklist.txt") {
            assert!(path.ends_with("vst3-blocklist.txt"));
            assert!(path.to_string_lossy().contains("WAVE"), "{}", path.display());
        }
    }
}
