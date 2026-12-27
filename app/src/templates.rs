//! The user's project templates: `File → Save as template…` keeps a named copy of the current
//! project, `File → New from template` opens a fresh unnamed project from one — the drafts
//! mechanism with user-chosen names, no retention (a template stays until overwritten).
use serde::Serialize;
use std::fs;
use std::path::PathBuf;
use wave_engine::Engine;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    name: String,
    saved_ms: u64,
    /// From the saved project file itself; `None` when the file cannot be read as a project.
    bpm: Option<f64>,
    tracks: Option<usize>,
}

pub struct Templates {
    dir: PathBuf,
}

/// The comparison key for "same template name": Unicode-aware lowercasing, so `Łódź` and
/// `ŁÓDŹ` are the same template on a case-sensitive filesystem, like the user expects.
/// New templates are written as the first; `.synkopa` ones are from earlier versions and keep their file.
const TEMPLATE_EXTENSIONS: [&str; 2] = ["stinstudio", "synkopa"];

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Templates {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The template's file: its name made a safe stem with `.stinstudio` appended whole, so
    /// `Kick.v2` stays `Kick.v2.stinstudio` (`with_extension` would strip the user's own dot),
    /// a duplicate name (any casing) replaces the existing file, and `My Track/` cannot
    /// escape the folder.
    fn path_for(&self, name: &str) -> Result<PathBuf, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("template name is empty".into());
        }
        let stem = crate::actions::safe_file_stem(trimmed);
        if stem.chars().all(|c| c == '_') {
            // safe_file_stem makes every unusable character an underscore: nothing left is a name
            return Err("template name is empty".into());
        }
        Ok(self.existing(&stem).unwrap_or_else(|| self.dir.join(format!("{stem}.{}", TEMPLATE_EXTENSIONS[0]))))
    }

    /// The file of an existing template named `stem` (any casing), if there is one. The
    /// match keeps its existing filename, so a second save never splits into two files.
    fn existing(&self, stem: &str) -> Option<PathBuf> {
        let name = self.list().ok()?.into_iter().find(|t| same_name(&t.name, stem))?.name;
        TEMPLATE_EXTENSIONS.iter().map(|ext| self.dir.join(format!("{name}.{ext}"))).find(|p| p.is_file())
    }

    /// The template's metadata, read from the saved project file — the one source that
    /// cannot go stale (a sidecar could be left behind by a failed write).
    fn details(path: &std::path::Path) -> (Option<f64>, Option<usize>) {
        let Ok(text) = fs::read_to_string(path) else { return (None, None) };
        let Ok(doc) = serde_json::from_str::<serde_json::Value>(&text) else { return (None, None) };
        let pj = doc.get("project").unwrap_or(&doc);
        let bpm = pj.get("bpm").and_then(serde_json::Value::as_f64);
        let tracks = pj.get("tracks").and_then(serde_json::Value::as_array).map(|t| t.len());
        (bpm, tracks)
    }

    pub fn list(&self) -> std::io::Result<Vec<Template>> {
        let entries = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            result => result?,
        };
        let mut rows = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if !path.extension().and_then(|s| s.to_str()).is_some_and(|x| TEMPLATE_EXTENSIONS.contains(&x)) {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            let Ok(time) = path.metadata().and_then(|m| m.modified()) else { continue };
            let saved_ms = time.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
            let (bpm, tracks) = Self::details(&path);
            rows.push(Template { name: name.into(), saved_ms, bpm, tracks });
        }
        rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)));
        Ok(rows)
    }

    /// Keep the current project as a template. An existing template of the same name is replaced.
    pub fn save(&self, engine: &Engine, name: &str) -> Result<(), String> {
        let path = self.path_for(name)?;
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        engine.save_copy(&path).map_err(|e| e.to_string())
    }

    /// Open a template as a fresh unnamed project (Save asks where to put it).
    pub fn open(&self, engine: &Engine, name: &str, revision: u64) -> Result<Vec<String>, String> {
        let path = self.path_for(name)?;
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Err(format!("no template named {name}"));
        }
        engine.open_draft(&path, revision).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wave_engine::{NoPlugins, Op, Project};

    fn engine_with(bpm: f64) -> Arc<Engine> {
        let e = Engine::new(Project::empty(), Arc::new(NoPlugins));
        e.apply(&[Op::SetBpm { bpm }], false, None).unwrap();
        e
    }

    #[test]
    fn a_saved_template_lists_reopens_and_overwrites_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let t = Templates::new(dir.path().into());
        let e = engine_with(96.0);
        t.save(&e, "My Beat").unwrap();
        t.save(&e, "weird/name:?*").unwrap();
        let rows = t.list().unwrap();
        assert_eq!(rows.len(), 2, "the name is made a safe file stem: {:?}", rows.iter().map(|r| &r.name).collect::<Vec<_>>());
        assert_eq!(rows[0].name, "My Beat");
        assert_eq!(rows[0].bpm, Some(96.0));
        assert_eq!(rows[0].tracks, Some(e.project().tracks.len()), "metadata comes from the saved project file");
        // saving again under the same name (any casing) replaces, not duplicates
        let e2 = engine_with(140.0);
        t.save(&e2, "MY BEAT").unwrap();
        assert_eq!(t.list().unwrap().len(), 2);
        assert_eq!(t.list().unwrap()[0].bpm, Some(140.0));
        // a fresh engine opens it as an unnamed project at that content
        let e3 = Engine::new(Project::empty(), Arc::new(NoPlugins));
        e3.apply(&[Op::SetBpm { bpm: 88.0 }], false, None).unwrap();
        let rev = e3.revision();
        t.open(&e3, "My Beat", rev).unwrap();
        assert_eq!(e3.project().bpm, 140.0);
        assert!(e3.state().path.is_none(), "a template opens unnamed");
        assert!(e3.state().dirty);
        assert!(t.open(&e3, "Missing", rev).is_err());
    }

    #[test]
    fn a_template_from_an_earlier_version_still_opens_and_saves_to_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let t = Templates::new(dir.path().into());
        let old = dir.path().join("Old Beat.synkopa");
        engine_with(91.0).save_copy(&old).unwrap();
        let e = engine_with(88.0);
        t.open(&e, "Old Beat", e.revision()).unwrap();
        assert_eq!(e.project().bpm, 91.0);
        t.save(&engine_with(133.0), "old beat").unwrap();
        assert_eq!(t.list().unwrap().len(), 1, "one template, not two files");
        assert_eq!(t.list().unwrap()[0].bpm, Some(133.0));
        t.save(&e, "New Beat").unwrap();
        assert!(old.is_file() && dir.path().join("New Beat.stinstudio").is_file());
    }

    #[test]
    fn dotted_template_names_stay_distinct() {
        // `with_extension` would turn Kick.v2 into Kick.stinstudio and fold the two together
        let dir = tempfile::tempdir().unwrap();
        let t = Templates::new(dir.path().into());
        t.save(&engine_with(96.0), "Kick.v2").unwrap();
        t.save(&engine_with(140.0), "Kick.v3").unwrap();
        let rows = t.list().unwrap();
        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Kick.v2", "Kick.v3"]);
        let e = engine_with(88.0);
        let rev = e.revision();
        t.open(&e, "Kick.v2", rev).unwrap();
        assert_eq!(e.project().bpm, 96.0);
        t.open(&e, "Kick.v3", e.revision()).unwrap();
        assert_eq!(e.project().bpm, 140.0);
        // a same-stem save with another dotted suffix replaces only its own file
        t.save(&engine_with(150.0), "Kick.v2").unwrap();
        let rows = t.list().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows.iter().find(|r| r.name == "Kick.v2").unwrap().bpm, Some(150.0));
    }

    #[test]
    fn non_ascii_casing_resolves_to_one_template() {
        let dir = tempfile::tempdir().unwrap();
        let t = Templates::new(dir.path().into());
        t.save(&engine_with(96.0), "Łódź").unwrap();
        t.save(&engine_with(140.0), "ŁÓDŹ").unwrap();
        let rows = t.list().unwrap();
        assert_eq!(rows.len(), 1, "any-casing replacement folds accented letters too");
        assert_eq!(rows[0].name, "Łódź", "the existing filename is preserved");
        assert_eq!(rows[0].bpm, Some(140.0));
        let e = engine_with(88.0);
        t.open(&e, "łódź", e.revision()).unwrap();
        assert_eq!(e.project().bpm, 140.0, "opening by alternate casing finds the file");
    }

    #[test]
    fn an_empty_or_blank_name_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let t = Templates::new(dir.path().into());
        let e = engine_with(120.0);
        assert!(t.save(&e, "").is_err());
        assert!(t.save(&e, "///:?").is_err());
        assert!(t.list().unwrap().is_empty());
    }
}
