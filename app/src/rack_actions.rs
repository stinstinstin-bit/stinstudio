//! Rack actions, shared by the GUI and the `stinstudio` CLI (`wave_engine::rack` holds the edits):
//!
//! * `rack_make` `{channels?: [id | name], mode?: "layers" | "drums", name?}` → `{revision, id}`:
//!   the channels play as one, under a new rack channel. No channels: an empty rack.
//! * `rack_explode` `{id: id | name}` → `{revision, channels}`: the rack's notes and levels go to
//!   its channels.
//!
//! Each is one undo step.

use serde_json::{json, Value};
use wave_engine::rack::{explode_ops, make_ops, state, RackMode};

use crate::actions::{arg, find_channel, Host};

type R<T> = Result<T, String>;

pub const COMMANDS: &[&str] = &["rack_make", "rack_explode"];

pub fn control(app: &dyn Host, cmd: &str, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> Option<R<Value>> {
    match cmd {
        "rack_make" => Some(make(app, a, if_revision, label)),
        "rack_explode" => Some(explode(app, a, if_revision, label)),
        _ => None,
    }
}

fn make(app: &dyn Host, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let e = app.engine();
    let p = e.project();
    let mode = match arg(a, "mode").map(|m| m.as_str().unwrap_or("")) {
        None | Some("layers") => RackMode::Layers,
        Some("drums") => RackMode::Drums,
        Some(_) => return Err("`mode` is \"layers\" or \"drums\"".into()),
    };
    let chans = match arg(a, "channels") {
        None => vec![],
        Some(v) => {
            let list = v.as_array().ok_or("`channels` is a list of channel ids or names")?;
            list.iter().map(|v| find_channel(&p, v).map(|c| c.id)).collect::<R<Vec<u64>>>()?
        }
    };
    let default = if mode == RackMode::Drums { "Drum rack" } else { "Rack" };
    let name = arg(a, "name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).unwrap_or(default);
    let (id, ops) = make_ops(&p, &chans, mode, name, "#9b7cf8")?;
    let rev = e.apply_labeled(&ops, false, if_revision, Some(label.unwrap_or("Make a rack"))).map_err(|x| x.to_string())?;
    Ok(json!({ "revision": rev, "id": id }))
}

fn explode(app: &dyn Host, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let e = app.engine();
    let p = e.project();
    let c = find_channel(&p, arg(a, "id").ok_or("`id` (a rack's channel id or name) is required")?)?;
    let ops = explode_ops(&p, c.id)?;
    let channels: Vec<u64> = state(c).into_iter().flat_map(|r| &r.chains).map(|x| x.chan).collect();
    let rev = e.apply_labeled(&ops, false, if_revision, Some(label.unwrap_or("Take the rack apart"))).map_err(|x| x.to_string())?;
    Ok(json!({ "revision": rev, "channels": channels }))
}
