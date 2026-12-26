//! Which plugins run in a separate process ("Run in a separate process"): a choice per plugin
//! on this machine, kept in `plugin-isolation.json` in StinStudio's data folder.
//!
//! It belongs to the machine, not the project: whether a plugin crashes depends on its build
//! and the system it runs on, and a project opened elsewhere should not start a process there
//! that its user never asked for. The key is the plugin's identity (format, class id, module
//! path), the same for its use as an effect and as an instrument. Unlike a safety verdict it
//! survives a plugin update: an update is no promise that the crash is fixed.

use std::collections::BTreeMap;
use std::path::PathBuf;

use parking_lot::Mutex;

const FILE: &str = "plugin-isolation.json";

/// The plugin's identity in the file. Windows paths name the same module in any letter
/// case and with either slash.
pub fn key(format: &str, cid: &str, path: &str) -> String {
    format!("{format}|{}|{}", cid.to_ascii_lowercase(), module(path))
}

#[cfg(windows)]
fn module(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

#[cfg(not(windows))]
fn module(path: &str) -> String {
    path.to_owned()
}

pub struct Isolation {
    file: Option<PathBuf>,
    set: Mutex<BTreeMap<String, bool>>,
}

impl Isolation {
    /// The user's choices.
    pub fn load() -> Self {
        Self::with(wave_plugin_scan::data_file(FILE))
    }

    /// From `file` (`None`: nothing is read or written; tests).
    pub fn with(file: Option<PathBuf>) -> Self {
        let set = file.as_deref().and_then(read).unwrap_or_default();
        Self { file, set: Mutex::new(set) }
    }

    pub fn is_isolated(&self, format: &str, cid: &str, path: &str) -> bool {
        self.set.lock().get(&key(format, cid, path)).copied().unwrap_or(false)
    }

    /// Remember the choice, keeping what another StinStudio process (the CLI, another window)
    /// wrote to the file since this one read it.
    pub fn set(&self, format: &str, cid: &str, path: &str, isolated: bool) -> Result<(), String> {
        let k = key(format, cid, path);
        let mut set = self.set.lock();
        if let Some(f) = &self.file {
            let mut on_disk = read(f).unwrap_or_default();
            if isolated {
                on_disk.insert(k.clone(), true);
            } else {
                on_disk.remove(&k);
            }
            if let Some(dir) = f.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("could not save the choice: {e}"))?;
            }
            let bytes = serde_json::to_vec_pretty(&on_disk).map_err(|e| e.to_string())?;
            let tmp = f.with_extension(format!("json.{}.tmp", std::process::id()));
            std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, f)).map_err(|e| format!("could not save the choice: {e}"))?;
            *set = on_disk;
        } else if isolated {
            set.insert(k, true);
        } else {
            set.remove(&k);
        }
        Ok(())
    }
}

fn read(f: &std::path::Path) -> Option<BTreeMap<String, bool>> {
    std::fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_kept_per_plugin_and_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("wave-isolation-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join(FILE);
        let a = Isolation::with(Some(file.clone()));
        assert!(!a.is_isolated("vst3", "ABCD", "/p/BBC.vst3"));
        a.set("vst3", "ABCD", "/p/BBC.vst3", true).unwrap();
        assert!(a.is_isolated("vst3", "abcd", "/p/BBC.vst3"), "class ids compare without case");
        assert!(!a.is_isolated("vst3", "ABCD", "/other/BBC.vst3"), "another module is another plugin");
        // another process wrote meanwhile: both choices are kept
        let b = Isolation::with(Some(file.clone()));
        b.set("clap", "org.x", "/p/x.clap", true).unwrap();
        a.set("vst3", "EF", "/p/e.vst3", true).unwrap();
        let c = Isolation::with(Some(file.clone()));
        assert!(
            c.is_isolated("vst3", "ABCD", "/p/BBC.vst3")
                && c.is_isolated("clap", "org.x", "/p/x.clap")
                && c.is_isolated("vst3", "EF", "/p/e.vst3")
        );
        // the same module spelled differently is the same plugin where the file system says so
        assert_eq!(c.is_isolated("vst3", "ABCD", "/P/bbc.VST3"), cfg!(windows));
        c.set("vst3", "ABCD", "/p/BBC.vst3", false).unwrap();
        assert!(!Isolation::with(Some(file)).is_isolated("vst3", "ABCD", "/p/BBC.vst3"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
