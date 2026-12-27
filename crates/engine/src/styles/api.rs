//! Styles' verbs, for the app and the `stinstudio` CLI (`app/src/styles_actions.rs` only routes here
//! and names the folders). Reads never change the project; every edit is one batch, one undo
//! step, with a label.
//!
//! * `styles`: the browser (Start here, then your Styles).
//! * `style_get` `{name | style}`: one Style whole (a library file, a factory Style, or an FX
//!   chain preset as a one-part Style with `chain`).
//! * `style_roles`: the song's channels and inserts with their guessed roles (the Save dialog).
//! * `style_save` `{name, roles?, layers?, own?, notes?, tags?, overwrite?}`: Save Style from the
//!   song. `style_save_json` `{style, overwrite?}`: saves a drafted Style.
//! * `style_rename` `{name, to}`, `style_delete` `{name}`.
//! * `style_export` `{name | style, path}`: a `.stinstyle` with the audio that may travel.
//!   `style_import` `{path, overwrite?}`.
//! * `style_mapping` `{name | style}`: Restyle's proposed role mapping.
//! * `style_restyle` `{name | style, map?, strength?, song?, addMissing?, preview?}`: Restyle.
//! * `style_apply_part` `{name | style, part, chan}`: one part onto a channel.
//! * `style_new_song` `{name | style}`: New song in Style (opens as a new unnamed song).
//! * `style_macro` `{index, value, transient?}`: a Style macro of the song.
//! * `style_blend` `{a, b, amount?, sides?, roll?, locked?, seed?}`: Blend two Styles.
//! * `style_from_reference` `{path}`: a draft Style from a reference track (Recreate).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::apply::{self, ApplyOptions, Mapping, Report};
use super::blend::{self, Side};
use super::capture::{self, SaveOptions};
use super::{factory, file, reference, SoundFinder, Style};
use crate::model::{Id, Project};
use crate::ops::Op;
use crate::Engine;

type R<T> = Result<T, String>;

pub const COMMANDS: &[&str] = &[
    "styles",
    "style_get",
    "style_roles",
    "style_save",
    "style_save_json",
    "style_rename",
    "style_delete",
    "style_export",
    "style_import",
    "style_mapping",
    "style_restyle",
    "style_apply_part",
    "style_new_song",
    "style_macro",
    "style_blend",
    "style_from_reference",
];

/// The verbs that render the mix first (the app makes sure its sampled pianos are loaded).
pub const RENDERS: &[&str] = &[];

/// Where Styles and FX chain presets live.
pub struct Dirs {
    pub styles: PathBuf,
    pub chains: PathBuf,
}

fn arg<'a>(a: &'a Value, k: &str) -> Option<&'a Value> {
    a.get(k).filter(|v| !v.is_null())
}
fn str_arg<'a>(a: &'a Value, k: &str) -> R<&'a str> {
    arg(a, k).and_then(Value::as_str).ok_or(format!("`{k}` (string) is required"))
}
fn bool_arg(a: &Value, k: &str, def: bool) -> bool {
    arg(a, k).and_then(Value::as_bool).unwrap_or(def)
}
fn f64_arg(a: &Value, k: &str) -> Option<f64> {
    arg(a, k).and_then(Value::as_f64)
}

/// The Style a request names: `style` (a whole Style object, e.g. a draft), else `name` (prefix
/// `name`'s key with `key`), looked up in the library, then the factory Styles, then the FX chain
/// presets.
pub fn load(dirs: &Dirs, a: &Value, key: &str) -> R<Style> {
    let obj_key = if key == "name" { "style" } else { key };
    if let Some(v) = arg(a, obj_key).filter(|v| v.is_object()) {
        let s: Style = serde_json::from_value(v.clone()).map_err(|e| format!("the Style is damaged: {e}"))?;
        s.check()?;
        return Ok(s);
    }
    let name = arg(a, key).and_then(Value::as_str).ok_or(format!("`{key}` (a Style's name) is required"))?;
    find_named(dirs, name)
}

/// A Style by name: yours first, then Start here, then an FX chain preset.
pub fn find_named(dirs: &Dirs, name: &str) -> R<Style> {
    if let Some(p) = file::find(&dirs.styles, name) {
        return file::read(&p);
    }
    if let Some(s) = factory::find(name) {
        return Ok(s);
    }
    let want = name.trim().to_lowercase();
    let chain = std::fs::read_dir(&dirs.chains).ok().and_then(|rd| {
        rd.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(file::WAVECHAIN_EXT))
                && p.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == want)
        })
    });
    if let Some(p) = chain {
        let text = std::fs::read_to_string(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
        let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        return file::from_wavechain(&stem, &text);
    }
    Err(format!("no Style called {}", name.trim()))
}

fn mapping_arg(a: &Value) -> R<Option<Vec<Mapping>>> {
    match arg(a, "map") {
        None => Ok(None),
        Some(v) => serde_json::from_value(v.clone()).map(Some).map_err(|e| format!("`map` is a list of {{part, chan?, insert?}}: {e}")),
    }
}

/// Runs ops that may need bundled sounds added first, as one undo step labelled `label`.
fn apply_sounds(
    e: &Engine,
    style: &Style,
    finder: &dyn SoundFinder,
    if_revision: Option<u64>,
    label: &str,
    build: impl FnOnce(&Project, &[Option<Id>]) -> R<(Vec<Op>, Report)>,
) -> R<(u64, Report)> {
    let p = e.project();
    let at = apply::locate_sounds(&p, style, finder);
    let lib = apply::library_files(&at);
    if lib.is_empty() {
        let ids = apply::sound_ids(&at, &HashMap::new());
        let (ops, rep) = build(&p, &ids)?;
        if ops.is_empty() {
            return Ok((e.revision(), rep));
        }
        let rev = e.apply_labeled(&ops, false, if_revision, Some(label)).map_err(|er| er.to_string())?;
        return Ok((rev, rep));
    }
    let files: Vec<&str> = lib.iter().map(String::as_str).collect();
    let mut rep = None;
    let rev = e
        .apply_with_library_labeled(&files, if_revision, Some(label), |p, ids| {
            let ids = apply::sound_ids(&at, ids);
            let (ops, r) = build(p, &ids)?;
            rep = Some(r);
            Ok(ops)
        })
        .map_err(|er| er.to_string())?;
    Ok((rev, rep.unwrap_or_default()))
}

/// Runs a verb; `None` when `cmd` is not one of Styles'.
pub fn control(
    e: &Engine,
    dirs: &Dirs,
    finder: &dyn SoundFinder,
    cmd: &str,
    a: &Value,
    if_revision: Option<u64>,
    label: Option<&str>,
) -> Option<R<Value>> {
    if !COMMANDS.contains(&cmd) {
        return None;
    }
    Some(match cmd {
        "styles" => Ok(json!({
            "dir": dirs.styles.display().to_string(),
            "startHere": factory::all().iter().map(|s| file::Row::of(s, true)).collect::<Vec<_>>(),
            "styles": file::list(&dirs.styles),
        })),
        "style_get" => load(dirs, a, "name").map(|s| json!({ "style": s })),
        "style_roles" => Ok(json!({ "roles": capture::guess_roles(&e.project()) })),
        "style_save" => save(e, dirs, finder, a),
        "style_save_json" => (|| {
            let s = load(dirs, a, "name")?;
            let path = file::save(&dirs.styles, &s, bool_arg(a, "overwrite", false))?;
            Ok(json!({ "name": s.name, "path": path.display().to_string() }))
        })(),
        "style_rename" => file::rename(&dirs.styles, str_arg(a, "name").unwrap_or_default(), str_arg(a, "to").unwrap_or_default())
            .map(|n| json!({ "name": n })),
        "style_delete" => str_arg(a, "name").and_then(|n| file::delete(&dirs.styles, n)).map(|n| json!({ "deleted": n })),
        "style_export" => (|| {
            let s = load(dirs, a, "name")?;
            let left = file::export(&s, Path::new(str_arg(a, "path")?))?;
            Ok(json!({ "leftOut": left }))
        })(),
        "style_import" => (|| {
            let s = file::import(&dirs.styles, Path::new(str_arg(a, "path")?), bool_arg(a, "overwrite", false))?;
            let at = apply::locate_sounds(&e.project(), &s, finder);
            let missing: Vec<String> =
                s.sounds.iter().zip(&at).filter(|(_, x)| **x == apply::SoundAt::Missing).map(|(snd, _)| snd.name.clone()).collect();
            Ok(json!({ "name": s.name, "missing": missing }))
        })(),
        "style_mapping" => load(dirs, a, "name").map(|s| {
            let p = e.project();
            json!({ "map": apply::propose_mapping(&p, &s), "parts": s.parts.iter().map(|x| json!({"key": x.key, "role": x.role, "name": x.name})).collect::<Vec<_>>(), "roles": capture::guess_roles(&p) })
        }),
        "style_restyle" => restyle(e, dirs, finder, a, if_revision, label),
        "style_apply_part" => (|| {
            let s = load(dirs, a, "name")?;
            let part = str_arg(a, "part")?.to_string();
            let chan = f64_arg(a, "chan").ok_or("`chan` (number) is required")? as Id;
            let name = format!("Apply Style part: {} {part}", s.name);
            let (rev, rep) = apply_sounds(e, &s, finder, if_revision, label.unwrap_or(&name), |p, ids| {
                apply::part_onto_channel(p, &s, &part, chan, ids)
            })?;
            Ok(json!({ "revision": rev, "report": rep }))
        })(),
        "style_new_song" => new_song(e, dirs, finder, a, label),
        "style_macro" => (|| {
            let index = f64_arg(a, "index").ok_or("`index` (number) is required")? as usize;
            let value = f64_arg(a, "value").ok_or("`value` (0..1) is required")? as f32;
            let ops = apply::macro_ops(&e.project(), index, value)?;
            let transient = bool_arg(a, "transient", false);
            let name = e.project().stin.style.as_ref().and_then(|l| l.macros.get(index)).map(|m| format!("Style macro {}", m.name));
            let rev = e.apply_labeled(&ops, transient, if_revision, label.or(name.as_deref())).map_err(|er| er.to_string())?;
            Ok(json!({ "revision": rev }))
        })(),
        "style_blend" => blend_verb(dirs, a),
        "style_from_reference" => (|| {
            let r = crate::dsp::suite::compass::api::reference_analysis(Path::new(str_arg(a, "path")?))?;
            Ok(json!({ "style": reference::draft(&r) }))
        })(),
        _ => unreachable!(),
    })
}

fn save(e: &Engine, dirs: &Dirs, finder: &dyn SoundFinder, a: &Value) -> R<Value> {
    let o: SaveOptions = serde_json::from_value(a.clone()).map_err(|er| format!("bad Save Style options: {er}"))?;
    let p = e.project_with_plugin_states();
    let s = capture::capture(&p, &o, finder)?;
    let path = file::save(&dirs.styles, &s, bool_arg(a, "overwrite", false))?;
    Ok(json!({ "name": s.name, "path": path.display().to_string(), "parts": s.parts.len(), "macros": s.macros.len() }))
}

fn restyle(e: &Engine, dirs: &Dirs, finder: &dyn SoundFinder, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let s = load(dirs, a, "name")?;
    let p = e.project();
    let map = mapping_arg(a)?.unwrap_or_else(|| apply::propose_mapping(&p, &s));
    let o = ApplyOptions {
        strength: f64_arg(a, "strength").unwrap_or(1.0).clamp(0.0, 1.0) as f32,
        song: bool_arg(a, "song", false),
        add_missing: bool_arg(a, "addMissing", false),
    };
    let target = apply::restyle_target(&p, &s, &map, o.strength);
    if bool_arg(a, "preview", false) {
        let at = apply::locate_sounds(&p, &target, finder);
        let ids = apply::sound_ids(&at, &HashMap::new());
        let (w, rep) = apply::restyle_project(&p, &target, &map, &o, &ids)?;
        let ops = apply::diff_ops(&p, &w);
        return Ok(json!({ "changes": ops.len(), "report": rep, "map": map }));
    }
    let name = format!("Restyle: {}", s.name);
    let (rev, rep) = apply_sounds(e, &target, finder, if_revision, label.unwrap_or(&name), |p, ids| {
        let (w, rep) = apply::restyle_project(p, &target, &map, &o, ids)?;
        Ok((apply::diff_ops(p, &w), rep))
    })?;
    Ok(json!({ "revision": rev, "report": rep, "map": map }))
}

fn new_song(e: &Engine, dirs: &Dirs, finder: &dyn SoundFinder, a: &Value, label: Option<&str>) -> R<Value> {
    let s = load(dirs, a, "name")?;
    let (p, rep) = apply::new_song(&s, finder)?;
    // a fresh, unnamed song first (like New from template), then the Style as one undo step
    let tmp = tempfile::Builder::new().suffix(".stinstudio").tempfile().map_err(|er| er.to_string())?;
    let probe = Engine::new(apply::blank_song(), std::sync::Arc::new(crate::NoPlugins));
    probe.save_copy(tmp.path()).map_err(|er| er.to_string())?;
    e.open_draft(tmp.path(), e.revision()).map_err(|er| er.to_string())?;
    let name = format!("New song in Style: {}", s.name);
    let rev = e.set_project(p, None, Some(label.unwrap_or(&name))).map_err(|er| er.to_string())?;
    Ok(json!({ "revision": rev, "report": rep }))
}

fn blend_verb(dirs: &Dirs, a: &Value) -> R<Value> {
    let sa = load(dirs, a, "a")?;
    let sb = load(dirs, a, "b")?;
    let t = f64_arg(a, "amount").unwrap_or(0.5).clamp(0.0, 1.0) as f32;
    let mut sides: BTreeMap<String, Side> = match arg(a, "sides") {
        Some(v) => serde_json::from_value(v.clone()).map_err(|er| format!("`sides` maps slot ids to \"A\" or \"B\": {er}"))?,
        None => BTreeMap::new(),
    };
    if bool_arg(a, "roll", false) {
        let locked: BTreeSet<String> = match arg(a, "locked") {
            Some(v) => serde_json::from_value(v.clone()).map_err(|er| format!("`locked` is a list of slot ids: {er}"))?,
            None => BTreeSet::new(),
        };
        let seed = f64_arg(a, "seed").unwrap_or(0.0) as u64;
        let now = blend::slots(&sa, &sb, t, &sides);
        sides = blend::roll(&now, &locked, seed);
    }
    let out = blend::blend(&sa, &sb, t, &sides);
    Ok(json!({ "style": out, "slots": blend::slots(&sa, &sb, t, &sides) }))
}
