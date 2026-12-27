//! Recently closed unnamed projects. Crash recovery has its own lifecycle.
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use wave_engine::Engine;

/// New sketches are written as the first; `.synkopa` ones are from earlier versions.
const DRAFT_EXTENSIONS: [&str; 2] = ["stinstudio", "synkopa"];

#[derive(Serialize, Deserialize)]
pub struct Details {
    bpm: f64,
    tracks: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    id: String,
    saved_ms: u64,
    details: Option<Details>,
}

pub struct Drafts {
    dir: PathBuf,
    active: Mutex<Option<String>>,
}

impl Drafts {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, active: Mutex::new(None) }
    }

    fn path(&self, id: &str) -> Result<PathBuf, String> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            return Err("invalid draft id".into());
        }
        // a sketch kept by an earlier version stays in its own file
        let file = |ext: &str| self.dir.join(id).with_extension(ext);
        Ok(DRAFT_EXTENSIONS.iter().map(|ext| file(ext)).find(|p| p.is_file()).unwrap_or_else(|| file(DRAFT_EXTENSIONS[0])))
    }

    pub fn list(&self) -> std::io::Result<Vec<Draft>> {
        let active = self.active.lock();
        let mut rows = self.read_all()?;
        rows.retain(|row| Some(row.id.as_str()) != active.as_deref());
        rows.truncate(3);
        Ok(rows)
    }

    fn read_all(&self) -> std::io::Result<Vec<Draft>> {
        let entries = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            result => result?,
        };
        let mut rows = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if !path.extension().and_then(|s| s.to_str()).is_some_and(|x| DRAFT_EXTENSIONS.contains(&x)) {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()).filter(|id| self.path(id).is_ok()) else { continue };
            let Ok(time) = path.metadata().and_then(|m| m.modified()) else { continue };
            let saved_ms = time.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
            let details = fs::read(path.with_extension("json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
            rows.push(Draft { id: id.into(), saved_ms, details });
        }
        rows.sort_by(|a, b| b.saved_ms.cmp(&a.saved_ms).then_with(|| b.id.cmp(&a.id)));
        Ok(rows)
    }

    pub fn keep(&self, engine: &Engine) -> Result<(), String> {
        self.with_snapshot(engine, &mut self.active.lock(), None, || Ok(()))
    }

    /// Keep the outgoing project before replacing it. Retention only runs after a successful
    /// open, so a missing, invalid or stale target cannot evict an existing draft.
    pub fn switch<T>(&self, engine: &Engine, opening: Option<&str>, load: impl FnOnce() -> Result<T, String>) -> Result<Option<T>, String> {
        let mut active = self.active.lock();
        if opening.is_some() && opening == active.as_deref() {
            return Ok(None);
        }
        let result = self.with_snapshot(engine, &mut active, opening, load)?;
        *active = opening.map(str::to_owned);
        Ok(Some(result))
    }

    fn with_snapshot<T>(
        &self,
        engine: &Engine,
        active: &mut Option<String>,
        opening: Option<&str>,
        load: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let state = engine.state();
        if state.path.is_some() || !state.dirty {
            return load();
        }
        let id = active.clone().unwrap_or_else(|| {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
            format!("{time}-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
        });
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        // Serialize retention across app instances. Protect the project being opened even
        // when it is the oldest and the outgoing project needs a fourth slot.
        let lock =
            File::options().create(true).truncate(false).write(true).open(self.dir.join("drafts.lock")).map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        let path = self.path(&id)?;
        let existed = path.try_exists().map_err(|e| e.to_string())?;
        engine.save_copy(&path).map_err(|e| e.to_string())?;
        let details = Details { bpm: state.project.bpm, tracks: state.project.tracks.len() };
        if let Ok(bytes) = serde_json::to_vec(&details) {
            let _ = fs::write(path.with_extension("json"), bytes);
        }
        let result = match load() {
            Ok(result) => result,
            Err(error) => {
                if !existed {
                    if let Err(e) = self.remove(&id) {
                        log::warn!("could not remove unused draft {id}: {e}");
                    }
                }
                return Err(error);
            }
        };
        if let Err(e) = self.prune(&id, opening) {
            log::warn!("could not prune recent drafts: {e}");
        }
        *active = Some(id);
        Ok(result)
    }

    fn prune(&self, kept: &str, opening: Option<&str>) -> Result<(), String> {
        let rows = self.read_all().map_err(|e| e.to_string())?;
        let excess = rows.len().saturating_sub(3);
        for row in rows.iter().rev().filter(|r| r.id != kept && Some(r.id.as_str()) != opening).take(excess) {
            self.remove(&row.id)?;
        }
        Ok(())
    }

    fn remove(&self, id: &str) -> Result<(), String> {
        let path = self.path(id)?;
        match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
        let _ = fs::remove_file(path.with_extension("json"));
        Ok(())
    }

    pub fn named(&self) {
        let Some(id) = self.active.lock().take() else { return };
        if let Err(e) = self.remove(&id) {
            log::warn!("could not remove saved draft {id}: {e}");
        }
    }

    pub fn open(&self, engine: &Engine, id: &str, revision: u64) -> Result<Vec<String>, String> {
        engine.open_draft(&self.path(id)?, revision).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wave_engine::{NoPlugins, Op, Project};

    #[test]
    fn a_sketch_kept_by_an_earlier_version_is_listed_opened_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let drafts = Drafts::new(dir.path().into());
        let e = Engine::new(Project::empty(), Arc::new(NoPlugins));
        e.apply(&[Op::SetBpm { bpm: 97.0 }], false, None).unwrap();
        let old = dir.path().join("12-3-0.synkopa");
        e.save_copy(&old).unwrap();
        assert_eq!(drafts.list().unwrap().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["12-3-0"]);
        let again = Engine::new(Project::empty(), Arc::new(NoPlugins));
        drafts.open(&again, "12-3-0", again.revision()).unwrap();
        assert_eq!(again.project().bpm, 97.0);
        drafts.remove("12-3-0").unwrap();
        assert!(!old.exists());
        // a new one gets the app's own ending
        drafts.keep(&e).unwrap();
        let row = &drafts.read_all().unwrap()[0];
        assert!(dir.path().join(format!("{}.stinstudio", row.id)).is_file());
    }

    #[test]
    fn unnamed_sketches_survive_restart_and_reopen_without_a_save_path() {
        let dir = tempfile::tempdir().unwrap();
        let drafts = Drafts::new(dir.path().into());
        let e = Engine::new(Project::empty(), Arc::new(NoPlugins));
        drafts.keep(&e).unwrap();
        assert!(drafts.list().unwrap().is_empty());
        for bpm in [91.0, 92.0, 93.0, 94.0] {
            e.apply(&[Op::SetBpm { bpm }], false, None).unwrap();
            drafts.switch(&e, None, || e.new_project(Project::empty()).map_err(|e| e.to_string())).unwrap();
        }
        let reopened = Drafts::new(dir.path().into());
        let rows = reopened.list().unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.details.as_ref().unwrap().bpm != 91.0));
        let id = &rows[2].id;
        reopened.switch(&e, Some(id), || reopened.open(&e, id, e.revision())).unwrap();
        assert!(e.state().path.is_none());
        assert!(e.state().dirty);
        assert_eq!(e.state().project.bpm, rows[2].details.as_ref().unwrap().bpm);
        reopened.keep(&e).unwrap();
        assert_eq!(reopened.list().unwrap().len(), 2);
        reopened.named();
        assert_eq!(reopened.list().unwrap().len(), 2);
    }

    #[test]
    fn failed_open_keeps_all_three_closed_drafts() {
        let dir = tempfile::tempdir().unwrap();
        let drafts = Drafts::new(dir.path().into());
        let e = Engine::new(Project::empty(), Arc::new(NoPlugins));
        for bpm in [91.0, 92.0, 93.0] {
            e.apply(&[Op::SetBpm { bpm }], false, None).unwrap();
            drafts.switch(&e, None, || e.new_project(Project::empty()).map_err(|e| e.to_string())).unwrap();
        }
        let ids = || drafts.list().unwrap().into_iter().map(|r| r.id).collect::<Vec<_>>();
        let before = ids();
        e.apply(&[Op::SetBpm { bpm: 94.0 }], false, None).unwrap();
        let missing = dir.path().join("missing.synkopa");
        let revision = e.revision();
        assert!(drafts.switch(&e, None, || e.open_at_revision(&missing, Some(revision)).map_err(|e| e.to_string())).is_err());
        assert_eq!(ids(), before);
        assert_eq!(drafts.read_all().unwrap().len(), 3);
        assert_eq!(e.revision(), revision);
        assert_eq!(e.project().bpm, 94.0);

        let oldest = before.last().unwrap();
        assert!(drafts.switch(&e, Some(oldest), || drafts.open(&e, oldest, revision - 1)).is_err());
        assert_eq!(ids(), before);
        assert!(drafts.switch(&e, Some(oldest), || drafts.open(&e, oldest, revision)).unwrap().is_some());
        assert_eq!(e.project().bpm, 91.0);
        assert!(!ids().contains(oldest));
        assert_eq!(drafts.read_all().unwrap().len(), 3);
        assert!(drafts.switch::<()>(&e, Some(oldest), || panic!("already the open project")).unwrap().is_none());
    }
}
