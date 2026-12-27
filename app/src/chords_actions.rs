//! Chords of an audio clip ("Detect tempo and key" → Chords): what ChordMini hears
//! (`crates/chords`), decoded on the project's beats by the engine, and "Send to piano roll":
//! a new pattern of block chords on a channel, placed on the Playlist under the clip's chords,
//! one undo step. The same functions answer the app, the session socket and
//! `stinstudio --project FILE chords`.
//!
//! The model is not shipped: it is downloaded on first use (17 MB, MIT, SHA-256 checked) and
//! loaded into the engine the first time chords are asked for.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wave_engine::chord_loops::ChordLoop;
use wave_engine::chords::{voice, ChordAnalysis, ChordSegment, Detail};
use wave_engine::errors::ERR_NO_CHORD_MODEL;
use wave_engine::{AuditionMix, AuditionSpan, Channel, ChannelSrc, Clip, ClipKind, Engine, EngineError, Note, Op, Pattern, Project};

use crate::actions::{arg, as_index, need_u64, opt_f64, Host, R};
use crate::models;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChordModelStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub bytes: u64,
    pub installed: bool,
    pub license_note: &'static str,
    pub license_url: &'static str,
    pub path: String,
}

pub fn status() -> ChordModelStatus {
    let path = wave_chords::model_path();
    ChordModelStatus {
        id: wave_chords::MODEL_ID,
        name: wave_chords::MODEL_NAME,
        bytes: wave_chords::MODEL_BYTES,
        installed: path.is_file(),
        license_note: wave_chords::LICENSE_NOTE,
        license_url: wave_chords::LICENSE_URL,
        path: path.display().to_string(),
    }
}

pub fn download() -> models::Download {
    models::Download {
        url: wave_chords::MODEL_URL,
        sha256: wave_chords::MODEL_SHA256,
        bytes: wave_chords::MODEL_BYTES,
        dst: wave_chords::model_path(),
    }
}

/// Loads the installed model into the engine unless one is loaded. Without the model file:
/// [`ERR_NO_CHORD_MODEL`] (the dialog offers the download on it).
pub fn ensure_model(engine: &Engine) -> R<()> {
    if engine.chord_backend().is_some() {
        return Ok(());
    }
    let path = wave_chords::model_path();
    if !path.is_file() {
        return Err(format!(
            "{ERR_NO_CHORD_MODEL} chord detection needs its model ({} MB), which is not installed",
            wave_chords::MODEL_BYTES / 1_000_000
        ));
    }
    let m = wave_chords::ChordMini::load(&path)?;
    engine.set_chord_model(Some(Arc::new(m)));
    Ok(())
}

pub fn control(app: &dyn Host, cmd: &str, a: &Value, if_revision: Option<u64>) -> Option<R<Value>> {
    Some(match cmd {
        "chords_model" => Ok(json!(status())),
        // ~17 MB, checked inside `fetch`; session requests run on their own thread
        "chords_model_install" => models::fetch(&download(), None, |_, _| {}).map(|_| json!(status())),
        "chords_analyze" => (|| {
            analyze(app.engine(), need_u64(a, "clipId")?, detail_arg(a)?, structure_arg(a)?, &|_, _| true).map(|analysis| json!(analysis))
        })(),
        "chords_insert" => insert_chords(app.engine(), a).map(|c| json!(c)),
        "chords_to_pattern" => to_pattern(app, a, if_revision),
        "chords_audition" => audition(app, a),
        _ => return None,
    })
}

/// `chords_insert`: the Chords effect's timeline — the chords of everything its insert plays,
/// read from the pattern notes and (with the model installed) the audio clips. `fxId` names
/// the effect (its own Chords setting is the detail unless `detail` is given), or `insertId`
/// any insert. A missing model is no error: the reply says `needsModel`.
pub fn insert_chords(e: &Engine, a: &Value) -> R<wave_engine::chord_coach::InsertChords> {
    let p = e.project();
    let (insert_id, own_detail) = match (opt_u64(a, "fxId"), opt_u64(a, "insertId")) {
        (Some(fx), _) => {
            let (m, f) = p.find_fx(fx).ok_or_else(|| format!("no effect {fx}"))?;
            if f.kind != wave_engine::FxKind::Chords && f.kind != wave_engine::FxKind::Keystone {
                return Err(format!("effect {fx} is not a Chords effect"));
            }
            let simple = f.params.get("detail").copied().unwrap_or(0.0) >= 0.5;
            (m.id, if simple { Detail::Simple } else { Detail::Full })
        }
        (None, Some(id)) => (id, Detail::Full),
        (None, None) => return Err("missing `fxId` (a Chords effect) or `insertId`".into()),
    };
    let detail = if arg(a, "detail").is_some_and(|v| !v.is_null()) { detail_arg(a)? } else { own_detail };
    // the model is optional here: pattern chords work without it, so a model file that will
    // not load (partial, corrupt) leaves the audio unread (`needsModel`) instead of failing
    // the pattern chords too
    if wave_chords::model_path().is_file() {
        if let Err(err) = ensure_model(e) {
            eprintln!("chords: cannot load the chord model: {err}");
        }
    }
    e.insert_chords(insert_id, detail).map_err(|x| x.to_string())
}

fn opt_u64(a: &Value, k: &str) -> Option<u64> {
    arg(a, k).and_then(Value::as_u64)
}

/// `detail`: "full" (default) or "simple".
pub fn detail_arg(a: &Value) -> R<Detail> {
    match arg(a, "detail").and_then(Value::as_str) {
        None | Some("full") => Ok(Detail::Full),
        Some("simple") => Ok(Detail::Simple),
        Some(x) => Err(format!("`detail`: full or simple, not `{x}`")),
    }
}

/// The chords of audio clip `clip_id` (the model is loaded first if needed).
pub fn analyze(
    e: &Engine,
    clip_id: u64,
    detail: Detail,
    structure: bool,
    progress: &wave_engine::structure::Progress<'_>,
) -> R<wave_engine::chords::ChordAnalysis> {
    let job = structure.then(|| crate::structure_actions::begin(Some(clip_id))).transpose()?;
    let progress = |stage: &'static str, fraction| {
        job.as_ref().is_none_or(|job| !job.cancelled.load(std::sync::atomic::Ordering::Relaxed)) && progress(stage, fraction)
    };
    if structure {
        wave_engine::structure::report(&progress, "chords", 0.0)?;
        crate::structure_actions::ensure_model(e)?;
    }
    ensure_model(e)?;
    e.chord_analysis_with_structure(clip_id, detail, structure, &progress).map_err(|x| x.to_string())
}

pub fn structure_arg(a: &Value) -> R<bool> {
    match arg(a, "structure") {
        None | Some(Value::Null) => Ok(false),
        Some(value) => value.as_bool().ok_or_else(|| "structure must be true or false".into()),
    }
}

/// Velocity of the written chords: firm, below full so accents can still be added.
const VELOCITY: f32 = 0.8;

/// Block chords for `segs` (project beats) in a pattern that starts at beat `start`: the
/// root in the bass, close voicings above that move as little as possible (see [`voice`]).
pub fn chord_notes(segs: &[ChordSegment], start: f64, ch: u64) -> Vec<Note> {
    let mut notes = vec![];
    let mut prev: Option<Vec<u8>> = None;
    for s in segs {
        let keys = voice(s.root, s.quality, prev.as_deref());
        let step = ((s.start - start) * 4.0) as f32;
        let len = ((s.end - s.start) * 4.0) as f32;
        for &k in &keys {
            notes.push(Note {
                ch,
                step,
                len,
                p: Some(k),
                v: VELOCITY,
                trig: Some(false),
                pan: 0.0,
                fine: 0.0,
                slide: false,
                muted: false,
                lyric: None,
                mch: 0,
            });
        }
        prev = Some(keys[1..].to_vec());
    }
    notes
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuditionArgs {
    clip_id: u64,
    #[serde(rename = "loop")]
    loop_index: Option<u64>,
    chord: Option<usize>,
    token: Option<u64>,
    replace: Option<bool>,
    from: Option<f64>,
    to: Option<f64>,
    detail: Option<Detail>,
    structure: Option<bool>,
    channel: Option<u64>,
    mix: AuditionMix,
    once: Option<bool>,
}

fn audition(app: &dyn Host, a: &Value) -> R<Value> {
    let a: AuditionArgs = serde_json::from_value(a.clone()).map_err(|e| e.to_string())?;
    audition_on(app.engine(), a, |id| app.audition_keys(id).map_err(EngineError::Msg))
}

fn audition_on(
    e: &Engine,
    a: AuditionArgs,
    load_keys: impl FnOnce(&str) -> Result<Arc<wave_engine::keys::KeysBank>, EngineError>,
) -> R<Value> {
    let request = e.begin_chord_audition(a.token, a.replace.unwrap_or(false)).map_err(|e| e.to_string())?;
    let detail = a.detail.unwrap_or_default();
    let structure = a.structure.unwrap_or(false);
    let an = analyze(e, a.clip_id, detail, structure, &|_, _| true)?;
    if let Some(channel) = a.channel {
        e.check_chord_audition_channel(channel).map_err(|e| e.to_string())?;
    }
    let (from, to, segments) = audition_range(&an, &a)?;
    let span = AuditionSpan { clip: a.clip_id, channel: a.channel, from, to, detail, structure, notes: chord_notes(&segments, from, 0) };
    let (id, secs) = e.audition_chords(request, span, a.mix, a.once.unwrap_or(a.chord.is_some()), load_keys).map_err(|e| e.to_string())?;
    Ok(json!({ "id": id, "from": from, "to": to, "beats": to - from, "secs": secs }))
}

fn analysis_loop(an: &ChordAnalysis, index: u64) -> R<&ChordLoop> {
    usize::try_from(index)
        .ok()
        .and_then(|i| an.loops.get(i))
        .ok_or_else(|| format!("the clip has {} chord loops, there is no loop {index}", an.loops.len()))
}

fn loop_chords(l: &ChordLoop) -> Vec<ChordSegment> {
    l.chords.iter().map(|s| ChordSegment { start: s.start + l.start, end: s.end + l.start, ..s.clone() }).collect()
}

fn clipped_chords(an: &ChordAnalysis, from: f64, to: f64) -> Vec<ChordSegment> {
    an.segments
        .iter()
        .filter(|s| s.end > from + 1e-6 && s.start < to - 1e-6)
        .map(|s| ChordSegment { start: s.start.max(from), end: s.end.min(to), ..s.clone() })
        .collect()
}

fn audition_range(an: &ChordAnalysis, a: &AuditionArgs) -> R<(f64, f64, Vec<ChordSegment>)> {
    let (from, to, segments) = if let Some(index) = a.loop_index {
        let l = analysis_loop(an, index)?;
        if let Some(chord) = a.chord {
            let s = l.chords.get(chord).ok_or_else(|| format!("there is no chord {chord} in loop {index}"))?;
            let (start, end) = (l.start + s.start, l.start + s.end);
            (start, end, vec![ChordSegment { start, end, ..s.clone() }])
        } else {
            (l.start, l.start + l.len, loop_chords(l))
        }
    } else {
        if a.chord.is_some() {
            return Err("`chord` requires a loop index".into());
        }
        let from = a.from.unwrap_or(an.start).clamp(an.start, an.end);
        let to = a.to.unwrap_or(an.end).clamp(from, an.end);
        (from, to, clipped_chords(an, from, to))
    };
    if to <= from {
        return Err("the chord audition span is empty".into());
    }
    if segments.is_empty() {
        return Err("no chords were detected in that part of the clip".into());
    }
    Ok((from, to, segments))
}

/// `chords_to_pattern {clipId, from?, to?, loop?, detail?, channel?}`: the clip's chords between
/// project beats `from..to` (default: the whole clip) as a new pattern of block chords on
/// `channel` (default: a new StinStudio Keys piano), its clip on the Playlist from the bar the
/// first chord is in, on the first free track below the audio. With `loop` (an index into the
/// analysis' `loops`): that progression as a pattern of its own length, its clip repeating it
/// under every full repetition of the stretch it starts. One undo step.
pub fn to_pattern(app: &dyn Host, a: &Value, if_revision: Option<u64>) -> R<Value> {
    let e = app.engine();
    let clip_id = need_u64(a, "clipId")?;
    let detail = detail_arg(a)?;
    let an = analyze(e, clip_id, detail, structure_arg(a)?, &|_, _| true)?;
    let (segs, start, end, clip_len) = match arg(a, "loop") {
        None | Some(Value::Null) => {
            let from = opt_f64(a, "from").unwrap_or(an.start).clamp(an.start, an.end);
            let to = opt_f64(a, "to").unwrap_or(an.end).clamp(from, an.end);
            let segs = clipped_chords(&an, from, to);
            if segs.is_empty() {
                return Err("no chords were detected in that part of the clip".into());
            }
            // the pattern starts on the bar of the first chord, so it lines up with the grid
            let start = e.project().sig_map().beat_at_bar(e.project().sig_map().bar_at(segs[0].start));
            let end = segs.last().map(|s| s.end).unwrap_or(start);
            (segs, start, end, None)
        }
        Some(v) => {
            let i = as_index(v).ok_or("`loop`: an index into the analysis' loops")?;
            let l = analysis_loop(&an, i)?;
            let segs = loop_chords(l);
            let span_end = l.spans.iter().find(|s| s[0] <= l.start + 1e-6 && l.start < s[1]).map_or(l.start + l.len, |s| s[1]);
            let reps = ((span_end - l.start) / l.len + 1e-6).floor().max(1.0);
            // a loop read on detected downbeats (Sections) is a hair off the grid, like 16.02
            // beats: its pattern repeats on the nearest sixteenth, not a whole bar later
            let len = ((l.len * 4.0).round() / 4.0).max(0.25);
            (segs, l.start, l.start + len, Some(reps * len))
        }
    };
    let channel = match arg(a, "channel") {
        None | Some(Value::Null) => None,
        Some(v) => Some(as_index(v).ok_or("`channel`: a channel id")?),
    };
    let src_name = {
        let p = e.project();
        let clip = p.clips.iter().find(|c| c.id == clip_id).ok_or("no such clip")?;
        p.sources.iter().find(|s| s.id == clip.source).map(|s| s.name.clone()).unwrap_or_default()
    };
    let name = if src_name.is_empty() { "Chords".to_string() } else { format!("Chords – {src_name}") };
    let notes = |ch: u64| chord_notes(&segs, start, ch);
    let mut made = put_pattern_under_clip(
        e,
        &PatternPlan { clip_id, channel, name: &name, color: "#eba9cf", start, end, clip_len, label: "Send chords to piano roll" },
        if_revision,
        notes,
    )?;
    made["chords"] = json!(segs.len());
    Ok(made)
}

/// Where a converted part goes: a new pattern (on `channel`, else a new StinStudio Keys piano)
/// from beat `start` (a bar line) to at least `end`, its Playlist clip on the first free track
/// below the audio clip.
pub struct PatternPlan<'a> {
    pub clip_id: u64,
    pub channel: Option<u64>,
    pub name: &'a str,
    pub color: &'a str,
    pub start: f64,
    pub end: f64,
    /// The Playlist clip's length when it repeats the pattern (default: the pattern's).
    pub clip_len: Option<f64>,
    pub label: &'a str,
}

/// Makes the pattern of `plan` with the notes `notes(channel id)`, in one undo step labelled
/// `plan.label`. Returns `{patternId, channelId, newChannel, clipId, track, start, revision}`.
pub fn put_pattern_under_clip(e: &Engine, plan: &PatternPlan, if_revision: Option<u64>, notes: impl Fn(u64) -> Vec<Note>) -> R<Value> {
    let mut made = Value::Null;
    let rev = e
        .apply_with_library_labeled(&[], if_revision, Some(plan.label), |p: &Project, _| {
            let clip = p.clips.iter().find(|c| c.id == plan.clip_id).ok_or("the clip is gone")?.clone();
            let mut next = p.next_id;
            let mut id = || {
                next += 1;
                next - 1
            };
            let mut ops = vec![];
            let ch = match plan.channel {
                Some(c) => {
                    p.channel(c).ok_or(format!("no channel {c}"))?;
                    c
                }
                None => {
                    let c = id();
                    let name =
                        wave_engine::keys::instrument(wave_engine::keys::DEFAULT_INSTRUMENT).map(|i| i.name).unwrap_or("Grand Piano");
                    let mut chan = Channel::new(c, name, plan.color, ChannelSrc::Keys { keys: Default::default() });
                    chan.root = 60;
                    ops.push(Op::PutChannel { channel: chan, index: None });
                    c
                }
            };
            let start = plan.start;
            // whole bars of the signature where the pattern lands
            let mut bar = p.sig_map().bar_beats_at(start);
            // a loop over bars of mixed lengths (a 4/4 bar then a 3/4 one) is not whole bars of its
            // first: the pattern takes the loop as its bar, so its clip repeats it exactly
            if plan.clip_len.is_some() {
                let exact = plan.end - start;
                let whole = ((exact / bar).round() * bar - exact).abs() < 1e-6;
                if !whole {
                    if let Some(b) = wave_engine::model::legal_bar(exact) {
                        bar = b;
                    }
                }
            }
            let len = (((plan.end - start) / bar - 1e-6).ceil().max(1.0) * bar).max(bar);
            let pattern_id = id();
            let name = fresh_name(p, plan.name);
            ops.push(Op::PutPattern {
                pattern: Pattern {
                    id: pattern_id,
                    name,
                    color: plan.color.into(),
                    len,
                    min_len: bar,
                    bar,
                    notes: notes(ch),
                    swing: 0.0,
                    channel_loops: std::collections::BTreeMap::new(),
                    channel_rates: std::collections::BTreeMap::new(),
                    channel_loop_modes: std::collections::BTreeMap::new(),
                    cc: Vec::new(),
                    feel: Default::default(),
                },
            });
            let ntracks = p.tracks.len() as u32;
            let clip_len = plan.clip_len.map_or(len, |l| l.max(len));
            let free = |t: u32| !p.clips.iter().any(|c| c.track == t && c.start < start + clip_len && c.start + c.len > start);
            let track = (clip.track + 1..ntracks)
                .chain(0..=clip.track.min(ntracks.saturating_sub(1)))
                .find(|t| free(*t))
                .unwrap_or(ntracks.saturating_sub(1));
            let pclip = id();
            if ntracks > 0 {
                ops.push(Op::PutClips {
                    clips: vec![Clip {
                        warp: Vec::new(),
                        polarity: false,
                        swap_stereo: false,
                        id: pclip,
                        track,
                        start,
                        len: clip_len,
                        offset: 0.0,
                        kind: ClipKind::Pat,
                        source: pattern_id,
                        muted: false,
                        gain: 0.0,
                        fade_in: 0.0,
                        fade_out: 0.0,
                        pan: 0.0,
                        norm: false,
                        rev: false,
                        tune: None,
                        stretch: 1.0,
                        resample: false,
                        stretch_mode: Default::default(),
                        stretch_amount: wave_engine::model::STRETCH_AMOUNT,
                        follow_tempo: false,
                        pitch: 0.0,
                        insert: None,
                        root: wave_engine::CLIP_ROOT,
                        group: None,
                    }],
                });
            }
            made = json!({
                "patternId": pattern_id,
                "channelId": ch,
                "newChannel": plan.channel.is_none(),
                "clipId": if ntracks > 0 { json!(pclip) } else { Value::Null },
                "track": track,
                "start": start,
            });
            Ok(ops)
        })
        .map_err(|x| x.to_string())?;
    made["revision"] = json!(rev);
    Ok(made)
}

fn fresh_name(p: &Project, base: &str) -> String {
    let taken = |n: &str| p.patterns.iter().any(|x| x.name == n);
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|k| format!("{base} {k}")).find(|n| !taken(n)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wave_engine::chords::Quality;

    fn seg(start: f64, end: f64, root: u8, quality: Quality) -> ChordSegment {
        ChordSegment { start, end, root, quality, name: String::new(), confidence: 1.0 }
    }

    fn args(overrides: Value) -> AuditionArgs {
        let mut a = json!({ "clipId": 3, "mix": "both" });
        a.as_object_mut().unwrap().extend(overrides.as_object().unwrap().clone());
        serde_json::from_value(a).unwrap()
    }

    #[test]
    fn audition_uses_first_full_loop_and_consensus_or_clipped_segments() {
        let an = ChordAnalysis {
            clip_id: 3,
            start: 4.0,
            end: 24.0,
            detail: Detail::Full,
            transpose: 0,
            flats: false,
            segments: vec![seg(4.0, 8.0, 2, Quality::Min), seg(8.0, 12.0, 5, Quality::Maj)],
            loops: vec![ChordLoop {
                start: 8.0,
                len: 4.0,
                bars: 1,
                chords: vec![seg(0.0, 1.5, 7, Quality::Maj), seg(1.5, 4.0, 9, Quality::Min)],
                spans: vec![[8.0, 20.0]],
                repeats: 3,
                agreement: 0.9,
                name: None,
            }],
            structure: None,
            model: "test".into(),
        };
        let (from, to, notes) = audition_range(&an, &args(json!({ "loop": 0, "from": 4.5, "to": 6.0 }))).unwrap();
        assert_eq!((from, to), (8.0, 12.0));
        assert_eq!(notes, vec![seg(8.0, 9.5, 7, Quality::Maj), seg(9.5, 12.0, 9, Quality::Min)]);
        let (from, to, notes) = audition_range(&an, &args(json!({ "loop": 0, "chord": 1 }))).unwrap();
        assert_eq!((from, to), (9.5, 12.0));
        assert_eq!(notes, vec![seg(9.5, 12.0, 9, Quality::Min)]);
        assert!(audition_range(&an, &args(json!({ "chord": 0 }))).unwrap_err().contains("requires a loop"));
        assert!(audition_range(&an, &args(json!({ "loop": 0, "chord": 2 }))).unwrap_err().contains("no chord 2"));
        let (from, to, notes) = audition_range(&an, &args(json!({ "loop": null, "from": 7.5, "to": 9.5 }))).unwrap();
        assert_eq!((from, to), (7.5, 9.5));
        assert_eq!(notes, vec![seg(7.5, 8.0, 2, Quality::Min), seg(8.0, 9.5, 5, Quality::Maj)]);
        assert!(audition_range(&an, &args(json!({ "loop": 4 }))).unwrap_err().contains("no loop 4"));
        assert!(audition_range(&an, &args(json!({ "from": 9.0, "to": 8.0 }))).unwrap_err().contains("empty"));
        assert!(audition_range(&an, &args(json!({ "from": 16.0, "to": 18.0 }))).unwrap_err().contains("no chords"));
    }

    #[test]
    fn audition_propagates_analysis_model_errors() {
        let e = Engine::new(Project::empty(), Arc::new(wave_engine::NoPlugins));
        let unavailable = |_: &str| panic!("model errors precede instrument loading");
        if !wave_chords::model_path().is_file() {
            let err = audition_on(&e, args(json!({})), unavailable).unwrap_err();
            assert!(err.starts_with(ERR_NO_CHORD_MODEL), "{err}");
        }
        if !wave_structure::model_path().is_file() {
            let err = audition_on(&e, args(json!({ "structure": true })), unavailable).unwrap_err();
            assert!(err.starts_with(wave_engine::errors::ERR_NO_STRUCTURE_MODEL), "{err}");
        }
    }

    struct FourBars;

    impl wave_engine::chords::ChordModel for FourBars {
        fn name(&self) -> &'static str {
            "four-bar fixture"
        }

        fn analyze(&self, mono: &[f32], sr: u32) -> R<wave_engine::chords::ChordFrames> {
            use wave_engine::chords::{class, ChordFrames, CLASSES};
            let rate = 50.0;
            let frames = (mono.len() as f64 / f64::from(sr) * rate).ceil() as usize;
            let probs = (0..frames)
                .map(|i| {
                    let bar = (i as f64 / rate / 2.4) as usize;
                    let (root, quality) = [(0, Quality::Maj), (9, Quality::Min), (5, Quality::Maj), (7, Quality::Maj)][bar % 4];
                    let mut prob = [0.0; CLASSES];
                    prob[class(root, quality)] = 1.0;
                    prob
                })
                .collect();
            Ok(ChordFrames { rate, probs })
        }
    }

    #[test]
    fn audition_plays_the_cached_analysis_on_a_temporary_default_piano() {
        use std::time::Instant;
        use wave_engine::keys::{bank_from, instrument, KeysBank, DEFAULT_INSTRUMENT};
        use wave_engine::sources::{write_wav, Audio};
        const RATE: u32 = 48_000;
        let tone = |hz: f32, frames| {
            (0..frames).flat_map(|i| [0.1 * (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin(); 2]).collect::<Vec<_>>()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("progression.wav");
        write_wav(&path, &tone(991.0, RATE * 96 / 5), RATE).unwrap();
        let mut project = Project::empty();
        project.bpm = 100.0;
        let e = Engine::new(project, Arc::new(wave_engine::NoPlugins));
        let (_, clips, errors) = e.import_audio(&[path], Some((0, 0.0))).unwrap();
        assert!(errors.is_empty());
        e.set_chord_model(Some(Arc::new(FourBars)));
        let an = analyze(&e, clips[0], Detail::Full, false, &|_, _| true).unwrap();
        assert_eq!((an.loops[0].start, an.loops[0].len), (0.0, 16.0));

        // The release piano recordings are external to Git. Use them for an opt-in timing run.
        let make_bank = || -> R<KeysBank> {
            if let Some(dir) = std::env::var_os("SYNKOPA_AUDITION_BENCH_KEYS") {
                let info = instrument(DEFAULT_INSTRUMENT).unwrap();
                return KeysBank::load_instrument(info, std::path::Path::new(&dir));
            }
            bank_from(
                "<region> sample=c.wav lokey=0 hikey=127 pitch_keycenter=60",
                vec![("c.wav", Audio::from_stereo(tone(261.63, RATE * 3), RATE, 2))],
            )
        };
        let began = Instant::now();
        let bank = Arc::new(make_bank().unwrap());
        eprintln!("default piano bank prepared during analysis in {:?}", began.elapsed());
        let load = |id: &str| {
            assert_eq!(id, DEFAULT_INSTRUMENT);
            Ok(bank.clone())
        };
        let mut rt = e.create_rt(RATE as f32, 512);
        let project = e.project();
        let revision = e.revision();
        let began = Instant::now();
        let result = audition_on(&e, args(json!({ "clipId": clips[0], "loop": 0, "mix": "chords" })), load).unwrap();
        let (mut l, mut r) = ([0.0; 512], [0.0; 512]);
        let submitted = began.elapsed();
        rt.process(&mut l, &mut r, None);
        eprintln!(
            "4 bars at 100 BPM, analysis cached, piano loaded, first action {submitted:?}, first offline callback by {:?}",
            began.elapsed()
        );
        let audition_id = e.shared().chord_preview().0;
        assert_ne!(audition_id, 0);
        assert_eq!(result, json!({ "id": audition_id, "from": 0.0, "to": 16.0, "beats": 16.0, "secs": 9.6 }));
        assert!(l.iter().any(|sample| sample.abs() > 0.001), "temporary piano produced no audio");
        let began = Instant::now();
        audition_on(&e, args(json!({ "clipId": clips[0], "loop": 0, "mix": "both" })), load).unwrap();
        eprintln!("4 bars at 100 BPM, cached analysis and parts, mix action {:?}", began.elapsed());
        assert_eq!(e.project(), project);
        assert_eq!(e.revision(), revision);
    }

    #[test]
    fn notes_sit_on_the_chords_steps_with_the_root_below() {
        let segs = [seg(5.0, 7.0, 9, Quality::Min), seg(7.0, 9.0, 5, Quality::Maj7)];
        let n = chord_notes(&segs, 4.0, 3);
        assert_eq!(n.len(), 3 + 1 + 4 + 1);
        assert!(n.iter().all(|x| x.ch == 3 && x.trig == Some(false)));
        // Am from step 4 for 8 steps, its lowest note an A
        let am: Vec<&Note> = n.iter().filter(|x| x.step == 4.0).collect();
        assert_eq!(am.len(), 4);
        assert!(am.iter().all(|x| x.len == 8.0));
        assert_eq!(am.iter().map(|x| x.p.unwrap()).min().unwrap() % 12, 9);
        let f: Vec<u8> = n.iter().filter(|x| x.step == 12.0).map(|x| x.p.unwrap()).collect();
        assert_eq!(f.iter().min().unwrap() % 12, 5);
        assert_eq!(f.len(), 5);
    }
}
