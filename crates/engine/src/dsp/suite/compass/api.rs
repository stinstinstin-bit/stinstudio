//! Compass's verbs, for the app and the `stinstudio` CLI (`app/src/compass_actions.rs` only routes
//! here). Reads never change the project; every edit is one batch, one undo step, with a label.
//!
//! * `compass_templates`: the Blueprint templates.
//! * `compass_analyze` `{template?, contrast?, startBar?}`: the song analysis of the current mix
//!   (rendered like Export, cached by the project's content), the sections the markers name, the
//!   template's target curve and the energy notes.
//! * `compass_blueprint` `{template, startBar?, replace?}`: lays a template out as markers.
//! * `compass_dj`: the DJ checks.
//! * `compass_transitions`: the section edges and the moves that fit each.
//! * `compass_place` `{move, bar, bars?, insert?}`: places a move (a Build preset ending on the edge).
//! * `compass_reference` `{path}`: a reference file against the mix.
//! * `compass_reference_layout` `{path, chords?}`: the reference's sections as markers.
//! * `compass_recreate` `{path, tempoKey?}`: layout with chords, optionally its tempo and key, and
//!   a starting chain per part.
//! * `compass_coach` `{level?}`: the tips; `compass_lessons`; `compass_ask` `{q}`.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use serde_json::{json, Value};

use super::sections::Section;
use super::song::{SongAnalysis, SongCache, SongJob};
use super::{blueprint, coach, dj, reference, transitions};
use crate::Engine;

type R<T> = Result<T, String>;

pub const COMMANDS: &[&str] = &[
    "compass_templates",
    "compass_analyze",
    "compass_blueprint",
    "compass_dj",
    "compass_transitions",
    "compass_place",
    "compass_reference",
    "compass_reference_layout",
    "compass_recreate",
    "compass_coach",
    "compass_lessons",
    "compass_ask",
];

/// The verbs that render the mix first (the app makes sure its sampled pianos are loaded).
pub const RENDERS: &[&str] = &["compass_analyze", "compass_dj", "compass_transitions", "compass_reference", "compass_coach"];

/// Longest reference file read (seconds).
pub const REFERENCE_MAX_S: f64 = 20.0 * 60.0;

/// The analyses kept for this run: the project's mixes and references.
pub fn cache() -> &'static Arc<SongCache> {
    static C: OnceLock<Arc<SongCache>> = OnceLock::new();
    C.get_or_init(|| Arc::new(SongCache::default()))
}

type Last = Mutex<Option<(u64, Arc<SongAnalysis>)>>;

fn last_project() -> &'static Last {
    static L: OnceLock<Last> = OnceLock::new();
    L.get_or_init(|| Mutex::new(None))
}

fn arg<'a>(a: &'a Value, k: &str) -> Option<&'a Value> {
    a.get(k).filter(|v| !v.is_null())
}
fn f64_arg(a: &Value, k: &str) -> Option<f64> {
    arg(a, k).and_then(Value::as_f64)
}
fn str_arg<'a>(a: &'a Value, k: &str) -> R<&'a str> {
    arg(a, k).and_then(Value::as_str).ok_or(format!("`{k}` (string) is required"))
}
fn bool_arg(a: &Value, k: &str, def: bool) -> bool {
    arg(a, k).and_then(Value::as_bool).unwrap_or(def)
}

/// Runs a verb; `None` when `cmd` is not one of Compass's.
pub fn control(e: &Engine, cmd: &str, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> Option<R<Value>> {
    if !COMMANDS.contains(&cmd) {
        return None;
    }
    Some(match cmd {
        "compass_templates" => Ok(json!({ "templates": blueprint::TEMPLATES })),
        "compass_analyze" => analyze(e, a),
        "compass_blueprint" => lay(e, a, if_revision, label),
        "compass_dj" => project_analysis(e).map(|an| json!(dj::check(&an, &sections_of(e, &an)))),
        "compass_transitions" => project_analysis(e).map(|an| transitions_json(&sections_of(e, &an))),
        "compass_place" => place(e, a, if_revision, label),
        "compass_reference" => reference_cmp(e, a),
        "compass_reference_layout" => ref_layout(e, a, if_revision, label),
        "compass_recreate" => recreate(e, a, if_revision, label),
        "compass_coach" => coach_json(e, a),
        "compass_lessons" => Ok(json!({ "lessons": coach::LESSONS })),
        "compass_ask" => ask(e, a),
        _ => unreachable!(),
    })
}

/// The project's analysis (rendered and analysed on this thread once per project state).
pub fn project_analysis(e: &Engine) -> R<Arc<SongAnalysis>> {
    let key = super::project_key(&e.project());
    if let Some((k, a)) = last_project().lock().as_ref() {
        if *k == key {
            return Ok(a.clone());
        }
    }
    let cancel = AtomicBool::new(false);
    let job = super::render_job(e, &cancel)?;
    let a = cache().get_or_analyze(&job, &cancel)?;
    *last_project().lock() = Some((key, a.clone()));
    Ok(a)
}

/// The song's sections: its markers', else the detected ones.
fn sections_of(e: &Engine, an: &SongAnalysis) -> Vec<Section> {
    let marked = super::project_sections(&e.project());
    if marked.is_empty() {
        an.sections.iter().map(|s| s.section.clone()).collect()
    } else {
        marked
    }
}

fn template_arg(a: &Value) -> R<Option<&'static blueprint::Template>> {
    match arg(a, "template").and_then(Value::as_str) {
        None => Ok(None),
        Some(id) => blueprint::template(id).map(Some).ok_or(format!("no template `{id}`")),
    }
}

fn analyze(e: &Engine, a: &Value) -> R<Value> {
    let an = project_analysis(e)?;
    let marked = super::project_sections(&e.project());
    let tpl = template_arg(a)?;
    let contrast = f64_arg(a, "contrast").unwrap_or(0.5) as f32;
    let start = f64_arg(a, "startBar").unwrap_or(0.0).max(0.0) as usize;
    let n = an.energy.len();
    let target: Option<Vec<Option<f32>>> = tpl.map(|t| {
        let c = t.target(contrast);
        (0..n).map(|i| (i >= start).then(|| c.get(i - start).copied()).flatten()).collect()
    });
    let sections = if marked.is_empty() { an.sections.iter().map(|s| s.section.clone()).collect() } else { marked.clone() };
    let dense: Option<Vec<f32>> = target.as_ref().filter(|t| t.iter().all(Option::is_some)).map(|t| t.iter().flatten().copied().collect());
    let notes = blueprint::energy_notes(&an.energy, &sections, dense.as_deref());
    let mut v = serde_json::to_value(&*an).map_err(|er| er.to_string())?;
    v["markedSections"] = json!(marked);
    v["notes"] = json!(notes);
    v["target"] = json!(target);
    if let Some(k) = &an.key {
        v["keyName"] = json!(crate::music::key_name(k.root, k.minor));
        v["camelot"] = json!(dj::camelot(k.root, k.minor));
    }
    Ok(v)
}

fn lay(e: &Engine, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let t = blueprint::template(str_arg(a, "template")?).ok_or("no such template")?;
    let start = f64_arg(a, "startBar").unwrap_or(0.0).max(0.0) as u32;
    let ops = super::marker_ops(&e.project(), &t.layout(start), bool_arg(a, "replace", true));
    let name = format!("Lay out {}", t.name);
    let rev = e.apply_labeled(&ops, false, if_revision, Some(label.unwrap_or(&name))).map_err(|er| er.to_string())?;
    Ok(json!({ "revision": rev, "sections": super::project_sections(&e.project()) }))
}

pub fn transitions_json(sections: &[Section]) -> Value {
    let edges: Vec<Value> = transitions::edges(sections)
        .into_iter()
        .map(|edge| {
            let moves = transitions::suggest(&edge);
            json!({ "edge": edge, "moves": moves })
        })
        .collect();
    json!({ "edges": edges })
}

fn place(e: &Engine, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let m = transitions::find(str_arg(a, "move")?).ok_or("no such move")?;
    let bar = f64_arg(a, "bar").ok_or("`bar` (number) is required")?.max(0.0) as u32;
    let bars = f64_arg(a, "bars").unwrap_or(8.0).max(1.0) as u32;
    let insert = f64_arg(a, "insert").unwrap_or(0.0).max(0.0) as u64;
    let ops = transitions::place_ops(&e.project(), m, bar, bars, insert)?;
    let name = format!("{} at bar {}", m.name, bar + 1);
    let rev = e.apply_labeled(&ops, false, if_revision, Some(label.unwrap_or(&name))).map_err(|er| er.to_string())?;
    let fx = ops.iter().find_map(|o| if let crate::ops::Op::PutFx { fx, .. } = o { Some(fx.id) } else { None });
    Ok(json!({ "revision": rev, "fxId": fx }))
}

/// A reference file's analysis (cached by its content).
pub fn reference_analysis(path: &Path) -> R<Arc<SongAnalysis>> {
    let d = wave_audio_file::decode_stereo(path, |sr| Some((sr * REFERENCE_MAX_S) as usize)).map_err(|er| er.to_string())?;
    let sr = d.sample_rate.round().max(8000.0) as u32;
    let job = SongJob { audio: Arc::new(d.data), sample_rate: sr, grid: None, layers: None };
    cache().get_or_analyze(&job, &AtomicBool::new(false))
}

fn reference_cmp(e: &Engine, a: &Value) -> R<Value> {
    let r = reference_analysis(Path::new(str_arg(a, "path")?))?;
    let mine = project_analysis(e)?;
    Ok(json!({ "comparison": reference::compare(&mine, &r), "chains": reference::chains(&r) }))
}

fn ref_layout(e: &Engine, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let r = reference_analysis(Path::new(str_arg(a, "path")?))?;
    let ops = reference::layout_ops(&e.project(), &r, bool_arg(a, "chords", false));
    let rev =
        e.apply_labeled(&ops, false, if_revision, Some(label.unwrap_or("Copy the reference's layout"))).map_err(|er| er.to_string())?;
    Ok(json!({ "revision": rev, "sections": super::project_sections(&e.project()) }))
}

fn recreate(e: &Engine, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let r = reference_analysis(Path::new(str_arg(a, "path")?))?;
    let ops = reference::recreate_ops(&e.project(), &r, bool_arg(a, "tempoKey", false));
    let rev =
        e.apply_labeled(&ops, false, if_revision, Some(label.unwrap_or("Recreate the reference's layout"))).map_err(|er| er.to_string())?;
    Ok(json!({
        "revision": rev,
        "sections": super::project_sections(&e.project()),
        "bpm": r.grid.bpm,
        "keyName": r.key.as_ref().map(|k| crate::music::key_name(k.root, k.minor)),
        "chains": reference::chains(&r),
    }))
}

fn coach_json(e: &Engine, a: &Value) -> R<Value> {
    let an = project_analysis(e)?;
    let secs = sections_of(e, &an);
    let d = dj::check(&an, &secs);
    let notes = blueprint::energy_notes(&an.energy, &secs, None);
    let level = coach::Level::parse(arg(a, "level").and_then(Value::as_str).unwrap_or("normal"));
    Ok(json!({ "tips": coach::tips(&an, &secs, &d, &notes, level) }))
}

fn ask(e: &Engine, a: &Value) -> R<Value> {
    let q = str_arg(a, "q")?;
    // the song's numbers only when an analysis is at hand (never render just to answer)
    let key = super::project_key(&e.project());
    let an = last_project().lock().as_ref().filter(|(k, _)| *k == key).map(|(_, a)| a.clone());
    let d = an.as_ref().map(|an| dj::check(an, &sections_of(e, an)));
    Ok(json!(coach::ask(q, an.as_deref(), d.as_ref())))
}
