//! Styles actions, shared by the GUI and the `stinstudio` CLI. The verbs live in the engine
//! (`wave_engine::styles::api`, where they are tested); this names the folders (your Styles,
//! and the FX chain presets that load as one-part Styles) and makes sure what an apply plays is
//! loaded first.

use serde_json::Value;
use wave_engine::styles::api::{self, Dirs};
use wave_engine::styles::NoFinder;

use crate::actions::Host;

type R<T> = Result<T, String>;

pub use api::COMMANDS;

/// The verbs that change the song (they may load hosted plugins or sampled pianos it uses).
const EDITS: &[&str] = &["style_restyle", "style_apply_part", "style_new_song", "style_macro"];

pub fn control(app: &dyn Host, cmd: &str, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> Option<R<Value>> {
    if !COMMANDS.contains(&cmd) {
        return None;
    }
    if cmd == "style_save" {
        // a part holds a hosted plugin's state: read from the running plugins
        app.ensure_live_plugins();
    }
    if EDITS.contains(&cmd) {
        if let Err(e) = app.wait_keys() {
            return Some(Err(e));
        }
    }
    let dirs = Dirs { styles: app.style_dir(), chains: app.fx_chain_dir() };
    // Dig is not in this build: sounds are found by path and content hash only (see `SoundFinder`)
    api::control(app.engine(), &dirs, &NoFinder, cmd, a, if_revision, label)
}
