//! Dig as the app serves it: one entry point, [`Dig::run`], taking `{ "op": …, … }` and
//! answering JSON, over a [`Host`] that knows the library's files, the analysis cache and the
//! engine. The app implements [`Host`] in a few lines; everything else (rescans, the library
//! and map caches, every mode, auditions) lives here, where it is tested.
//!
//! Ops: `scan`, `search`, `match`, `map`, `near`, `kit`, `swap`, `stack`, `layer`, `check`,
//! `fill`, `hum`, `make`, `makeRequest`, `audition`, `stop`, `options`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};

use super::index::{self, Index};
use super::keys::{self, KeyMode};
use super::map::{self, Among, SoundMap};
use super::search::{self, Aspect, Hit, Library, Query, Track};
use super::{audition, hum, kit, make, pair, Role, Song, Sound};
use crate::engine::Engine;
use crate::sample_info::{SampleInfo, SampleKind};
use crate::sources::Audio;

/// What Dig needs from the app.
pub trait Host: Send + Sync {
    /// Every audio file of the library: the installed kits, the user's folders and the sounds
    /// Dig made ([`Host::made_dir`]).
    fn library_paths(&self) -> Vec<String>;
    /// The current analyses of `paths` (cached and still matching their files).
    fn analyses(&self, paths: &[String]) -> Vec<(String, SampleInfo)>;
    /// Bumped by every finished analysis (the library is rebuilt when it moves).
    fn generation(&self) -> u64;
    /// Queues `paths` for analysis (answers arrive later); returns how many were queued.
    fn request(&self, paths: &[String]) -> usize;
    /// A file moved: its analysis moves with it.
    fn relink(&self, from: &str, to: &str);
    /// The engine, for auditions.
    fn engine(&self) -> Option<&Engine>;
    /// Where Make writes the sounds it makes.
    fn made_dir(&self) -> PathBuf;
    /// Where the library-wide index is kept.
    fn index_file(&self) -> Option<PathBuf>;
}

#[derive(Default)]
struct Inner {
    paths: Option<Vec<String>>,
    /// The library, with the generation and path count it was built at.
    lib: Option<(u64, usize, Arc<Library>)>,
    map: Option<(u64, usize, Arc<SoundMap>)>,
    index: Option<Index>,
}

/// Dig's state in the app: the last listing, the library and map built from it.
#[derive(Default)]
pub struct Dig {
    inner: Mutex<Inner>,
}

fn arg<T: for<'de> Deserialize<'de> + Default>(v: &Value, key: &str) -> Result<T, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(T::default()),
        Some(x) => serde_json::from_value(x.clone()).map_err(|e| format!("`{key}`: {e}")),
    }
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

fn num(v: &Value, key: &str, def: f64) -> f64 {
    v.get(key).and_then(Value::as_f64).filter(|x| x.is_finite()).unwrap_or(def)
}

/// A library path given as a lock or a pick: `{ "lane"/"layer": n, "path": "…" }`.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Lock {
    lane: Option<usize>,
    layer: Option<usize>,
    path: String,
}

/// Reads an audio file or a factory URI (`lib:…`), as the browser's preview does.
pub fn load(path: &str) -> Result<Audio, String> {
    if path.starts_with(crate::factory::SCHEME) {
        Audio::load_path(path, Path::new("."))
    } else {
        Audio::load(Path::new(path))
    }
}

impl Dig {
    pub fn new() -> Dig {
        Dig::default()
    }

    /// The library as of now (rebuilt when analyses arrived or the listing changed).
    pub fn library(&self, host: &dyn Host) -> Arc<Library> {
        let paths = self.paths(host);
        let g = host.generation();
        let mut s = self.inner.lock();
        if let Some((lg, n, lib)) = &s.lib {
            if *lg == g && *n == paths.len() {
                return lib.clone();
            }
        }
        drop(s);
        // built outside the lock: a big library takes a moment
        let sounds: Vec<Sound> = host.analyses(&paths).into_iter().map(|(path, info)| Sound { path, info }).collect();
        let lib = Arc::new(Library::new(sounds));
        s = self.inner.lock();
        s.lib = Some((g, paths.len(), lib.clone()));
        lib
    }

    fn paths(&self, host: &dyn Host) -> Vec<String> {
        if let Some(p) = &self.inner.lock().paths {
            return p.clone();
        }
        let p = host.library_paths();
        self.inner.lock().paths = Some(p.clone());
        p
    }

    /// Rescans the library: lists it again, relinks moved files, queues new and changed ones
    /// for analysis, and saves the index.
    pub fn scan(&self, host: &dyn Host) -> Value {
        let paths = host.library_paths();
        let listing = index::stamps(&paths);
        let file = host.index_file();
        let mut ix = self.inner.lock().index.take().unwrap_or_else(|| file.as_deref().map(Index::load).unwrap_or_default());
        let hash = |p: &str| index::content_hash(Path::new(p)).ok();
        let r = ix.rescan(&listing, &hash);
        for (from, to) in &r.moved {
            host.relink(from, to);
        }
        // the new files' hashes, so a later move is known (16 KiB from each end: cheap)
        for p in &r.analyse {
            if let Some(h) = hash(p) {
                ix.set_hash(p, h);
            }
        }
        let queued = host.request(&paths);
        if let Some(f) = &file {
            let _ = ix.save(f);
        }
        let mut s = self.inner.lock();
        s.index = Some(ix);
        s.paths = Some(paths.clone());
        s.lib = None;
        s.map = None;
        json!({ "files": paths.len(), "analyse": r.analyse.len(), "kept": r.kept, "gone": r.gone.len(), "moved": r.moved.len(), "queued": queued })
    }

    fn map(&self, host: &dyn Host, lib: &Arc<Library>) -> Arc<SoundMap> {
        let g = host.generation();
        if let Some((mg, n, m)) = &self.inner.lock().map {
            if *mg == g && *n == lib.len() {
                return m.clone();
            }
        }
        let m = Arc::new(map::build(lib, None));
        self.inner.lock().map = Some((g, lib.len(), m.clone()));
        m
    }

    /// Runs one op (see the module docs).
    pub fn run(&self, host: &dyn Host, args: &Value) -> Result<Value, String> {
        let op = args.get("op").and_then(Value::as_str).ok_or("`op` is missing")?;
        let song: Song = arg(args, "song")?;
        let song = {
            let mut s = Song::default();
            s.set_key(song.key);
            s.set_bpm(song.bpm);
            s.set_energy(song.energy);
            s.set_bands(&song.bands);
            s
        };
        match op {
            "scan" => Ok(self.scan(host)),
            "options" => Ok(json!({
                "kitStyles": kit::styles(),
                "stackGenres": pair::GENRES.iter().map(|g| g.name).collect::<Vec<_>>(),
                "roles": Role::ALL.iter().map(|r| json!({ "id": r, "word": r.word() })).collect::<Vec<_>>(),
            })),
            "search" | "match" => {
                let lib = self.library(host);
                let q: Query = arg(args, "query")?;
                let hits = if op == "match" {
                    let track: Option<Track> = args
                        .get("track")
                        .filter(|t| !t.is_null())
                        .map(|t| serde_json::from_value(t.clone()))
                        .transpose()
                        .map_err(|e| e.to_string())?;
                    search::rank(&lib, &q, &song, track.as_ref())
                } else {
                    lib.search(&q, &song)
                };
                Ok(json!({ "total": lib.len(), "hits": hits.iter().map(|h| hit_json(&lib, h)).collect::<Vec<_>>() }))
            }
            "map" => {
                let lib = self.library(host);
                let m = self.map(host, &lib);
                let m = if args.get("drums").and_then(Value::as_bool).unwrap_or(false) { Arc::new(map::drum_view(&m)) } else { m };
                Ok(json!({
                    "zones": m.zones,
                    "points": m.points.iter().map(|p| json!({ "path": lib.sounds[p.index].path, "x": p.x, "y": p.y, "role": p.role })).collect::<Vec<_>>(),
                }))
            }
            "near" => {
                let lib = self.library(host);
                let path = opt_str(args, "path").ok_or("`path` is missing")?;
                let i = lib.find(&path).ok_or("that sound is not analysed yet")?;
                let aspect: Aspect = arg(args, "aspect")?;
                let among: Among = arg(args, "among")?;
                let n = num(args, "n", 30.0) as usize;
                let near = map::near(&lib, i, n, &aspect, among);
                Ok(json!(near.iter().map(|(j, d)| sound_json(&lib, *j, json!({ "dist": d }))).collect::<Vec<_>>()))
            }
            "kit" => {
                let lib = self.library(host);
                let locks: Vec<Lock> = arg(args, "locks")?;
                let locks: Vec<(usize, usize)> = locks.iter().filter_map(|l| Some((l.lane?, lib.find(&l.path)?))).collect();
                let style = opt_str(args, "style");
                let k = kit::roll(&lib, style.as_deref(), num(args, "size", 8.0) as usize, num(args, "seed", 0.0) as u64, &locks);
                Ok(json!({
                    "style": k.style, "seed": k.seed,
                    "slots": k.slots.iter().map(|s| json!({
                        "lane": s.lane, "name": s.name, "role": s.role, "locked": s.locked,
                        "sound": s.pick.map(|i| sound_json(&lib, i, json!({}))),
                    })).collect::<Vec<_>>(),
                }))
            }
            "swap" => {
                let lib = self.library(host);
                let path = opt_str(args, "path").ok_or("`path` is missing")?;
                let i = lib.find(&path).ok_or("that sound is not analysed yet")?;
                let j = kit::swap(&lib, i, num(args, "step", 1.0) as i32).ok_or("nothing similar to swap to")?;
                Ok(sound_json(&lib, j, json!({})))
            }
            "stack" => {
                let lib = self.library(host);
                let locks: Vec<Lock> = arg(args, "locks")?;
                let locks: Vec<(usize, usize)> = locks.iter().filter_map(|l| Some((l.layer?, lib.find(&l.path)?))).collect();
                let st = pair::stack(
                    &lib,
                    &opt_str(args, "genre").unwrap_or_default(),
                    num(args, "layers", 4.0) as usize,
                    num(args, "seed", 0.0) as u64,
                    &locks,
                    &song,
                );
                Ok(json!({
                    "genre": st.genre, "bpm": st.bpm, "key": st.key.map(keys::label),
                    "layers": st.layers.iter().zip(&st.roles).map(|(l, r)| json!({ "role": r, "sound": l.map(|i| sound_json(&lib, i, json!({}))) })).collect::<Vec<_>>(),
                }))
            }
            "layer" => {
                let lib = self.library(host);
                let path = opt_str(args, "path").ok_or("`path` is missing")?;
                let i = lib.find(&path).ok_or("that sound is not analysed yet")?;
                let p = pair::layer(&lib, i, num(args, "n", 12.0) as usize);
                Ok(json!(p.iter().map(|x| sound_json(&lib, x.index, json!({ "score": x.score, "adds": x.adds }))).collect::<Vec<_>>()))
            }
            "check" => {
                let (a, b) = (opt_str(args, "a").ok_or("`a` is missing")?, opt_str(args, "b").ok_or("`b` is missing")?);
                let (a, b) = (load(&a)?, load(&b)?);
                let mono_b = crate::sources::mono_of(&b);
                // the partner at the main sound's rate, for the comparison
                let mono_b = if b.sr == a.sr { mono_b } else { resample(&mono_b, b.sr, a.sr) };
                Ok(json!(pair::check(&crate::sources::mono_of(&a), &mono_b, a.sr)))
            }
            "fill" => {
                let lib = self.library(host);
                let roles: Vec<Role> = arg(args, "roles")?;
                let f = pair::fill(&lib, &song, &roles, num(args, "n", 20.0) as usize);
                Ok(json!(f.iter().map(|(i, s)| sound_json(&lib, *i, json!({ "score": s }))).collect::<Vec<_>>()))
            }
            "hum" => {
                let path = opt_str(args, "path").ok_or("`path` (the recording) is missing")?;
                let a = load(&path)?;
                let heard = hum::listen(&crate::sources::mono_of(&a), a.sr, song.bpm);
                let lib = self.library(host);
                let n = num(args, "n", 12.0) as usize;
                let melody = hum::match_contour(&lib, &heard.contour, n);
                let rhythm = hum::match_rhythm(&lib, &heard.rhythm, &[], n);
                let kit = hum::beatbox_kit(&lib, &heard);
                Ok(json!({
                    "heard": heard,
                    "pulseNotes": hum::pulse_notes(&heard),
                    "melody": melody.iter().map(|(i, d)| sound_json(&lib, *i, json!({ "dist": d }))).collect::<Vec<_>>(),
                    "rhythm": rhythm.iter().map(|(i, d)| sound_json(&lib, *i, json!({ "score": d }))).collect::<Vec<_>>(),
                    "kit": kit.iter().map(|(r, i)| json!({ "role": r, "sound": i.map(|i| sound_json(&lib, i, json!({}))) })).collect::<Vec<_>>(),
                }))
            }
            "makeRequest" => {
                let role: Option<Role> = arg(args, "role")?;
                Ok(json!(make::request(&opt_str(args, "text").unwrap_or_default(), role, &song)))
            }
            "make" => {
                let role: Option<Role> = arg(args, "role")?;
                let role = role.ok_or("`role` is missing")?;
                let sr = host
                    .engine()
                    .map_or(48_000, |e| e.shared().sample_rate.load(std::sync::atomic::Ordering::Relaxed))
                    .clamp(44_100, 192_000);
                let m = make::render(role, opt_str(args, "style").as_deref(), &song, num(args, "seed", 0.0) as u32, sr)?;
                let path = make::write(&host.made_dir(), &m)?;
                let p = path.display().to_string();
                {
                    let mut s = self.inner.lock();
                    if let Some(list) = s.paths.as_mut() {
                        list.push(p.clone());
                    }
                }
                host.request(std::slice::from_ref(&p));
                Ok(json!({ "path": p, "name": m.name }))
            }
            "audition" => {
                let lib = self.library(host);
                let path = opt_str(args, "path").ok_or("`path` is missing")?;
                let fit_key = args.get("fitKey").and_then(Value::as_bool).unwrap_or(true);
                let tempo = args.get("tempo").and_then(Value::as_bool).unwrap_or(true);
                let sound = lib.find(&path).map(|i| lib.sounds[i].clone());
                let audio = load(&path)?;
                let plan = match &sound {
                    Some(s) => audition::plan(s, &song, fit_key, tempo),
                    None => audition::Plan { stretch: 1.0, semis: 0.0, gain: 0.8, beats: None },
                };
                let ready = audition::render(&audio, &plan)?;
                if let Some(e) = host.engine() {
                    let playing = e.shared().playing.load(std::sync::atomic::Ordering::Relaxed);
                    match plan.beats {
                        Some(b) => {
                            e.preview_loop_at_gain(ready, b, audition::anchor(playing), plan.gain.min(4.0)).map_err(|e| e.to_string())?
                        }
                        None => e.preview_audio(ready, 0.0, plan.gain.min(4.0)).map_err(|e| e.to_string())?,
                    }
                }
                Ok(json!(plan))
            }
            "stop" => {
                if let Some(e) = host.engine() {
                    e.preview_stop();
                }
                Ok(Value::Null)
            }
            _ => Err(format!("Dig has no op `{op}`")),
        }
    }
}

/// Linear resampling (only to compare a pair's lows, never heard).
fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || x.is_empty() {
        return x.to_vec();
    }
    let r = f64::from(from) / f64::from(to);
    let n = (x.len() as f64 / r) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 * r;
            let k = t as usize;
            let f = (t - k as f64) as f32;
            let a = x[k.min(x.len() - 1)];
            let b = x[(k + 1).min(x.len() - 1)];
            a + (b - a) * f
        })
        .collect()
}

/// A sound as the UI lists it.
fn sound_json(lib: &Library, i: usize, extra: Value) -> Value {
    let s = &lib.sounds[i];
    let f = s.facts();
    let mut v = json!({
        "path": s.path,
        "name": s.stem(),
        "kind": s.info.kind,
        "dur": s.info.dur,
        "role": s.role(),
        "badge": search::badge(s),
        "tags": search::tags(s),
        "key": s.key().map(keys::code_text),
        "bpm": s.info.tempo.filter(|_| s.info.kind == SampleKind::Loop).map(|t| t.bpm),
        "bright": f.map(|f| f.bright),
        "attack": f.map(|f| f.attack),
        "pitch": f.and_then(|f| f.pitch),
    });
    if let (Value::Object(o), Value::Object(e)) = (&mut v, extra) {
        o.extend(e);
    }
    v
}

fn hit_json(lib: &Library, h: &Hit) -> Value {
    sound_json(lib, h.index, json!({ "score": h.score, "shift": h.shift, "ratio": h.ratio, "fit": h.fit, "why": h.why }))
}

/// The FITS KEY mode from the UI's word.
pub fn key_mode(word: &str) -> KeyMode {
    match word {
        "same" => KeyMode::Same,
        "friendly" => KeyMode::Friendly,
        "any" => KeyMode::Any,
        _ => KeyMode::Off,
    }
}
