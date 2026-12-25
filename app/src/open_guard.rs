//! A project that takes StinStudio down while it opens must not take it down at every start.
//!
//! Before a project opens (the last project at start, File → Open, a file double-clicked), its
//! path goes into `<data>/WAVE/opening.json`; the file goes away once StinStudio has survived the
//! open for [`SURVIVE`], the open failed, or StinStudio exits normally. A file still there at the
//! next start names the project StinStudio closed on: that start does not reopen it, and the UI
//! offers it back with its plugins held (`Safety::hold`), so the user can open it, save it, and
//! load the plugins one by one with Load anyway. (A plugin that crashes on load or on its first
//! audio block is the usual cause; StinStudio's own check runs each plugin alone, in another
//! process, and cannot see a crash that only happens with the project's saved state.)

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

const FILE: &str = "opening.json";
/// How long an opened project must keep StinStudio alive before it is cleared.
const SURVIVE: Duration = Duration::from_secs(20);

#[derive(Serialize, Deserialize)]
struct Marker {
    path: String,
}

pub struct OpenGuard {
    file: Option<PathBuf>,
    /// The project the last session closed on while opening it.
    crashed: Mutex<Option<String>>,
    /// The open in progress: a later open makes an earlier one's timer a no-op. Held across
    /// each write and removal of the file, so an earlier open can never remove a later one's.
    open_id: Mutex<u64>,
    survive: Duration,
}

impl OpenGuard {
    pub fn load() -> Arc<Self> {
        Self::with(wave_plugin_scan::data_file(FILE), SURVIVE)
    }

    pub fn with(file: Option<PathBuf>, survive: Duration) -> Arc<Self> {
        let crashed =
            file.as_deref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice::<Marker>(&b).ok()).map(|m| m.path);
        if let Some(p) = &crashed {
            log::warn!("StinStudio closed while opening {p}: it is not reopened at start");
        }
        if let Some(f) = &file {
            let _ = std::fs::remove_file(f);
        }
        Arc::new(Self { file, crashed: Mutex::new(crashed), open_id: Mutex::new(0), survive })
    }

    /// The project the last session closed on while opening it, if any.
    pub fn crashed(&self) -> Option<String> {
        self.crashed.lock().clone()
    }

    /// The user answered (opened it, with or without plugins, or dismissed the offer).
    pub fn clear_crashed(&self) {
        self.crashed.lock().take();
    }

    /// Whether `path` is the project the last session closed on.
    pub fn is_crashed(&self, path: &str) -> bool {
        self.crashed.lock().as_deref().is_some_and(|c| same_path(c, path))
    }

    /// `path` is about to open: an id for [`Self::opened`].
    pub fn opening(&self, path: &str) -> u64 {
        let mut cur = self.open_id.lock();
        *cur += 1;
        if let Some(f) = &self.file {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Ok(b) = serde_json::to_vec(&Marker { path: path.to_owned() }) {
                let _ = std::fs::write(f, b);
            }
        }
        *cur
    }

    /// The open `id` finished: failed (`ok` false, cleared now) or opened (cleared once StinStudio
    /// has survived it for a while).
    pub fn opened(self: &Arc<Self>, id: u64, ok: bool) {
        if !ok {
            self.clear_if(id);
            return;
        }
        let me = Arc::clone(self);
        let _ = std::thread::Builder::new().name("wave-open-guard".into()).spawn(move || {
            std::thread::sleep(me.survive);
            me.clear_if(id);
        });
    }

    fn clear_if(&self, id: u64) {
        let cur = self.open_id.lock();
        if *cur == id {
            self.remove_file();
        }
    }

    /// StinStudio exits normally: nothing it was opening took it down.
    pub fn clear(&self) {
        let _cur = self.open_id.lock();
        self.remove_file();
    }

    fn remove_file(&self) {
        if let Some(f) = &self.file {
            let _ = std::fs::remove_file(f);
        }
    }

    #[cfg(test)]
    fn marked(&self) -> Option<String> {
        let f = self.file.as_deref()?;
        serde_json::from_slice::<Marker>(&std::fs::read(f).ok()?).ok().map(|m| m.path)
    }
}

/// Windows paths compare without case (the settings and the open request may differ in case).
fn same_path(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wave-open-guard-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join(FILE)
    }

    #[test]
    fn a_session_that_dies_while_opening_names_the_project_at_the_next_start() {
        let f = scratch("dies");
        let g = OpenGuard::with(Some(f.clone()), Duration::from_secs(60));
        assert_eq!(g.crashed(), None);
        g.opening("C:\\Music\\Song.synkopa");
        g.opened(1, true); // still within its survival time when the process "dies"
        drop(g);
        let next = OpenGuard::with(Some(f.clone()), Duration::from_secs(60));
        assert_eq!(next.crashed().as_deref(), Some("C:\\Music\\Song.synkopa"));
        assert!(next.is_crashed("C:\\Music\\Song.synkopa"));
        assert!(!f.exists(), "read once: a start that survives does not blame it again");
        next.clear_crashed();
        assert_eq!(next.crashed(), None);
        assert_eq!(OpenGuard::with(Some(f), Duration::from_secs(60)).crashed(), None);
    }

    #[test]
    fn a_survived_failed_or_closed_open_is_not_blamed() {
        let f = scratch("survives");
        let g = OpenGuard::with(Some(f.clone()), Duration::from_millis(20));
        let id = g.opening("/songs/a.synkopa");
        assert_eq!(g.marked().as_deref(), Some("/songs/a.synkopa"));
        g.opened(id, true);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(g.marked(), None, "survived");

        let id = g.opening("/songs/b.synkopa");
        g.opened(id, false);
        assert_eq!(g.marked(), None, "an open that failed loaded nothing");

        g.opening("/songs/c.synkopa");
        g.clear();
        assert_eq!(g.marked(), None, "a normal exit");
    }

    #[test]
    fn an_earlier_opens_timer_does_not_clear_a_later_open() {
        let f = scratch("later");
        let g = OpenGuard::with(Some(f.clone()), Duration::from_millis(20));
        let first = g.opening("/songs/a.synkopa");
        let _second = g.opening("/songs/b.synkopa");
        g.opened(first, true);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(g.marked().as_deref(), Some("/songs/b.synkopa"));
    }
}
