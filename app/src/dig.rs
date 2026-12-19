//! Dig, the sound browser (`wave_engine::dig`): the app's side is only where things are. The
//! library's files come from the same listing the Browser shows (installed kits and the
//! user's folders, `library.rs`) plus the sounds Dig made; their analysis is the Browser's
//! background analysis and cache (`sample_index.rs`); auditions go to the engine's preview.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use tauri::Emitter;
use wave_engine::dig::service::{self, Host};
use wave_engine::sample_info::SampleInfo;
use wave_engine::Engine;

use crate::{library, App};

/// Where Make writes the sounds it makes (inside the library folder, so they are kept).
pub fn made_dir() -> PathBuf {
    library::library_dir().join("Made with Dig")
}

struct AppHost<'a>(&'a Arc<App>);

impl Host for AppHost<'_> {
    fn library_paths(&self) -> Vec<String> {
        let mut out = vec![];
        for k in library::kits().into_iter().filter(|k| k.installed) {
            if let Ok(l) = library::kit_files(&k.id) {
                out.extend(l.files.into_iter().map(|f| f.path));
            }
        }
        let folders = self.0.settings.lock().folders.clone();
        for f in folders.iter().map(PathBuf::from).chain(std::iter::once(made_dir())) {
            out.extend(library::folder_files(&f).files.into_iter().map(|f| f.path));
        }
        out.sort();
        out.dedup();
        out
    }

    fn analyses(&self, paths: &[String]) -> Vec<(String, SampleInfo)> {
        self.0.samples.current(paths)
    }

    fn generation(&self) -> u64 {
        self.0.samples.generation()
    }

    fn request(&self, paths: &[String]) -> usize {
        let handle = self.0.handle.get().cloned();
        let ready = self.0.samples.request(
            paths,
            Arc::new(move |b| {
                if let Some(h) = &handle {
                    let _ = h.emit("library-analysis", b);
                }
            }),
        );
        paths.len().saturating_sub(ready.len())
    }

    fn relink(&self, from: &str, to: &str) {
        self.0.samples.relink(from, to);
    }

    fn engine(&self) -> Option<&Engine> {
        Some(&self.0.engine)
    }

    fn made_dir(&self) -> PathBuf {
        made_dir()
    }

    fn index_file(&self) -> Option<PathBuf> {
        wave_engine::engine::scratch_dir().parent().map(|d| d.join("dig-index.json"))
    }
}

/// One Dig op (`{ "op": "search", … }`, see `wave_engine::dig::service`). Blocking: called
/// from a worker thread.
pub fn run(app: &Arc<App>, args: &Value) -> Result<Value, String> {
    app.dig.run(&AppHost(app), args)
}

/// Dig's state in the app.
pub type State = service::Dig;
