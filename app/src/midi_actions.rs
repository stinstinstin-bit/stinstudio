//! Standard MIDI files in and out (`midi_inspect`, `midi_import`, `midi_export`): the same
//! functions answer the running app and `stinstudio --project FILE midi …`.
//!
//! Import makes one pattern with a Channel Rack channel per part (General MIDI drums become
//! samplers of the standard library, one per drum; other parts the closest StinStudio instrument)
//! and places it on the Playlist, or puts one part's notes into a channel of a pattern. Export
//! writes the song (pattern clips as the Playlist plays them) or one pattern as a format 1
//! file with the tempo, one track per channel.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use wave_engine::midi_file::{self, Instrument, MidiFile, OutTrack, SmfCc, SmfNote, TrackMore, DRUM_CHANNEL};
use wave_engine::{factory, Channel, ChannelSrc, Clip, ClipKind, Id, Insert, Note, Op, Pattern, Project, VOL_UNITY};

use crate::actions::{arg, as_index, need_str, opt_f64, Host, R};

/// The verbs this module answers (`crate::midi`'s whitelist walks it, like `fx_chains::COMMANDS`).
pub const COMMANDS: &[&str] = &["midi_inspect", "midi_import", "midi_export"];

pub fn control(app: &dyn Host, cmd: &str, a: &Value, if_revision: Option<u64>) -> Option<R<Value>> {
    Some(match cmd {
        "midi_inspect" => inspect(app, a),
        "midi_import" => import(app, a, if_revision),
        "midi_export" => export(app, a),
        _ => return None,
    })
}

fn read(path: &str) -> R<MidiFile> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    midi_file::parse(&bytes).map_err(|e| format!("{path}: {e}"))
}

fn r4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// What a part becomes, for the dialog: `{kind: "drums", drums: [{key, name, notes}]}`,
/// `{kind: "keys"}` or `{kind: "synth", preset}`.
fn plan_json(part: &midi_file::Part, keys: bool) -> Value {
    if part.channel == DRUM_CHANNEL {
        let mut by: BTreeMap<u8, usize> = BTreeMap::new();
        for n in &part.notes {
            *by.entry(n.key).or_default() += 1;
        }
        let drums: Vec<Value> = by.iter().map(|(k, n)| json!({ "key": k, "name": midi_file::drum_for(*k).1, "notes": n })).collect();
        return json!({ "kind": "drums", "drums": drums });
    }
    json!(midi_file::instrument_for(part.program, keys))
}

/// `midi_inspect {path}` → the file's parts and what each would become.
pub fn inspect(app: &dyn Host, a: &Value) -> R<Value> {
    let f = read(need_str(a, "path")?)?;
    let keys = app.keys_installed();
    let parts: Vec<Value> = f
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (lo, hi) = p.notes.iter().fold((127u8, 0u8), |(l, h), n| (l.min(n.key), h.max(n.key)));
            json!({
                "index": i, "track": p.track, "channel": p.channel + 1, "name": p.name,
                "program": p.program, "gmName": if p.channel == DRUM_CHANNEL { "Drums".to_string() } else { p.program.map(midi_file::gm_name).unwrap_or("Piano").to_string() },
                "drums": p.channel == DRUM_CHANNEL, "notes": p.notes.len(), "lowest": lo, "highest": hi,
                "end": r4(p.notes.iter().map(|n| n.start + n.len).fold(0.0, f64::max)),
                "becomes": plan_json(p, keys),
            })
        })
        .collect();
    Ok(json!({
        "path": need_str(a, "path")?, "format": f.format, "ppq": f.ppq, "bpm": f.bpm.map(r4), "tempoChanges": f.tempo_changes,
        "tempoPoints": f.tempo_points.iter().map(|t| json!({ "beat": r4(t.beat), "bpm": r4(t.bpm) })).collect::<Vec<_>>(),
        "sigPoints": f.sig_points.iter().map(|s| json!({ "beat": r4(s.beat), "num": s.num, "den": s.den })).collect::<Vec<_>>(),
        "end": r4(f.end), "warnings": f.warnings, "parts": parts, "projectBpm": app.engine().project().bpm,
    }))
}

fn steps(beats: f64) -> f32 {
    (beats * 4.0) as f32
}

fn vel(v: u8) -> f32 {
    (f32::from(v) / 127.0).clamp(0.0, 1.0)
}

/// The parts `a.parts` names (indices; all with notes when absent).
fn chosen<'a>(f: &'a MidiFile, a: &Value) -> R<Vec<&'a midi_file::Part>> {
    let list: Vec<&midi_file::Part> = match arg(a, "parts").and_then(Value::as_array) {
        Some(ix) => ix
            .iter()
            .map(|v| {
                let i = as_index(v).ok_or("`parts` holds part indices")? as usize;
                f.parts.get(i).ok_or(format!("the file has no part {i} (it has {})", f.parts.len()))
            })
            .collect::<R<_>>()?,
        None => f.parts.iter().collect(),
    };
    let list: Vec<_> = list.into_iter().filter(|p| !p.notes.is_empty()).collect();
    if list.is_empty() {
        return Err("no notes to import (choose at least one part with notes)".into());
    }
    Ok(list)
}

/// The mixer inserts FL's routing may claim, in mixer order (never the Master): nothing plays
/// into them (no channel, playlist track, audio clip, send routed to it, or effect listening to
/// it as its sidechain key), no automation moves them, and they are still as a new insert is: no
/// effects, no sends, the default name, the fader at unity and centred, not muted, soloed or
/// narrowed, into the Master. A muted, renamed or prepared insert is the user's, not free.
/// `ui/src/lib/mixer.ts` `freeInserts` is the UI's twin; keep the two in step.
pub(crate) fn free_inserts(p: &Project) -> Vec<Id> {
    let mut used = HashSet::new();
    for c in &p.channels {
        if let Some(i) = c.insert {
            used.insert(i);
        }
    }
    for t in &p.tracks {
        used.insert(t.insert);
    }
    for c in &p.clips {
        if let Some(i) = c.insert {
            used.insert(i);
        }
    }
    for m in &p.inserts {
        for s in &m.sends {
            used.insert(s.to);
        }
        // a sidechain key is a routing dependency too (routing.rs walks it like a send): an
        // insert a detector listens to is not free, or the new channel feeds the detector
        for f in m.all_fx() {
            if let Some(k) = f.key {
                used.insert(k);
            }
        }
    }
    for a in &p.automations {
        match a.target {
            wave_engine::AutoTarget::InsertVol { id }
            | wave_engine::AutoTarget::InsertPan { id }
            | wave_engine::AutoTarget::InsertEq { id, .. }
            | wave_engine::AutoTarget::InsertWidth { id } => {
                used.insert(id);
            }
            _ => {}
        }
    }
    p.inserts
        .iter()
        .filter(|m| {
            m.id != 0
                && !used.contains(&m.id)
                && m.fx.is_empty()
                && m.sends.is_empty()
                && (m.name.trim().is_empty() || is_default_insert_name(&m.name))
                && (m.vol - VOL_UNITY).abs() < 1e-4
                && m.pan == 0.0
                && !m.muted
                && !m.solo
                && (m.width - 1.0).abs() < 1e-4
                && m.eq.is_flat_default()
                && m.master
        })
        .map(|m| m.id)
        .collect()
}

/// `"Insert 7"`, the name the app gives an insert (`ui/src/lib/mixer.ts` `isDefaultInsertName`).
fn is_default_insert_name(name: &str) -> bool {
    let mut it = name.trim().splitn(2, char::is_whitespace);
    it.next().is_some_and(|w| w.eq_ignore_ascii_case("insert")) && it.next().is_some_and(|w| w.parse::<u64>().is_ok())
}

/// FL's auto routing, engine side: every channel a `midi_import` with `routeFree` creates lands on
/// a mixer insert of its own — the first free one (`free_inserts`), renamed and coloured after the
/// channel, else a new one after the last. The picks claim themselves, so two channels of one
/// import never share an insert. Each `putInsert` op goes into `ops` before the channel's own op,
/// so the import stays one undo step. The UI's twin is `ui/src/lib/mixer.ts` `routeNewChannels`.
pub(crate) struct InsertRouter {
    pool: Vec<Id>,
    taken: HashSet<Id>,
}

impl InsertRouter {
    pub(crate) fn new(p: &Project) -> Self {
        Self { pool: free_inserts(p), taken: HashSet::new() }
    }

    /// Routes `ch`: claims its insert (a free one renamed, or a new one), pushes the `putInsert`
    /// op into `ops` and sets `ch.insert`. `id` hands out the batch's new ids.
    pub(crate) fn route(&mut self, ops: &mut Vec<Op>, p: &Project, id: &mut impl FnMut() -> Id, ch: &mut Channel) {
        let free = self.pool.iter().find(|x| !self.taken.contains(x)).copied();
        let (insert, insert_id) = match free {
            Some(i) => {
                let mut m = p.inserts.iter().find(|m| m.id == i).unwrap().clone();
                m.name = ch.name.clone();
                m.color = ch.color.clone();
                (m, i)
            }
            None => {
                let new = Insert {
                    id: id(),
                    name: ch.name.clone(),
                    color: ch.color.clone(),
                    vol: VOL_UNITY,
                    pan: 0.0,
                    width: 1.0,
                    muted: false,
                    solo: false,
                    fx: Vec::new(),
                    sends: Vec::new(),
                    master: true,
                    eq: Default::default(),
                };
                let id = new.id;
                (new, id)
            }
        };
        self.taken.insert(insert_id);
        ops.push(Op::PutInsert { insert });
        ch.insert = Some(insert_id);
    }
}

/// `midi_import {path, parts?, setTempo?, beat?, track?}` → a new pattern on the Playlist;
/// `midi_import {path, parts, into: {pattern, ch, replace?}}` → those parts' notes in one channel,
/// each note on its part's MIDI channel (`Note::mch`).
pub fn import(app: &dyn Host, a: &Value, if_revision: Option<u64>) -> R<Value> {
    let e = app.engine();
    let path = need_str(a, "path")?;
    let f = read(path)?;
    let parts = chosen(&f, a)?;
    if let Some(into) = arg(a, "into") {
        return import_into(app, &parts, into, if_revision);
    }
    let set_tempo = arg(a, "setTempo").and_then(Value::as_bool).unwrap_or(false);
    let route_free = arg(a, "routeFree").and_then(Value::as_bool).unwrap_or(false);
    let beat = opt_f64(a, "beat").unwrap_or(0.0).max(0.0);
    let keys = app.keys_installed();
    let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "MIDI".into());
    // the drum samples the project must have
    let mut drum_keys: Vec<u8> = parts.iter().filter(|p| p.channel == DRUM_CHANNEL).flat_map(|p| p.notes.iter().map(|n| n.key)).collect();
    drum_keys.sort_unstable();
    drum_keys.dedup();
    let files: Vec<&str> = drum_keys.iter().map(|k| midi_file::drum_for(*k).0).collect();
    let mut made: Value = Value::Null;
    let track_arg = opt_f64(a, "track").map(|t| t.max(0.0) as u32);
    let rev = e
        .apply_with_library_labeled(&files, if_revision, Some("Import MIDI"), |p: &Project, src: &HashMap<String, Id>| {
            let mut next = p.next_id;
            let mut id = || {
                next += 1;
                next - 1
            };
            let mut ops = vec![];
            // the opt-in covers the file's musical time: its tempo (#320) and its meters
            if set_tempo && (f.bpm.is_some() || !f.tempo_points.is_empty() || !f.sig_points.is_empty()) {
                // a file with tempo changes but none at tick 0 plays MIDI's implied 120 until its
                // first change; a file with only meters leaves the project's tempo alone
                if f.bpm.is_some() || !f.tempo_points.is_empty() {
                    // the file's tempo wins: the base (tick 0's value, else MIDI's implied 120)
                    ops.push(Op::SetBpm { bpm: f.bpm.unwrap_or(120.0).clamp(20.0, 999.0) });
                }
                if !f.tempo_points.is_empty() {
                    // the map travels with the notes: the file's beat 0 is where the clip
                    // starts on the Playlist, so every point lands the same distance in (an
                    // import at beat 16 puts the file's beat-4 change at 20)
                    ops.push(Op::SetTempoPoints {
                        points: f
                            .tempo_points
                            .iter()
                            .map(|t| wave_engine::model::TempoPoint { beat: t.beat + beat, bpm: t.bpm, ramp: false })
                            .collect(),
                    });
                }
                // the file's meter travels with its notes: the points shift to where the
                // pattern lands (the map is replaced — the opt-in is one musical decision,
                // one undo step takes it back)
                if !f.sig_points.is_empty() {
                    ops.push(Op::SetSigPoints {
                        points: f.sig_points.iter().map(|s| wave_engine::SigPoint { beat: s.beat + beat, num: s.num, den: s.den as u8 }).collect(),
                    });
                }
            }
            let pattern_id = id();
            let mut notes: Vec<Note> = vec![];
            let mut lanes: Vec<wave_engine::model::CcLane> = vec![];
            let mut channels: Vec<Id> = vec![];
            // "route new channels to a free mixer insert" (Settings → Editing): the routing runs
            // here, in the import's own undo step
            let mut router = route_free.then(|| InsertRouter::new(p));
            // drums: one sampler per drum key, shared by every drum part
            let mut drum_ch: HashMap<u8, Id> = HashMap::new();
            for k in &drum_keys {
                let (file, name) = midi_file::drum_for(*k);
                let ff = factory::file(file).ok_or(format!("no library sample {file}"))?;
                let source = *src.get(file).ok_or(format!("the library sample {file} did not load"))?;
                let cid = id();
                // rooted at the drum key: the notes play the sample unpitched and export as that key
                let mut ch = Channel { root: *k, ..Channel::sampler(cid, name, factory::color(ff), source) };
                if let Some(r) = router.as_mut() {
                    r.route(&mut ops, p, &mut id, &mut ch);
                }
                ops.push(Op::PutChannel { channel: ch, index: None });
                drum_ch.insert(*k, cid);
                channels.push(cid);
            }
            for part in &parts {
                if part.channel == DRUM_CHANNEL {
                    for n in &part.notes {
                        notes.push(Note { ch: drum_ch[&n.key], step: steps(n.start), len: steps(n.len).max(0.01), p: None, v: vel(n.vel), trig: Some(false), pan: 0.0, fine: 0.0, slide: false, muted: false, lyric: None, mch: part.channel & 15 });
                    }
                    continue;
                }
                let cid = id();
                let mut ch = match midi_file::instrument_for(part.program, keys) {
                    Instrument::Keys => Channel::new(cid, &part.name, "#e0a44a", ChannelSrc::Keys { keys: Default::default() }),
                    Instrument::Synth { preset } => {
                        let synth = wave_engine::poly::preset_state(preset).ok_or(format!("no synth preset {preset}"))?;
                        let bass = wave_engine::poly::presets::all().iter().any(|x| x.name == preset && matches!(x.category, "808" | "Bas"));
                        Channel { root: if bass { 36 } else { 60 }, ..Channel::new(cid, &part.name, "#9b7cf8", ChannelSrc::Synth { synth }) }
                    }
                };
                if let Some(r) = router.as_mut() {
                    r.route(&mut ops, p, &mut id, &mut ch);
                }
                ops.push(Op::PutChannel { channel: ch, index: None });
                channels.push(cid);
                // the part's controller moves play into its channel as lanes
                lanes.extend(wave_engine::midi::file_cc_lanes(&part.ccs, cid));
                for n in &part.notes {
                    notes.push(Note { ch: cid, step: steps(n.start), len: steps(n.len).max(0.01), p: Some(n.key), v: vel(n.vel), trig: Some(false), pan: 0.0, fine: 0.0, slide: false, muted: false, lyric: None, mch: part.channel & 15 });
                }
            }
            let end = parts.iter().flat_map(|p| &p.notes).map(|n| n.start + n.len).fold(0.0, f64::max);
            // whole bars of the signature the pattern INHERITS (the map as the batch
            // leaves it — the file's meter, when it imports one)
            let map = if set_tempo && !f.sig_points.is_empty() {
                wave_engine::SigMap::compile(
                    &f.sig_points.iter().map(|s| wave_engine::SigPoint { beat: s.beat + beat, num: s.num, den: s.den as u8 }).collect::<Vec<_>>(),
                )
            } else {
                p.sig_map()
            };
            let bar = map.bar_beats_at(beat);
            let len = ((end / bar - 1e-6).ceil().max(1.0) * bar).max(bar);
            // the pattern INHERITS the signature where it lands (creation-time) and keeps it
            lanes.truncate(wave_engine::model::CC_LANES_MAX);
            let pattern = Pattern { id: pattern_id, name: stem.clone(), color: "#7c8cf8".into(), len, min_len: bar, bar, notes, swing: 0.0, channel_loops: std::collections::BTreeMap::new(), channel_rates: std::collections::BTreeMap::new(), channel_loop_modes: std::collections::BTreeMap::new(), cc: lanes, feel: Default::default() };
            ops.push(Op::PutPattern { pattern: pattern.clone() });
            // the first track with nothing where the pattern goes (else the chosen or first one)
            let free = |t: u32| !p.clips.iter().any(|c| c.track == t && c.start < beat + len && c.start + c.len > beat);
            let ntracks = p.tracks.len() as u32;
            let track = track_arg.filter(|t| *t < ntracks).or_else(|| (0..ntracks).find(|t| free(*t))).unwrap_or(0);
            let clip_id = id();
            if ntracks > 0 {
                ops.push(Op::PutClips {
                    clips: vec![Clip {
                        warp: Vec::new(), polarity: false, swap_stereo: false,
                        id: clip_id,
                        track,
                        start: beat,
                        len,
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
            made = json!({ "patternId": pattern_id, "channelIds": channels, "clipId": if ntracks > 0 { json!(clip_id) } else { Value::Null }, "track": track, "beat": beat, "len": len, "bar": bar });
            Ok(ops)
        })
        .map_err(|x| x.to_string())?;
    made["revision"] = json!(rev);
    let mut warnings = f.warnings;
    // a point the engine cannot keep is disclosed, not silently normalized (the op clamps it)
    // — only when the tempo is applied at all: without setTempo nothing imports, and a
    // warning about an imported tempo would be false
    if set_tempo {
        let clipped: Vec<String> = f
            .tempo_points
            .iter()
            .filter(|t| t.bpm > wave_engine::model::MAX_TEMPO_BPM || t.bpm < wave_engine::model::MIN_TEMPO_BPM)
            .map(|t| {
                format!(
                    "the file's tempo of {:.2} BPM, landing at beat {}, is outside StinStudio's 20–300: it imports clamped",
                    t.bpm,
                    r4(t.beat + beat)
                )
            })
            .collect();
        warnings.extend(clipped);
    }
    made["warnings"] = json!(warnings);
    made["tempoSet"] = json!(set_tempo && (f.bpm.is_some() || !f.tempo_points.is_empty() || !f.sig_points.is_empty()));
    Ok(made)
}

fn import_into(app: &dyn Host, parts: &[&midi_file::Part], into: &Value, if_revision: Option<u64>) -> R<Value> {
    let e = app.engine();
    // several parts land on the one channel, each note on its part's MIDI channel (a Chop
    // Multi's parts pick by it)
    if parts.is_empty() {
        return Err("no notes to import (choose at least one part with notes)".into());
    }
    let p = e.project();
    let pid = arg(into, "pattern").and_then(as_index).ok_or("`into.pattern` is required")?;
    let ch = arg(into, "ch").and_then(as_index).ok_or("`into.ch` is required")?;
    let replace = arg(into, "replace").and_then(Value::as_bool).unwrap_or(false);
    let mut pat = p.patterns.iter().find(|x| x.id == pid).cloned().ok_or(format!("no pattern {pid}"))?;
    if p.channel(ch).is_none() {
        return Err(format!("no channel {ch}"));
    }
    if replace {
        pat.notes.retain(|n| n.ch != ch);
    }
    let added: usize = parts.iter().map(|p| p.notes.len()).sum();
    pat.notes.extend(parts.iter().flat_map(|part| part.notes.iter().map(move |n| (part.channel, n))).map(|(mch, n)| Note {
        pan: 0.0,
        fine: 0.0,
        ch,
        step: steps(n.start),
        len: steps(n.len).max(0.01),
        p: Some(n.key),
        v: vel(n.vel),
        trig: Some(false),
        slide: false,
        muted: false,
        lyric: None,
        mch: mch & 15,
    }));
    // the parts' controller moves, all for the one channel (a CC is the channel's, whichever
    // MIDI channel it came on): each written over that CC's lane where it moved
    let mut moves: Vec<SmfCc> = parts.iter().flat_map(|part| part.ccs.iter().copied()).collect();
    moves.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    if replace {
        pat.cc.retain(|l| l.ch != ch);
    }
    for lane in wave_engine::midi::file_cc_lanes(&moves, ch) {
        let n = pat.cc.len();
        match pat.cc.iter_mut().find(|l| l.ch == ch && l.cc == lane.cc) {
            Some(old) => old.points = wave_engine::midi::overdub_cc(&old.points, lane.points),
            None if n < wave_engine::model::CC_LANES_MAX => pat.cc.push(lane),
            None => {}
        }
    }
    let rev = e.apply(&[Op::PutPattern { pattern: pat }], false, if_revision).map_err(|x| x.to_string())?;
    Ok(json!({ "patternId": pid, "channelIds": [ch], "notes": added, "controllers": moves.len(), "revision": rev }))
}

// ---------------------------------------------------------------- export

/// How a channel is written: its MIDI channel, program and the key a note plays.
struct Voice {
    drum_key: Option<u8>,
    program: Option<u8>,
}

fn voice(p: &Project, c: &Channel) -> Voice {
    match &c.src {
        ChannelSrc::Keys { .. } => Voice { drum_key: None, program: Some(0) },
        // a Hybrid is written as its sampled instrument's family
        ChannelSrc::Hybrid { hybrid } => {
            use wave_engine::keys::Category;
            let program = match wave_engine::keys::instrument(&hybrid.instrument).map(|i| i.category) {
                Some(Category::Electric) => 4,
                Some(Category::Strings) => 48,
                Some(Category::Guitar) => 24,
                Some(Category::Winds) => 73,
                Some(Category::Mallets) => 11,
                _ => 0,
            };
            Voice { drum_key: None, program: Some(program) }
        }
        // General MIDI program 11 (0-indexed 10) is literally named Music Box
        ChannelSrc::MusicBox { .. } => Voice { drum_key: None, program: Some(10) },
        // General MIDI program 13 (0-indexed 12) is Marimba — closest match for Resonator
        ChannelSrc::Resonator { .. } => Voice { drum_key: None, program: Some(12) },
        // a hosted plugin's sound is its own: no General MIDI program stands for it
        ChannelSrc::Plugin { .. } => Voice { drum_key: None, program: None },
        // a rack is several instruments at once
        ChannelSrc::Rack { .. } => Voice { drum_key: None, program: None },
        ChannelSrc::Synth { synth } => {
            let cat =
                synth.preset.as_deref().and_then(|n| wave_engine::poly::presets::all().iter().find(|x| x.name == n).map(|x| x.category));
            Voice { drum_key: None, program: Some(cat.map(midi_file::program_for_category).unwrap_or(81)) }
        }
        ChannelSrc::Sample { source, .. } => {
            // an unpitched standard-library sample is a drum: written on channel 10 as the key
            // it was imported from (its root), or the General MIDI key of its kind
            let lib = p.sources.iter().find(|s| s.id == *source).and_then(|s| factory::embedded(&s.path)).filter(|f| !f.pitched);
            match lib {
                Some(f) => Voice {
                    drum_key: Some(if c.root != wave_engine::SAMPLE_ROOT { c.root } else { midi_file::drum_key_for(f.file) }),
                    program: None,
                },
                None => Voice { drum_key: None, program: None },
            }
        }
    }
}

/// A note to export: its channel, the note in song beats, its key (`None`: the channel's own)
/// and its MIDI channel (`Note::mch`).
type RawNote = (Id, SmfNote, Option<u8>, u8);

/// The notes a pattern clip plays, in song beats (the pattern repeats over the clip).
fn clip_notes(c: &Clip, pat: &Pattern, out: &mut Vec<RawNote>) {
    let plen = pat.len.max(0.25);
    let off = c.offset.rem_euclid(plen);
    let end = c.start + c.len;
    let mut base = c.start - off;
    while base < end {
        // a slide note bends other notes and has no sound of its own: a MIDI file has no
        // such note, so it is left out (it would play as an extra note)
        for n in wave_engine::model::played_notes(pat).iter().filter(|n| !n.slide) {
            let t = f64::from(n.step) / 4.0;
            if t >= plen {
                continue;
            }
            let at = base + t;
            if at < c.start - 1e-9 || at >= end {
                continue;
            }
            let len = (f64::from(n.len) / 4.0).min(end - at);
            out.push((n.ch, SmfNote { key: 0, vel: (n.v * 127.0).round().clamp(1.0, 127.0) as u8, start: at, len }, n.p, n.mch & 15));
        }
        base += plen;
    }
}

/// The controller-lane moves a pattern clip plays, in song beats: `(channel, move)`.
fn clip_ccs(c: &Clip, pat: &Pattern, out: &mut Vec<(Id, SmfCc)>) {
    if pat.cc.is_empty() {
        return;
    }
    let plen = pat.len.max(0.25);
    let off = c.offset.rem_euclid(plen);
    let end = c.start + c.len;
    let mut base = c.start - off;
    while base < end {
        let (from, to) = ((c.start - base).max(0.0), (end - base).min(plen));
        if to > from {
            for l in &pat.cc {
                for (t, value) in wave_engine::midi::cc_lane_events(&l.points, from, to) {
                    out.push((l.ch, SmfCc { beat: base + t, cc: l.cc, value }));
                }
            }
        }
        base += plen;
    }
}

/// A MIDI file's time: tempo events `(beat, bpm)` and signature events `(beat, num, den)`.
type FileMaps = (Vec<(f64, f64)>, Vec<(f64, u8, u8)>);

/// `midi_export {out, pattern?, channel?}`: the song (pattern clips on the Playlist, muted ones
/// left out), one pattern, or one channel's notes in that pattern (the Piano roll's export), as a
/// format 1 file.
pub fn export(app: &dyn Host, a: &Value) -> R<Value> {
    let p = app.engine().project();
    let out = PathBuf::from(need_str(a, "out")?);
    let only = match arg(a, "channel").and_then(as_index) {
        Some(_) if arg(a, "pattern").is_none() => return Err("`channel` needs `pattern`: a channel is exported from one pattern".into()),
        Some(id) => Some(p.channels.iter().find(|c| c.id == id).ok_or(format!("no channel {id}"))?),
        None => None,
    };
    let mut raw: Vec<RawNote> = vec![];
    let mut raw_cc: Vec<(Id, SmfCc)> = vec![];
    // a pattern plays at the base tempo (the map is the song's) and in the meter of the place
    // it first plays: its file starts at its own beat 0, so the song's maps would misplace it
    let mut pattern_maps: Option<FileMaps> = None;
    let what = match arg(a, "pattern").and_then(as_index) {
        Some(pid) => {
            let at = p.clips.iter().filter(|c| c.kind == ClipKind::Pat && c.source == pid).map(|c| c.start).fold(f64::INFINITY, f64::min);
            let at = if at.is_finite() { at } else { 0.0 };
            let mut sigs: Vec<&wave_engine::model::SigPoint> = p.sig_points.iter().collect();
            sigs.sort_by(|x, y| x.beat.total_cmp(&y.beat));
            let (num, den) = sigs.iter().rev().find(|s| s.beat <= at + 1e-6).map_or((4, 4), |s| (s.num, s.den));
            pattern_maps = Some((vec![(0.0, p.bpm)], vec![(0.0, num, den)]));
            let pat = p.patterns.iter().find(|x| x.id == pid).ok_or(format!("no pattern {pid}"))?;
            let clip = Clip { start: 0.0, len: pat.len, offset: 0.0, ..placeholder_clip(pid) };
            clip_notes(&clip, pat, &mut raw);
            clip_ccs(&clip, pat, &mut raw_cc);
            match only {
                Some(c) => {
                    raw.retain(|(ch, ..)| *ch == c.id);
                    raw_cc.retain(|(ch, _)| *ch == c.id);
                    format!("{} · {}", pat.name, c.name)
                }
                None => pat.name.clone(),
            }
        }
        None => {
            for c in p.clips.iter().filter(|c| c.kind == ClipKind::Pat && !c.muted) {
                if let Some(pat) = p.patterns.iter().find(|x| x.id == c.source) {
                    clip_notes(c, pat, &mut raw);
                    clip_ccs(c, pat, &mut raw_cc);
                }
            }
            "song".to_string()
        }
    };
    let mut by_ch: BTreeMap<usize, Vec<(SmfNote, u8)>> = BTreeMap::new();
    let order: HashMap<Id, usize> = p.channels.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
    let voices: HashMap<Id, Voice> = p.channels.iter().map(|c| (c.id, voice(&p, c))).collect();
    for (ch, mut n, key, mch) in raw {
        let (Some(&i), Some(v)) = (order.get(&ch), voices.get(&ch)) else { continue };
        n.key = match v.drum_key {
            Some(k) => k,
            None => key.unwrap_or(p.channels[i].root),
        };
        by_ch.entry(i).or_default().push((n, mch));
    }
    let mut ccs_by: HashMap<usize, Vec<SmfCc>> = HashMap::new();
    for (ch, c) in raw_cc {
        if let Some(&i) = order.get(&ch) {
            ccs_by.entry(i).or_default().push(c);
        }
    }
    if by_ch.is_empty() {
        return Err(format!("the {what} has no notes to export"));
    }
    let mut melodic = (0u8..16).filter(|c| *c != DRUM_CHANNEL).cycle();
    let mut more: Vec<TrackMore> = vec![];
    let tracks: Vec<OutTrack> = by_ch
        .into_iter()
        .map(|(i, mut notes)| {
            let c = &p.channels[i];
            let v = &voices[&c.id];
            notes.sort_by(|a, b| a.0.start.total_cmp(&b.0.start).then(a.0.key.cmp(&b.0.key)));
            // notes that carry their own MIDI channel (a multitimbral Chop's parts pick by it) are
            // written each on its own; the rest of a melodic channel takes the next free one
            let own = v.drum_key.is_none() && notes.iter().any(|n| n.1 != 0);
            let channel = if v.drum_key.is_some() {
                DRUM_CHANNEL
            } else if own {
                notes.iter().map(|n| n.1).min().unwrap_or(0)
            } else {
                melodic.next().unwrap_or(0)
            };
            let mut ccs = ccs_by.remove(&i).unwrap_or_default();
            ccs.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            more.push(TrackMore { note_channels: if own { notes.iter().map(|n| n.1).collect() } else { vec![] }, ccs });
            OutTrack { name: c.name.clone(), channel, program: v.program, notes: notes.into_iter().map(|n| n.0).collect() }
        })
        .collect();
    let title = app
        .engine()
        .state()
        .path
        .as_deref()
        .and_then(|s| Path::new(s).file_stem().map(|x| x.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "StinStudio".into());
    // the maps go with the notes: the tempo holds as one event per point (ramps stepped per
    // beat at each interval's effective BPM, the opener first — a constant project writes
    // the single event it always did), the meters one signature meta per point
    let (tempo_events, sig_events) = pattern_maps.unwrap_or_else(|| (p.midi_tempo_events(), p.midi_sig_events()));
    let bytes = midi_file::write_more(&tempo_events, &title, &tracks, &sig_events, &more)?;
    if let Some(d) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(&out, bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    let notes: usize = tracks.iter().map(|t| t.notes.len()).sum();
    let controllers: usize = more.iter().map(|m| m.ccs.len()).sum();
    Ok(
        json!({ "out": out.display().to_string(), "what": what, "tracks": tracks.len(), "notes": notes, "controllers": controllers, "bpm": p.bpm }),
    )
}

fn placeholder_clip(pattern: Id) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 0,
        track: 0,
        start: 0.0,
        len: 0.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: pattern,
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
    }
}

#[cfg(test)]
#[path = "midi_actions_tests.rs"]
mod tests;
