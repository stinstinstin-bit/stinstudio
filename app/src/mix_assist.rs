//! Mix assistant actions (`wave_engine::masking`), shared by the GUI and the `stinstudio` CLI:
//!
//! * `mix_assistant` — `{on?}`: read or switch the live detector (the app's setting).
//! * `masking` — what collides. In the app: what the detector heard while playing. On a project
//!   file (no stream), or with `scan: true`: an offline pass over `from`..`to` beats (default:
//!   the song or the loop), which also reports `spots`: single sounds that are muddy or harsh by
//!   themselves (`{insert, insertName, lo, hi, excessDb}`).
//! * `unmask` — `{masker, protect, lo, hi, keyDb}` (a collision as `masking` reports it): adds
//!   the fix at the end of `masker`'s chain: an EQ with one dynamic band, keyed from `protect`
//!   through the standard sidechain (`Fx::key`, the same route a ducking Compressor takes). Only
//!   on request; one undo step.
//! * `mask_ignore` — `{a, b}`: stop reporting the pair (stored in the project, undoable).
//! * `auto_mix` — one offline listen, default `mode: "preserve"` proposes gentle keyed EQ
//!   for persistent measured clashes without touching faders, static EQ or master. `preview: true`
//!   returns revision-bound ops without edits. `mode: "house"` explicitly requests the previous
//!   house balance/low-cut treatment; the GUI can then opt in to its Master assistant.

use std::sync::atomic::AtomicBool;

use serde_json::{json, Value};
use wave_engine::masking::{fix_fx, Collision};
use wave_engine::{Engine, Op};

use crate::actions::{arg, need_u64, opt_f64, Host};

type R<T> = Result<T, String>;

pub const COMMANDS: &[&str] = &["mix_assistant", "masking", "unmask", "mask_ignore", "auto_mix"];

pub fn control(app: &dyn Host, cmd: &str, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> Option<R<Value>> {
    if !COMMANDS.contains(&cmd) {
        return None;
    }
    let e = app.engine();
    Some(match cmd {
        "mix_assistant" => {
            if let Some(on) = arg(a, "on") {
                match on.as_bool() {
                    Some(on) => e.set_mix_assistant(on),
                    None => return Some(Err("`on` must be true or false".into())),
                }
            }
            Ok(json!({ "on": e.mix_assistant() }))
        }
        "masking" => masking(app, a),
        "unmask" => collision(a).and_then(|c| unmask(e, &c, if_revision, label)),
        "mask_ignore" => (|| {
            let (x, y) = (need_u64(a, "a")?, need_u64(a, "b")?);
            ignore(e, x, y, if_revision, label)
        })(),
        "auto_mix" => auto_mix(e, a, if_revision, label),
        _ => unreachable!(),
    })
}

/// Listen once, return a revision-bound proposal or apply it as one undo step. The old
/// house balance is explicit; default preserves the producer's balance and master.
pub fn auto_mix(e: &Engine, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let mode = arg(a, "mode").and_then(Value::as_str).unwrap_or("preserve");
    if !matches!(mode, "preserve" | "house") {
        return Err("Unknown mix goal; use preserve or house".into());
    }
    let preview = arg(a, "preview").and_then(Value::as_bool).unwrap_or(false);
    let snapshot = e.state();
    let rev = snapshot.revision;
    if if_revision.is_some_and(|r| r != rev) {
        return Err("REVISION_CONFLICT: project changed".into());
    }
    let p = snapshot.project;
    let (from, to) = Engine::export_range(&p, false);
    if to <= from {
        return Err("The song is empty: there is nothing to mix yet".into());
    }
    let (found, levels) = e.mix_scan(from, to, &AtomicBool::new(false)).map_err(|er| er.to_string())?;
    if e.revision() != rev {
        return Err("REVISION_CONFLICT: project changed while listening".into());
    }
    let (ops, mut report) = if mode == "house" {
        wave_engine::automix::auto_mix_ops(&p, &found, &levels)
    } else {
        wave_engine::automix::preserve_mix_ops(&p, &found, &levels)
    };
    if preview {
        report["ops"] = json!(ops);
        report["baseRevision"] = json!(rev);
        report["projectAt"] = json!(snapshot.replaced_at);
        report["revision"] = json!(null);
    } else if ops.is_empty() {
        report["revision"] = json!(null);
    } else {
        report["revision"] = json!(e.apply_labeled(&ops, false, Some(rev), label).map_err(|er| er.to_string())?);
    }
    Ok(report)
}

fn masking(app: &dyn Host, a: &Value) -> R<Value> {
    let e = app.engine();
    let scan = arg(a, "scan").and_then(Value::as_bool).unwrap_or(!app.live());
    let names = |c: &Collision| {
        let p = e.project();
        let name = |id| p.insert(id).map(|m| m.name.clone()).unwrap_or_default();
        json!({
            "masker": c.masker, "maskerName": name(c.masker), "protect": c.protect, "protectName": name(c.protect),
            "lo": c.lo, "hi": c.hi, "center": c.center, "overlap": c.overlap, "keyDb": c.key_db,
        })
    };
    if !scan {
        if !e.mix_assistant() {
            return Ok(json!({ "on": false, "collisions": [] }));
        }
        let found = e.collisions();
        return Ok(json!({ "on": true, "live": true, "collisions": found.iter().map(names).collect::<Vec<_>>() }));
    }
    let p = e.project();
    let (from, to) = match (opt_f64(a, "from"), opt_f64(a, "to")) {
        (Some(f), Some(t)) => (f, t),
        (None, None) => Engine::export_range(&p, p.loop_range.is_some()),
        _ => return Err("give both `from` and `to` (beats), or neither".into()),
    };
    let heard = e.listen_scan(from, to, &AtomicBool::new(false)).map_err(|er| er.to_string())?;
    let spots: Vec<Value> = heard
        .spots()
        .iter()
        .map(|s| {
            let name = p.insert(s.insert).map(|m| m.name.clone()).unwrap_or_default();
            json!({ "insert": s.insert, "insertName": name, "lo": s.lo, "hi": s.hi, "excessDb": s.excess_db })
        })
        .collect();
    Ok(
        json!({ "live": false, "from": from, "to": to, "spots": spots, "collisions": heard.collisions().iter().map(names).collect::<Vec<_>>() }),
    )
}

fn collision(a: &Value) -> R<Collision> {
    let f = |k: &str| opt_f64(a, k).map(|x| x as f32).ok_or(format!("`{k}` (number) is required"));
    let c = Collision {
        masker: need_u64(a, "masker")?,
        protect: need_u64(a, "protect")?,
        lo: f("lo")?,
        hi: f("hi")?,
        center: opt_f64(a, "center").map(|x| x as f32).unwrap_or(0.0),
        overlap: opt_f64(a, "overlap").map(|x| x as f32).unwrap_or(0.0),
        key_db: f("keyDb")?,
    };
    if !(c.lo > 0.0 && c.hi > c.lo && c.hi <= 24000.0) {
        return Err("`lo` and `hi` must be frequencies with lo < hi".into());
    }
    if !(-120.0..=24.0).contains(&c.key_db) {
        return Err("`keyDb` must be a level in dBFS".into());
    }
    Ok(c)
}

/// Adds the fix to the masker's chain; returns the new effect's id.
pub fn unmask(e: &Engine, c: &Collision, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let p = e.project();
    for id in [c.masker, c.protect] {
        if id == 0 || p.insert(id).is_none() {
            return Err(format!("insert {id} is not a mixer insert"));
        }
    }
    let masker = p.insert(c.masker).unwrap();
    let protect = p.insert(c.protect).unwrap();
    if wave_engine::masking::keyed_from(masker, c.protect) || wave_engine::masking::keyed_from(protect, c.masker) {
        return Err("This pair already has a ducking sidechain; adjust the existing effect instead".into());
    }
    let fx = fix_fx(p.next_id, c);
    let id = fx.id;
    // the key is validated like any sidechain (`ops::validate_key`: no loop through the sends)
    let rev =
        e.apply_labeled(&[Op::PutFx { insert_id: c.masker, fx, index: None }], false, if_revision, label).map_err(|er| er.to_string())?;
    Ok(json!({ "fxId": id, "insert": c.masker, "revision": rev }))
}

pub fn ignore(e: &Engine, a: u64, b: u64, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let mut pairs = e.project().mask_ignore.clone();
    pairs.push([a, b]);
    let rev = e.apply_labeled(&[Op::SetMaskIgnore { pairs }], false, if_revision, label).map_err(|er| er.to_string())?;
    Ok(json!({ "revision": rev }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collision_needs_a_frequency_range_and_a_key_level() {
        let ok = json!({"masker": 6, "protect": 7, "lo": 44.5, "hi": 56.1, "keyDb": -12.7});
        assert_eq!(collision(&ok).unwrap().masker, 6);
        assert!(collision(&json!({"masker": 6, "protect": 7, "lo": 60, "hi": 50, "keyDb": -12})).is_err());
        assert!(collision(&json!({"masker": 6, "protect": 7, "lo": 40, "hi": 50})).is_err());
    }

    #[test]
    fn unmask_adds_one_keyed_eq_in_one_undo_step() {
        let e = Engine::new(wave_engine::demo::obsidian_project(), std::sync::Arc::new(wave_engine::NoPlugins));
        let p = e.project();
        let (kick, b808) =
            (p.inserts.iter().find(|m| m.name == "Kick").unwrap().id, p.inserts.iter().find(|m| m.name == "808").unwrap().id);
        let n = p.insert(b808).unwrap().fx.len();
        let c = Collision { masker: b808, protect: kick, lo: 44.5, hi: 56.1, center: 50.0, overlap: 0.6, key_db: -12.7 };
        let r = unmask(&e, &c, None, Some("Make room for Kick")).unwrap();
        let p = e.project();
        let m = p.insert(b808).unwrap();
        assert_eq!(m.fx.len(), n + 1);
        let fx = m.fx.last().unwrap();
        assert_eq!(fx.id, r["fxId"].as_u64().unwrap());
        assert_eq!(fx.key, Some(kick));
        assert!(wave_engine::masking::keyed_from(m, kick));
        assert!(unmask(&e, &c, None, None).is_err());
        assert!(unmask(&e, &Collision { masker: kick, protect: b808, ..c.clone() }, None, None).is_err());
        assert_eq!(e.project().insert(b808).unwrap().fx.len(), n + 1);
        assert!(e.undo());
        assert_eq!(e.project().insert(b808).unwrap().fx.len(), n);
        assert!(unmask(&e, &Collision { masker: 0, ..c }, None, None).is_err());
        // a key that would close a loop is refused like any sidechain: the kick takes the 808
        let mut k = e.project().insert(b808).cloned().unwrap();
        k.sends = vec![wave_engine::model::InsertSend { to: kick, gain: 1.0 }];
        e.apply(&[Op::PutInsert { insert: k }], false, None).unwrap();
        assert!(unmask(&e, &c, None, None).is_err());
    }
}
