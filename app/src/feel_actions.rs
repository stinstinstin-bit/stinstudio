//! The groove pool from the command line and agents (`stinstudio grooves`), and the read-only
//! `extract_groove` the app's menus use. Editing goes through the same ops as the UI's.

use serde_json::{json, Value};
use wave_engine::feel::{self, Groove, GrooveBase, GrooveUse};
use wave_engine::{Id, Op, Project};

use crate::actions::{arg, as_index, find_channel, need_u64, opt_f64, Host, R};

pub fn control(app: &dyn Host, cmd: &str, a: &Value, if_revision: Option<u64>) -> Option<R<Value>> {
    Some(match cmd {
        "extract_groove" => extract(app, a).and_then(|g| serde_json::to_value(g).map_err(|e| e.to_string())),
        "grooves" => grooves(app, a, if_revision),
        _ => return None,
    })
}

/// `extract_groove {clipId | patternId, ch?, base?, bars?, threshold?}`: the groove of an audio
/// clip's transients or of a pattern's notes, with id 0. Changes nothing: `putGroove` adds it.
pub fn extract(app: &dyn Host, a: &Value) -> R<Groove> {
    let e = app.engine();
    let base: GrooveBase = match arg(a, "base") {
        None => GrooveBase::default(),
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|_| "`base` must be sixteenth, eighth, sixteenthTriplet or eighthTriplet".to_string())?,
    };
    let bars = arg(a, "bars")
        .map(|v| as_index(v).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0).ok_or("`bars` is 1 or more"))
        .transpose()?;
    if arg(a, "patternId").is_some() {
        let p = e.project();
        let ch = arg(a, "ch").map(|v| find_channel(&p, v).map(|c| c.id)).transpose()?;
        return feel::from_pattern(&p, need_u64(a, "patternId")?, ch, base, bars);
    }
    e.extract_groove(need_u64(a, "clipId")?, base, bars, opt_f64(a, "threshold").map(|t| t as f32))
}

fn find_groove(p: &Project, v: &Value) -> Option<Id> {
    let named = |s: &str| p.stin.grooves.iter().find(|g| g.name.eq_ignore_ascii_case(s)).map(|g| g.id);
    match as_index(v) {
        Some(id) => p.stin.grooves.iter().find(|g| g.id == id).map(|g| g.id),
        None => v.as_str().and_then(named),
    }
}

fn percent(a: &Value, k: &str) -> R<Option<f32>> {
    match arg(a, k) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).map(|x| Some((x / 100.0) as f32)).ok_or(format!("`{k}` is a percentage")),
    }
}

/// `grooves {}` lists the pool. One command, one undo step: `extractClip` / `extractPattern`
/// (with `ch`, `base`, `bars`, `threshold`) or `factory` adds a groove (named `name`), `remove`
/// takes one out, `amount` sets the global amount (percent), and `pattern` with `groove` (id,
/// name or "none"; the groove just added when left out) and `timing` / `velocity` / `random`
/// (percent) sets how a pattern uses one.
fn grooves(app: &dyn Host, a: &Value, if_revision: Option<u64>) -> R<Value> {
    let e = app.engine();
    let mut p = e.project();
    let mut ops: Vec<Op> = vec![];
    let mut label = "Groove";
    let mut added: Option<Groove> = if let Some(v) = arg(a, "extractClip") {
        Some(extract(app, &json!({ "clipId": v, "base": arg(a, "base"), "bars": arg(a, "bars"), "threshold": arg(a, "threshold") }))?)
    } else if let Some(v) = arg(a, "extractPattern") {
        Some(extract(app, &json!({ "patternId": v, "ch": arg(a, "ch"), "base": arg(a, "base"), "bars": arg(a, "bars") }))?)
    } else if let Some(v) = arg(a, "factory") {
        let id = v.as_str().unwrap_or_default();
        let f = feel::factory()
            .iter()
            .find(|f| f.id.eq_ignore_ascii_case(id) || f.name.eq_ignore_ascii_case(id))
            .ok_or_else(|| format!("no factory groove `{id}` (see `stinstudio grooves`)"))?;
        Some(Groove { id: 0, name: f.name.clone(), base: f.base, points: f.points.clone() })
    } else {
        None
    };
    if let Some(g) = &mut added {
        g.id = p.alloc_id();
        if let Some(n) = arg(a, "name").and_then(Value::as_str) {
            g.name = n.trim().to_string();
        }
        ops.push(Op::PutGroove { groove: g.clone() });
        label = "Add groove";
    }
    if let Some(v) = arg(a, "remove") {
        ops.push(Op::RemoveGroove { id: find_groove(&p, v).ok_or_else(|| format!("no groove {v} (see `stinstudio grooves`)"))? });
        label = "Remove groove";
    }
    if let Some(amount) = percent(a, "amount")? {
        ops.push(Op::SetGrooveAmount { amount });
        label = "Groove amount";
    }
    if arg(a, "pattern").is_some() {
        let id = need_u64(a, "pattern")?;
        let mut pattern = p.patterns.iter().find(|x| x.id == id).cloned().ok_or_else(|| format!("no pattern with id {id}"))?;
        let old = pattern.feel.groove;
        let to = match arg(a, "groove") {
            Some(v) if v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("none")) => None,
            Some(v) => Some(find_groove(&p, v).ok_or_else(|| format!("no groove {v} (see `stinstudio grooves`)"))?),
            None => Some(
                added.as_ref().map(|g| g.id).or(old.map(|u| u.groove)).ok_or("say which groove: `groove` (an id, a name or \"none\")")?,
            ),
        };
        pattern.feel.groove = match to {
            None => None,
            Some(groove) => {
                let old = old.unwrap_or(GrooveUse { groove, timing: 1.0, velocity: 0.0, random: 0.0 });
                Some(GrooveUse {
                    groove,
                    timing: percent(a, "timing")?.unwrap_or(old.timing),
                    velocity: percent(a, "velocity")?.unwrap_or(old.velocity),
                    random: percent(a, "random")?.unwrap_or(old.random),
                })
            }
        };
        ops.push(Op::PutPattern { pattern });
        label = "Pattern groove";
    }
    let revision = match ops.is_empty() {
        true => None,
        false => Some(e.apply_labeled(&ops, false, if_revision, Some(label)).map_err(|x| x.to_string())?),
    };
    let p = e.project();
    let list: Vec<Value> = p
        .stin
        .grooves
        .iter()
        .map(|g| {
            let used: Vec<Id> = p.patterns.iter().filter(|x| x.feel.groove.is_some_and(|u| u.groove == g.id)).map(|x| x.id).collect();
            json!({ "id": g.id, "name": g.name, "base": g.base, "points": g.points, "patterns": used })
        })
        .collect();
    let mut out = json!({
        "amount": (p.stin.groove_amount * 100.0).round(),
        "grooves": list,
        "factory": feel::factory().iter().map(|f| json!({ "id": f.id, "name": f.name })).collect::<Vec<_>>(),
    });
    if let Some(r) = revision {
        out["revision"] = json!(r);
        out["added"] = json!(added.map(|g| g.id));
    }
    Ok(out)
}
