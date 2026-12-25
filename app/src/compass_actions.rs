//! Compass actions, shared by the GUI and the `stinstudio` CLI. The verbs live in the engine
//! (`wave_engine::dsp::suite::compass::api`, where they are tested); this only makes sure the
//! sampled pianos a render needs are loaded first.

use serde_json::Value;
use wave_engine::dsp::suite::compass::api;

use crate::actions::Host;

type R<T> = Result<T, String>;

pub use api::COMMANDS;

pub fn control(app: &dyn Host, cmd: &str, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> Option<R<Value>> {
    if !COMMANDS.contains(&cmd) {
        return None;
    }
    if api::RENDERS.contains(&cmd) {
        if let Err(e) = app.wait_keys() {
            return Some(Err(e));
        }
    }
    api::control(app.engine(), cmd, a, if_revision, label)
}
