//! FX chain presets: the effects of a mixer insert, in order, saved by name to the user's library
//! and loaded onto any insert of any project (FL Studio's *Save / Open mixer track state*, REAPER's
//! FX chains). A chain holds the effects only: type, parameters, EQ bands, dry/wet, bypass, Warp
//! maps and hosted plugin (VST3 / LV2) state. Never the insert's volume, pan, name, colour, routing or automation.
//!
//! One JSON file per preset, `<name>.wavechain`, in `%LOCALAPPDATA%\WAVE\FX Chains` (the same
//! root as the library). The file name is the preset's name.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wave_engine::errors::ERR_EXISTS;
use wave_engine::{BandType, DynBand, Engine, EqBand, Fx, FxKind, Op, Placement, MAX_BANDS};

use crate::actions::{arg, need_str, need_u64, Host};

type R<T> = Result<T, String>;

pub const EXT: &str = "wavechain";
const FORMAT: &str = "wave-fx-chain";
const VERSION: u32 = 2;
/// Longest preset name, in characters.
const MAX_NAME: usize = 80;
pub const COMMANDS: &[&str] =
    &["fx_chains", "fx_chain_save", "fx_chain_load", "fx_chain_rename", "fx_chain_delete", "fx_chain_share", "fx_chain_receive"];

/// `%LOCALAPPDATA%\WAVE\FX Chains` (`~/.local/share/WAVE/FX Chains` elsewhere).
pub fn default_dir() -> PathBuf {
    wave_engine::factory::library_dir().parent().map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir).join("FX Chains")
}

#[derive(Serialize, Deserialize)]
struct ChainFile {
    format: String,
    version: u32,
    /// In chain order; ids are 0 (a load gives them fresh ones).
    fx: Vec<Fx>,
}

/// How a chain lands on an insert that already has effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Replace,
    Append,
}

/// A preset name that is also a valid file name on every system: no `<>:"/\|?*` or control
/// characters, no leading or trailing dot or space, not a reserved device name, 1–80 characters.
pub fn check_name(name: &str) -> R<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("give the preset a name".into());
    }
    if n.chars().count() > MAX_NAME {
        return Err(format!("a preset name can have at most {MAX_NAME} characters"));
    }
    if crate::actions::safe_file_stem(n) != n || n.starts_with('.') {
        return Err("a preset name cannot contain < > : \" / \\ | ? * or end with a dot".into());
    }
    Ok(n.to_string())
}

fn path_of(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.{EXT}"))
}

/// The file of preset `name`, matched without regard to case (as Windows and macOS do).
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    let want = name.trim().to_lowercase();
    std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| {
        p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(EXT))
            && p.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == want)
    })
}

fn read(path: &Path) -> R<Vec<Fx>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let head: Value = serde_json::from_str(&text).map_err(|_| "not an FX chain preset (the file is damaged)".to_string())?;
    if head.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err("not an FX chain preset".into());
    }
    if head.get("version").and_then(Value::as_u64).is_none_or(|v| v > u64::from(VERSION)) {
        return Err("this preset was saved by a newer StinStudio".into());
    }
    let file: ChainFile = serde_json::from_value(head).map_err(|e| {
        if e.to_string().contains("unknown variant") {
            "this preset uses an effect this version of StinStudio does not have".to_string()
        } else {
            format!("the preset is damaged: {e}")
        }
    })?;
    Ok(file.fx)
}

// Community share codes are intentionally a much smaller format than native FX chain files.
// Only built-in, self-contained vocal effects and their validated settings travel; a received
// code creates a library entry. It never imports a plugin, project, audio, path or routing.
const SHARE_FORMAT: &str = "stinstudio-preset";
const SHARE_VERSION: u32 = 1;
const MAX_SHARE_BYTES: usize = 64 * 1024;
const MAX_SHARE_EFFECTS: usize = 16;
// Native presets are pretty-printed: allow enough room for the 64 KiB compact equivalent.
const MAX_SHARE_SOURCE_BYTES: u64 = 512 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShareFile {
    format: String,
    version: u32,
    name: String,
    fx: Vec<ShareFx>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShareFx {
    id: u64,
    #[serde(rename = "type")]
    kind: FxKind,
    bypass: bool,
    mix: f64,
    preset: Option<u32>,
    #[serde(deserialize_with = "unique_params")]
    params: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bands: Option<Vec<ShareBand>>,
}

// Duplicate keys are ambiguous to other JSON decoders, even if the later value is valid.
fn unique_params<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, f64>, D::Error> {
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = BTreeMap<String, f64>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an object of unique numeric parameters")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some((k, v)) = a.next_entry::<String, f64>()? {
                if out.insert(k, v).is_some() {
                    return Err(serde::de::Error::custom("duplicate parameter"));
                }
            }
            Ok(out)
        }
    }
    d.deserialize_map(Visitor)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShareBand {
    on: bool,
    #[serde(rename = "type")]
    kind: BandType,
    f: f64,
    g: f64,
    q: f64,
    slope: u8,
    place: Placement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dynamic: Option<ShareDynamic>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShareDynamic {
    range: f64,
    thr: f64,
}

fn share_name(name: &str) -> R<String> {
    let checked = check_name(name)?;
    // Leave room for the extension and a collision suffix on byte-limited filesystems.
    if checked.len() > 220 {
        return Err("preset name is too long in UTF-8".into());
    }
    Ok(checked)
}

fn allowed_share_kind(kind: FxKind) -> bool {
    matches!(
        kind,
        FxKind::Deess
            | FxKind::Lyric
            | FxKind::Fet
            | FxKind::Eq
            | FxKind::Sat
            | FxKind::Limit
            | FxKind::Chorus
            | FxKind::Delay
            | FxKind::Reverb
            | FxKind::Comp
            | FxKind::Tune
            | FxKind::Gate
            | FxKind::Denoise
            | FxKind::Stereo
    )
}

fn in_range(value: f64, min: f64, max: f64) -> bool {
    value.is_finite() && (min..=max).contains(&value)
}

impl ShareFx {
    fn into_native(self) -> R<Fx> {
        if !allowed_share_kind(self.kind) {
            return Err("only built-in vocal and mixing effects can be shared".into());
        }
        if self.id != 0 || self.preset.is_some() || !in_range(self.mix, 0.0, 1.0) {
            return Err("invalid effect id, mix or preset metadata".into());
        }
        let defs = wave_engine::catalog::params(self.kind);
        if self.params.len() > defs.len() {
            return Err("preset contains unknown parameters".into());
        }
        for (id, value) in &self.params {
            let def = defs.iter().find(|d| d.id == id.as_str()).ok_or("preset contains an unknown parameter")?;
            if !in_range(*value, def.min, def.max) || (def.options.is_some() && value.fract() != 0.0) {
                return Err("preset contains a parameter outside its allowed range".into());
            }
        }
        let bands = match (self.kind, self.bands) {
            (FxKind::Eq, Some(b)) if b.len() <= MAX_BANDS => {
                let mut validated = Vec::with_capacity(b.len());
                for x in b {
                    if !in_range(x.f, 10.0, 22000.0)
                        || !in_range(x.g, -30.0, 30.0)
                        || !in_range(x.q, 0.025, 40.0)
                        || !matches!(x.slope, 12 | 24 | 36 | 48)
                    {
                        return Err("EQ band outside its allowed range".into());
                    }
                    let dynamic = match x.dynamic {
                        Some(d) => {
                            if !in_range(d.range, -30.0, 30.0) || !in_range(d.thr, -80.0, 0.0) {
                                return Err("dynamic EQ band outside its allowed range".into());
                            }
                            Some(DynBand { range: d.range, thr: d.thr })
                        }
                        None => None,
                    };
                    validated.push(EqBand { on: x.on, kind: x.kind, f: x.f, g: x.g, q: x.q, slope: x.slope, place: x.place, dynamic });
                }
                Some(validated)
            }
            (FxKind::Eq, _) => return Err("EQ needs a list of at most 24 bands".into()),
            (_, None) => None,
            (_, Some(_)) => return Err("only EQ can contain EQ bands".into()),
        };
        Ok(Fx {
            id: 0,
            kind: self.kind,
            bypass: self.bypass,
            mix: self.mix as f32,
            preset: None,
            params: self.params,
            bands,
            plugin: None,
            maps: None,
            key: None,
            listen: None,
            original: None,
            morph: None,
            curve: None,
            rack: None,
        })
    }
}

fn decode_share(code: &str) -> R<(String, Vec<Fx>)> {
    if code.len() > MAX_SHARE_BYTES {
        return Err("share code exceeds 64 KiB".into());
    }
    let file: ShareFile = serde_json::from_str(code).map_err(|_| "invalid share code or unsupported fields".to_string())?;
    if file.format != SHARE_FORMAT || file.version != SHARE_VERSION {
        return Err("unsupported share code format or version".into());
    }
    let name = share_name(&file.name)?;
    if file.fx.is_empty() || file.fx.len() > MAX_SHARE_EFFECTS {
        return Err("a share code must hold 1 to 16 effects".into());
    }
    let fx = file.fx.into_iter().map(ShareFx::into_native).collect::<R<Vec<_>>>()?;
    Ok((name, fx))
}

/// Generate a share code from a saved library preset, not from the user’s live project.
pub fn share(dir: &Path, name: &str) -> R<Value> {
    let name = share_name(name)?;
    let path = find(dir, &name).ok_or("no saved preset with that name")?;
    // Do not export from a symlink or a gigantic arbitrary local file masquerading as a preset.
    let meta = std::fs::symlink_metadata(&path).map_err(|_| "cannot read the saved preset")?;
    if !meta.is_file() || meta.len() > MAX_SHARE_SOURCE_BYTES {
        return Err("cannot share this preset file".into());
    }
    let mut body = Vec::new();
    std::fs::File::open(&path)
        .map_err(|_| "cannot open the saved preset")?
        .take(MAX_SHARE_SOURCE_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|_| "cannot read the saved preset")?;
    if body.len() as u64 > MAX_SHARE_SOURCE_BYTES {
        return Err("cannot share this preset file".into());
    }
    let mut file: ChainFile = serde_json::from_slice(&body).map_err(|_| "invalid saved preset")?;
    if file.format != FORMAT || !(1..=VERSION).contains(&file.version) || file.fx.is_empty() || file.fx.len() > MAX_SHARE_EFFECTS {
        return Err("shareable presets must have 1 to 16 supported effects".into());
    }
    for fx in &mut file.fx {
        fx.id = 0;
        fx.preset = None; // only explicit settings, never a catalog-index dependency
    }
    // Serializing then validating *the same* share format ensures unsupported state cannot leak.
    // Native Fx omits absent unsafe fields; any present plugin, route, rack, etc. fails deny_unknown_fields.
    let actual_name = path.file_stem().and_then(|s| s.to_str()).ok_or("invalid saved preset name")?;
    let actual_name = share_name(actual_name)?;
    let code = serde_json::to_string(&json!({
        "format": SHARE_FORMAT, "version": SHARE_VERSION, "name": actual_name, "fx": file.fx,
    }))
    .map_err(|_| "cannot encode the preset")?;
    decode_share(&code)?;
    Ok(json!({ "code": code }))
}

/// Import only after validating the *whole* untrusted code. No engine or active project involved.
pub fn receive(dir: &Path, code: &str) -> R<Value> {
    let (base, fx) = decode_share(code)?;
    let count = fx.len();
    let body = serde_json::to_vec(&ChainFile { format: FORMAT.into(), version: 1, fx }).map_err(|_| "cannot encode the preset")?;
    std::fs::create_dir_all(dir).map_err(|_| "cannot create the preset library")?;
    // A temp file and persist_noclobber prevent partial writes and overwriting even if another
    // importer wins the exact filename race; the case-insensitive scan also avoids case-only copies.
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| "cannot create a preset file")?;
    tmp.write_all(&body).map_err(|_| "cannot write the preset")?;
    tmp.as_file().sync_all().map_err(|_| "cannot save the preset")?;
    for n in 1..=1000 {
        let candidate = if n == 1 {
            base.clone()
        } else {
            let suffix = format!(" {n}");
            let trimmed: String = base
                .chars()
                .take(MAX_NAME - suffix.len())
                .scan(0usize, |bytes, c| {
                    *bytes += c.len_utf8();
                    (*bytes <= 220 - suffix.len()).then_some(c)
                })
                .collect();
            format!("{}{}", trimmed.trim_end(), suffix)
        };
        let candidate = share_name(&candidate)?;
        if find(dir, &candidate).is_some() {
            continue;
        }
        match tmp.persist_noclobber(path_of(dir, &candidate)) {
            Ok(_) => return Ok(json!({ "name": candidate, "effects": count })),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => tmp = e.file,
            Err(_) => return Err("cannot save the imported preset".into()),
        }
    }
    Err("too many presets with that name; rename an existing preset first".into())
}

/// What a list row shows about an effect: the plugin's name for a hosted plugin (VST3 or LV2), else the effect's name.
fn fx_label(f: &Fx) -> String {
    match &f.plugin {
        Some(p) if f.kind == FxKind::Plugin => p.name.clone(),
        _ => wave_engine::catalog::type_name(f.kind).to_string(),
    }
}

/// Every preset in `dir`, by name (without regard to case). A file that cannot be read is listed
/// with its `error`, so it can still be renamed or deleted.
pub fn list(dir: &Path) -> Vec<Value> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut out: Vec<(String, Value)> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(EXT)))
        .filter_map(|p| {
            let name = p.file_stem()?.to_string_lossy().into_owned();
            let row = match read(&p) {
                Ok(fx) => json!({
                    "name": name,
                    "effects": fx.iter().map(|f| json!({ "type": f.kind, "name": fx_label(f) })).collect::<Vec<_>>(),
                    "plugins": fx.iter().flat_map(|f| std::iter::once(f).chain(f.inner())).filter(|f| f.kind == FxKind::Plugin).count(),
                }),
                Err(e) => json!({ "name": name, "effects": [], "plugins": 0, "error": e }),
            };
            Some((name.to_lowercase(), row))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|(_, v)| v).collect()
}

/// Saves the effects of `insert` as preset `name`. An existing preset of that name is replaced
/// only with `overwrite` (else the error starts with `EXISTS:`). VST3 states are read from the
/// running plugins first. The file is written next to its final name and renamed into place.
pub fn save(engine: &Engine, dir: &Path, insert: u64, name: &str, overwrite: bool) -> R<Value> {
    let name = check_name(name)?;
    let p = engine.project_with_plugin_states();
    let m = p.insert(insert).ok_or(format!("no insert {insert}"))?;
    if m.fx.is_empty() {
        return Err(format!("{} has no effects to save", if m.name.trim().is_empty() { "the insert" } else { m.name.trim() }));
    }
    let existing = find(dir, &name);
    if existing.is_some() && !overwrite {
        return Err(format!("{ERR_EXISTS} a preset called {name} already exists"));
    }
    // a sidechain names an insert of this project: a saved chain is for any insert of any project
    let fx: Vec<Fx> = m.fx.iter().map(wave_engine::rack::portable).collect();
    // older versions do not know racks: only a preset that holds one says it needs this one
    let version = if fx.iter().any(|f| f.rack.is_some()) { VERSION } else { 1 };
    let body = serde_json::to_vec_pretty(&ChainFile { format: FORMAT.into(), version, fx }).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let tmp = dir.join(format!(".{name}.{EXT}.tmp"));
    std::fs::write(&tmp, body).map_err(|e| format!("cannot write the preset: {e}"))?;
    // overwriting under another spelling of the same name keeps one file, with the new spelling
    if let Some(old) = existing.filter(|old| *old != path_of(dir, &name)) {
        let _ = std::fs::remove_file(old);
    }
    std::fs::rename(&tmp, path_of(dir, &name)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot write the preset: {e}")
    })?;
    Ok(json!({ "name": name, "effects": m.fx.len() }))
}

/// Puts preset `name` on `insert` as one undo step. On an insert with effects, `mode` must say
/// whether the chain replaces them or goes after them. Effects get fresh ids; a VST3 plugin that
/// will not load keeps its slot and state (`failed` names it), like a project opened elsewhere.
pub fn load(engine: &Engine, dir: &Path, insert: u64, name: &str, mode: Option<Mode>, if_revision: Option<u64>) -> R<Value> {
    let path = find(dir, name).ok_or_else(|| format!("no FX chain preset called {}", name.trim()))?;
    let chain = read(&path)?;
    if chain.is_empty() {
        return Err("the preset has no effects".into());
    }
    let p = engine.project();
    let m = p.insert(insert).ok_or(format!("no insert {insert}"))?;
    let mode = match (mode, m.fx.is_empty()) {
        (Some(mode), _) => mode,
        (None, true) => Mode::Append,
        (None, false) => {
            return Err(
                "the insert already has effects: say whether the preset replaces them or goes after them (mode replace or append)".into()
            )
        }
    };
    let mut ops: Vec<Op> = vec![];
    if mode == Mode::Replace {
        ops.extend(m.fx.iter().map(|f| Op::RemoveFx { fx_id: f.id }));
    }
    let mut next = p.next_id;
    let mut chain = chain;
    wave_engine::rack::tidy_fx(&mut chain);
    for f in &mut chain {
        wave_engine::rack::renumber(f, &mut || {
            next += 1;
            next - 1
        });
    }
    let ids: Vec<u64> = chain.iter().map(|f| f.id).collect();
    let all: Vec<u64> = chain.iter().flat_map(|f| std::iter::once(f).chain(f.inner())).map(|f| f.id).collect();
    ops.extend(chain.into_iter().map(|fx| Op::PutFx { insert_id: insert, fx, index: None }));
    let revision = engine.apply(&ops, false, if_revision).map_err(|e| e.to_string())?;
    let errors = engine.state().fx_errors;
    let after = engine.project();
    let failed: Vec<Value> = all
        .iter()
        .filter_map(|id| {
            let err = errors.get(id)?;
            let (_, f) = after.find_fx(*id)?;
            Some(json!({ "fxId": id, "name": fx_label(f), "error": err }))
        })
        .collect();
    Ok(json!({ "revision": revision, "fxIds": ids, "replaced": mode == Mode::Replace, "failed": failed }))
}

/// Renames a preset. Changing only the case of its name is allowed.
pub fn rename(dir: &Path, from: &str, to: &str) -> R<Value> {
    let to = check_name(to)?;
    let src = find(dir, from).ok_or_else(|| format!("no FX chain preset called {}", from.trim()))?;
    if let Some(other) = find(dir, &to) {
        if other != src {
            return Err(format!("{ERR_EXISTS} a preset called {to} already exists"));
        }
    }
    std::fs::rename(&src, path_of(dir, &to)).map_err(|e| format!("cannot rename the preset: {e}"))?;
    Ok(json!({ "name": to }))
}

/// Deletes a preset's file (for good: the UI asks first).
pub fn delete(dir: &Path, name: &str) -> R<Value> {
    let path = find(dir, name).ok_or_else(|| format!("no FX chain preset called {}", name.trim()))?;
    std::fs::remove_file(&path).map_err(|e| format!("cannot delete the preset: {e}"))?;
    Ok(json!({ "deleted": path.file_stem().map(|s| s.to_string_lossy().into_owned()) }))
}

/// `fx_chains` · `fx_chain_save {insert, name, overwrite?}` · `fx_chain_load {insert, name, mode?}`
/// · `fx_chain_rename {name, to}` · `fx_chain_delete {name}` · `fx_chain_share {name}` · `fx_chain_receive {code}`.
pub fn control(app: &dyn Host, cmd: &str, a: &Value, if_revision: Option<u64>) -> Option<R<Value>> {
    if !COMMANDS.contains(&cmd) {
        return None;
    }
    let dir = app.fx_chain_dir();
    let engine: &Arc<Engine> = app.engine();
    Some(match cmd {
        "fx_chains" => Ok(json!({ "dir": dir.display().to_string(), "presets": list(&dir) })),
        "fx_chain_save" => (|| {
            let overwrite = arg(a, "overwrite").and_then(Value::as_bool).unwrap_or(false);
            save(engine, &dir, need_u64(a, "insert")?, need_str(a, "name")?, overwrite)
        })(),
        "fx_chain_load" => (|| {
            let mode = match arg(a, "mode").and_then(Value::as_str) {
                None => None,
                Some("replace") => Some(Mode::Replace),
                Some("append") => Some(Mode::Append),
                Some(o) => return Err(format!("mode must be replace or append, not `{o}`")),
            };
            let name = need_str(a, "name")?;
            // from the command line, plugins only run (and report load errors) when asked to
            let has_plugins = find(&dir, name).and_then(|p| read(&p).ok()).is_some_and(|fx| fx.iter().any(|f| f.kind == FxKind::Plugin));
            if has_plugins {
                app.ensure_live_plugins();
            }
            load(engine, &dir, need_u64(a, "insert")?, name, mode, if_revision)
        })(),
        "fx_chain_rename" => (|| rename(&dir, need_str(a, "name")?, need_str(a, "to")?))(),
        "fx_chain_delete" => (|| delete(&dir, need_str(a, "name")?))(),
        "fx_chain_share" => (|| share(&dir, need_str(a, "name")?))(),
        "fx_chain_receive" => (|| receive(&dir, need_str(a, "code")?))(),
        _ => unreachable!(),
    })
}

#[cfg(test)]
#[path = "fx_chains_tests.rs"]
mod tests;
