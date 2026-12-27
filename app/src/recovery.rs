//! Crash recovery: the autosave.
//!
//! The autosave never writes over the project's own file, so the last save the user made stays
//! as it was (FL Studio, Ableton Live and Logic keep their autosaves apart too). Instead, every
//! tick with unsaved changes writes this session's snapshot to `<data>/WAVE/Recovery/<session>.stinstudio`,
//! with `<session>.json` naming the project file the changes belong to (none for a project that
//! was never saved). The snapshot is removed when nothing is unsaved any more (Save), the project
//! is replaced (New/Open), or StinStudio exits normally; a snapshot that is still there at the next
//! start therefore belongs to a session that crashed or was killed, and the UI offers it back:
//! a named project reopens as that file with the snapshot's changes unsaved.
//!
//! Every running StinStudio holds an exclusive lock on its own `<session>.lock` for its
//! whole life, so two windows never offer (or delete) each other's copy: a copy is
//! an orphan only when nobody holds its lock.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::Serialize;
use wave_engine::Engine;

/// A copy left behind by a session that did not exit normally.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Orphan {
    /// Opaque id for `restore` / `discard` (the copy's file stem).
    pub id: String,
    /// When the copy was last written, ms since the Unix epoch.
    pub saved_ms: u64,
    /// The project file the changes belong to (`None`: a project that was never saved).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

/// `<session>.json` beside a snapshot: the project file it belongs to.
#[derive(serde::Deserialize, Serialize)]
struct Meta {
    project: Option<String>,
}

fn meta_path(copy: &Path) -> PathBuf {
    copy.with_extension("json")
}

fn read_meta(copy: &Path) -> Option<String> {
    let text = std::fs::read_to_string(meta_path(copy)).ok()?;
    serde_json::from_str::<Meta>(&text).ok()?.project
}

pub struct Recovery {
    dir: PathBuf,
    /// This session's copy.
    file: PathBuf,
    /// Held for the session's lifetime; `None` when the folder is not writable
    /// (recovery is then off and every call is a no-op).
    lock: Mutex<Option<File>>,
}

pub fn default_dir() -> PathBuf {
    wave_engine::engine::scratch_dir().parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir).join("Recovery")
}

fn now_ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Ids are file stems this module made: digits and dashes. Anything else is refused,
/// so a bad id can never point outside the folder.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_digit() || c == '-')
}

impl Recovery {
    pub fn start(dir: PathBuf) -> Self {
        // unique even for two sessions of one process started in the same millisecond (tests)
        static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let id = format!("{}-{}-{seq}", std::process::id(), now_ms(SystemTime::now()));
        let file = dir.join(format!("{id}.stinstudio"));
        let lock = std::fs::create_dir_all(&dir)
            .and_then(|_| File::create(dir.join(format!("{id}.lock"))))
            .and_then(|f| f.try_lock().map(|_| f).map_err(std::io::Error::other));
        let lock = match lock {
            Ok(f) => Some(f),
            Err(e) => {
                log::warn!("crash recovery is off: {}: {e}", dir.display());
                None
            }
        };
        Self { dir, file, lock: Mutex::new(lock) }
    }

    /// Every take keeps a safety copy beside this session's snapshot.
    pub fn guard_takes(&self, engine: &Engine) {
        if self.enabled() {
            engine.set_take_safety(self.file.with_extension(""));
        }
    }

    fn enabled(&self) -> bool {
        self.lock.lock().is_some()
    }

    /// The autosave tick: keeps this session's snapshot in step with the project's unsaved
    /// changes, saved or never saved. Returns whether a snapshot was written. A project with
    /// nothing to lose needs none, so an old one is removed. The project's own file is never
    /// touched.
    pub fn write(&self, engine: &Engine) -> Result<bool, String> {
        if !self.enabled() {
            return Ok(false);
        }
        let st = engine.state();
        // while a take is recorded there is a snapshot even with nothing unsaved: the take's safety
        // copy is given back into it
        if !st.dirty && !engine.taking() {
            self.clear();
            return Ok(false);
        }
        // the name first: a snapshot is never offered back under the wrong file
        let meta = serde_json::to_string(&Meta { project: st.path.clone() }).map_err(|e| e.to_string())?;
        std::fs::write(meta_path(&self.file), meta).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        engine.save_copy(&self.file).map_err(|e| e.to_string())?;
        Ok(true)
    }

    /// Drops this session's snapshot (the project was saved, replaced, or StinStudio is exiting
    /// after the user answered the unsaved-changes question).
    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.file);
        let _ = std::fs::remove_file(meta_path(&self.file));
    }

    /// Ends the session: the copy and the lock go.
    pub fn close(&self) {
        self.clear();
        if self.unlock() {
            let _ = std::fs::remove_file(self.file.with_extension("lock"));
        }
    }

    /// Lets go of the lock; false if it was not held. Closing the file is not enough: a program
    /// being started at that moment (a plugin's process) holds a copy of it until it runs.
    fn unlock(&self) -> bool {
        let f = self.lock.lock().take();
        if let Some(f) = &f {
            let _ = f.unlock();
        }
        f.is_some()
    }

    /// Copies of sessions that are not running any more, newest first.
    pub fn orphans(&self) -> Vec<Orphan> {
        if !self.enabled() {
            return vec![];
        }
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return vec![];
        };
        let mut out = vec![];
        for e in rd.flatten() {
            let p = e.path();
            if !matches!(p.extension().and_then(|x| x.to_str()), Some("stinstudio" | "synkopa" | "wave")) || p == self.file {
                continue;
            }
            let Some(id) = p.file_stem().and_then(|s| s.to_str()).filter(|s| valid_id(s)).map(str::to_owned) else {
                continue;
            };
            if !self.owner_gone(&id) {
                continue;
            }
            let saved_ms = e.metadata().and_then(|m| m.modified()).map(now_ms).unwrap_or(0);
            out.push(Orphan { id, saved_ms, project: read_meta(&p) });
        }
        out.sort_by_key(|o| std::cmp::Reverse(o.saved_ms));
        out
    }

    /// True when no running StinStudio holds `id`'s lock (or the lock file is gone).
    fn owner_gone(&self, id: &str) -> bool {
        match File::options().write(true).open(self.dir.join(format!("{id}.lock"))) {
            Ok(f) => f.try_lock().is_ok(),
            Err(_) => true,
        }
    }

    fn orphan_path(&self, id: &str) -> Result<PathBuf, String> {
        if !valid_id(id) || !self.owner_gone(id) {
            return Err(format!("no recovered project `{id}`"));
        }
        // `.synkopa`, `.wave`: a copy left by an earlier version
        ["stinstudio", "synkopa", "wave"]
            .iter()
            .map(|ext| self.dir.join(format!("{id}.{ext}")))
            .find(|p| p.is_file())
            .ok_or_else(|| format!("no recovered project `{id}`"))
    }

    /// Opens an orphan with its changes unsaved: as the project file it belongs to (Save writes
    /// there, closing asks first), or as an unsaved project when it never had one. The copy
    /// becomes this session's own, so it stays protected until the user saves it.
    pub fn restore(&self, engine: &Engine, id: &str) -> Result<Vec<String>, String> {
        let p = self.orphan_path(id)?;
        let project = read_meta(&p).map(PathBuf::from);
        let mut warnings = engine.open_recovered_for(&p, project.as_deref()).map_err(|e| e.to_string())?;
        // a take was being recorded: it goes where it was
        if let Err(e) = engine.recover_take(&p.with_extension("")) {
            warnings.push(format!("The recording that was running could not be brought back: {e}"));
        }
        if std::fs::rename(&p, &self.file).is_err() {
            // another file system or a locked file: write a fresh copy, then drop the old one
            engine.save_copy(&self.file).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&p);
        }
        if std::fs::rename(meta_path(&p), meta_path(&self.file)).is_err() {
            let _ = std::fs::remove_file(meta_path(&p));
        }
        let _ = std::fs::remove_file(self.dir.join(format!("{id}.lock")));
        Ok(warnings)
    }

    /// Deletes an orphan the user does not want back.
    pub fn discard(&self, id: &str) -> Result<(), String> {
        let p = self.orphan_path(id)?;
        std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let _ = std::fs::remove_file(p.with_extension("take"));
        let _ = std::fs::remove_file(p.with_extension("take.json"));
        let _ = std::fs::remove_file(meta_path(&p));
        let _ = std::fs::remove_file(self.dir.join(format!("{id}.lock")));
        Ok(())
    }
}

impl Drop for Recovery {
    fn drop(&mut self) {
        // only the lock: a session that ends without `close` (a panic unwinding through
        // here) keeps its copy so the next start can offer it
        self.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wave_engine::{NoPlugins, Op, Project};

    /// The app is killed while a first take is recorded into a project with nothing unsaved.
    #[test]
    fn a_take_that_was_running_when_the_app_was_killed_is_offered_and_comes_back() {
        let dir = tmp("take");
        let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
        {
            let a = Recovery::start(dir.clone());
            a.guard_takes(&e);
            assert!(!a.write(&e).unwrap(), "nothing unsaved, nothing recorded: no copy");
            let mut rt = e.create_rt(48_000.0, 256);
            e.set_transport(None, Some(false), Some(true), None);
            e.play(0.0);
            let (mut l, mut r) = ([0f32; 256], [0f32; 256]);
            let input = [0.3f32; 256];
            for _ in 0..188 {
                rt.process(&mut l, &mut r, Some((&input, &input)));
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert!(a.write(&e).unwrap(), "a take is running: there is a copy of the project");
            let f = a.file.with_extension("take");
            let t = std::time::Instant::now();
            while std::fs::metadata(&f).map_or(0, |m| m.len()) < 188 * 256 * 8 {
                assert!(t.elapsed().as_secs() < 10, "the take never reached the disk");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            // dropped without `close`: the app was killed
        }
        let b = Recovery::start(dir.clone());
        let orphans = b.orphans();
        assert_eq!(orphans.len(), 1);
        let e2 = Engine::new(Project::routed(), Arc::new(NoPlugins));
        assert_eq!(b.restore(&e2, &orphans[0].id).unwrap(), Vec::<String>::new());
        let (p, had) = (e2.project(), Project::routed().sources.len());
        assert_eq!(p.sources.len(), had + 1, "the recording is in the song");
        assert!((p.sources[had].dur - 1.0).abs() < 0.1, "{}", p.sources[had].dur);
        assert!(e2.state().dirty, "and asks to be saved");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wave-recovery-{tag}-{}-{}", std::process::id(), now_ms(SystemTime::now())));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn edited() -> Arc<Engine> {
        let e = Engine::new(Project::empty(), Arc::new(NoPlugins));
        e.apply(&[Op::SetBpm { bpm: 137.0 }], false, None).unwrap();
        assert!(e.state().dirty);
        e
    }

    #[test]
    fn an_unsaved_project_survives_a_crash_and_comes_back_unsaved() {
        let dir = tmp("crash");
        let e = edited();
        let a = Recovery::start(dir.clone());
        assert!(a.write(&e).unwrap());
        // the session "crashes": no close(), the process lock just goes away
        drop(a);

        let b = Recovery::start(dir.clone());
        let o = b.orphans();
        assert_eq!(o.len(), 1, "{o:?}");
        let e2 = Engine::new(Project::empty(), Arc::new(NoPlugins));
        b.restore(&e2, &o[0].id).unwrap();
        let st = e2.state();
        assert_eq!(st.project.bpm, 137.0);
        assert!(st.path.is_none(), "a recovered project must not pretend to have a file");
        assert!(st.dirty, "a recovered project has unsaved changes");
        // the copy is now this session's own: offered to nobody, still on disk
        assert!(b.orphans().is_empty());
        assert!(b.file.is_file());
        b.close();
        assert!(!b.file.is_file());
        assert!(Recovery::start(dir.clone()).orphans().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_copy_left_by_an_earlier_version_is_still_offered() {
        for ext in ["synkopa", "wave"] {
            offers_a_copy_ending_in(ext);
        }
    }

    fn offers_a_copy_ending_in(ext: &str) {
        let dir = tmp(&format!("legacy-{ext}"));
        let a = Recovery::start(dir.clone());
        assert!(a.write(&edited()).unwrap());
        assert_eq!(a.file.extension().and_then(|x| x.to_str()), Some("stinstudio"));
        // those versions wrote `<session>.synkopa`, and before that `<session>.wave`
        let legacy = a.file.with_extension(ext);
        std::fs::rename(&a.file, &legacy).unwrap();
        drop(a);

        let b = Recovery::start(dir.clone());
        let o = b.orphans();
        assert_eq!(o.len(), 1, "{o:?}");
        let e = Engine::new(Project::empty(), Arc::new(NoPlugins));
        b.restore(&e, &o[0].id).unwrap();
        assert_eq!(e.state().project.bpm, 137.0);
        assert!(!legacy.exists(), "the old copy became this session's own");
        assert!(b.file.is_file());
        b.close();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_running_session_is_never_offered_to_another() {
        let dir = tmp("live");
        let e = edited();
        let a = Recovery::start(dir.clone());
        a.write(&e).unwrap();
        let b = Recovery::start(dir.clone());
        assert!(b.orphans().is_empty());
        let id = a.file.file_stem().unwrap().to_str().unwrap().to_owned();
        assert!(b.discard(&id).is_err());
        assert!(a.file.is_file());
        a.close();
        b.close();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_normal_exit_leaves_nothing_to_recover() {
        let dir = tmp("clean");
        let e = edited();
        let a = Recovery::start(dir.clone());
        a.write(&e).unwrap();
        a.close();
        assert!(Recovery::start(dir.clone()).orphans().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_saved_and_clean_project_needs_no_copy() {
        let dir = tmp("saved");
        let e = edited();
        let a = Recovery::start(dir.clone());
        assert!(a.write(&e).unwrap());
        e.save(&dir.join("Song.wave")).unwrap();
        assert!(!a.write(&e).unwrap());
        assert!(!a.file.is_file(), "the copy goes once nothing is unsaved");
        let clean = Engine::new(Project::empty(), Arc::new(NoPlugins));
        assert!(!a.write(&clean).unwrap());
        a.close();
        std::fs::remove_dir_all(&dir).ok();
    }

    fn bpm_in(file: &Path) -> f64 {
        let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        doc["project"]["bpm"].as_f64().unwrap()
    }

    /// Issue #125: the autosave of a saved project must never replace the user's own save
    /// (nor its backup); its changes come back from the snapshot, as that project, after a crash.
    #[test]
    fn the_autosave_never_writes_over_the_saved_project() {
        let dir = tmp("named");
        let song = dir.join("Autosave-test.synkopa");
        let e = Engine::new(Project::empty(), Arc::new(NoPlugins));
        e.apply(&[Op::SetBpm { bpm: 128.0 }], false, None).unwrap();
        e.save(&song).unwrap();
        let a = Recovery::start(dir.clone());
        for bpm in [141.0, 147.0] {
            e.apply(&[Op::SetBpm { bpm }], false, None).unwrap();
            assert!(a.write(&e).unwrap(), "unsaved changes of a saved project get a snapshot");
            assert_eq!(bpm_in(&song), 128.0, "the saved file stays as the user saved it");
            assert!(!wave_engine::engine::backup_path(&song).exists(), "no backup churn either");
        }
        assert_eq!(e.state().path.as_deref(), Some(song.to_str().unwrap()));
        assert!(e.state().dirty, "the autosave does not mark the project saved");
        drop(a); // crash

        let b = Recovery::start(dir.clone());
        let o = b.orphans();
        assert_eq!(o.len(), 1, "{o:?}");
        assert_eq!(o[0].project.as_deref(), Some(song.to_str().unwrap()), "the offer names the project");
        let e2 = Engine::new(Project::empty(), Arc::new(NoPlugins));
        b.restore(&e2, &o[0].id).unwrap();
        let st = e2.state();
        assert_eq!(st.project.bpm, 147.0, "the latest snapshot comes back");
        assert_eq!(st.path.as_deref(), Some(song.to_str().unwrap()), "as the project it belongs to");
        assert!(st.dirty, "with its changes unsaved: Save writes them, closing asks");
        assert_eq!(bpm_in(&song), 128.0);
        // Save then writes the recovered changes to the project, and the snapshot goes
        e2.save(&song).unwrap();
        assert_eq!(bpm_in(&song), 147.0);
        assert!(!b.write(&e2).unwrap());
        assert!(!b.file.is_file() && !meta_path(&b.file).is_file());
        b.close();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn discard_deletes_the_orphan_and_bad_ids_are_refused() {
        let dir = tmp("discard");
        let e = edited();
        let a = Recovery::start(dir.clone());
        a.write(&e).unwrap();
        drop(a);
        let b = Recovery::start(dir.clone());
        let id = b.orphans()[0].id.clone();
        assert!(b.discard("../../etc/passwd").is_err());
        b.discard(&id).unwrap();
        assert!(b.orphans().is_empty());
        b.close();
        std::fs::remove_dir_all(&dir).ok();
    }
}
