//! MusicXML in and out (`musicxml_inspect`, `musicxml_import`, `musicxml_export`) and the
//! Piano Roll's Score view read (`staff_view`): the same
//! functions answer the running app and `stinstudio --project FILE musicxml …`.
//!
//! Import makes one pattern with a Keys channel per part and places it on the Playlist, or
//! puts one part's notes into a channel of a pattern; grace notes come in as short notes on
//! the beat, before the note they decorate. Export writes one pattern as a
//! score-partwise document — grand staff, spelled accidentals, ties, tuplets — that
//! MuseScore, Dorico and Sibelius open as a piano part. The opt-in `setTempo` adopts the
//! score's key, meters and tempo marks with the notes (one musical decision, one undo step).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use wave_engine::model::SigPoint;
use wave_engine::musicxml::{self, MusicXmlFile, XmlNote};
use wave_engine::notation::{self, InNote};
use wave_engine::{Channel, ChannelSrc, Clip, ClipKind, Id, Note, Op, Pattern, Project};

use crate::actions::{arg, as_index, need_str, opt_f64, Host, R};
use crate::midi_actions::InsertRouter;

/// The verbs this module answers (`crate::musicxml`'s whitelist walks it, like `crate::midi`).
pub const COMMANDS: &[&str] = &["musicxml_inspect", "musicxml_import", "musicxml_export", "staff_view"];

pub fn control(app: &dyn Host, cmd: &str, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> Option<R<Value>> {
    Some(match cmd {
        "musicxml_inspect" => inspect(app, a),
        "musicxml_import" => import(app, a, if_revision, label),
        "musicxml_export" => export(app, a),
        "staff_view" => staff_view(app, a),
        _ => return None,
    })
}

fn read(path: &str) -> R<MusicXmlFile> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    musicxml::parse(&bytes).map_err(|e| format!("{path}: {e}"))
}

/// Notation units are 1/48 notes (`wave_engine::notation::DIVISIONS` per quarter): 12 per
/// 1/16 step.
fn steps(units: u32) -> f32 {
    (units as f64 / 12.0) as f32
}

fn r3(x: f64) -> f64 {
    (x * 1e3).round() / 1e3
}

/// The part indices `a.parts` names (all with notes when absent).
fn chosen(f: &MusicXmlFile, a: &Value) -> R<Vec<usize>> {
    let list: Vec<usize> = match arg(a, "parts").and_then(Value::as_array) {
        Some(ix) => ix
            .iter()
            .map(|v| {
                let i = as_index(v).ok_or("`parts` holds part indices")? as usize;
                f.parts.get(i).ok_or(format!("the file has no part {i} (it has {})", f.parts.len())).map(|_| i)
            })
            .collect::<R<_>>()?,
        None => (0..f.parts.len()).collect(),
    };
    let list: Vec<usize> = list.into_iter().filter(|&i| !part_notes(f, i).is_empty()).collect();
    if list.is_empty() {
        return Err("no notes to import (choose at least one part with notes)".into());
    }
    Ok(list)
}

/// A part's noteheads with ties re-joined into held notes, rests dropped.
fn part_notes(f: &MusicXmlFile, ix: usize) -> Vec<XmlNote> {
    let raw: Vec<XmlNote> = f.parts[ix].measures.iter().flat_map(|m| m.notes.iter().copied()).collect();
    musicxml::join_ties(&raw).into_iter().filter(|n| !n.rest && n.midi.is_some()).collect()
}

/// `musicxml_inspect {path}` → the file's parts, signature and tempo marks.
pub fn inspect(app: &dyn Host, a: &Value) -> R<Value> {
    let path = need_str(a, "path")?;
    let f = read(path)?;
    let parts: Vec<Value> = f
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let played = p.measures.iter().flat_map(|m| &m.notes).filter(|n| !n.rest);
            json!({
                "index": i, "name": p.name, "measures": p.measures.len(),
                "notes": played.clone().count(),
                "staves": played.map(|n| n.staff).max().unwrap_or(1),
            })
        })
        .collect();
    let m0 = f.parts.first().and_then(|p| p.measures.first());
    Ok(json!({
        "path": path, "title": f.title, "parts": parts,
        "num": m0.map(|m| m.num).unwrap_or(4), "den": m0.map(|m| m.den).unwrap_or(4),
        "fifths": m0.map(|m| m.fifths).unwrap_or(0), "mode": m0.and_then(|m| m.mode.clone()),
        "tempoPoints": f.tempo.iter().map(|(b, v)| json!({ "beat": r3(*b), "bpm": r3(*v) })).collect::<Vec<_>>(),
        "projectBpm": app.engine().project().bpm,
    }))
}

/// The first part's meter changes as `(beat, num, den)` transitions. An explicit opening
/// signature travels too — a 4/4 score adopted into a 7/8 project still opens its section
/// in 4/4 — while a score that never states one stays silent, as MIDI's implicit 4/4 does.
fn sig_transitions(f: &MusicXmlFile, ix: usize) -> Vec<(f64, u8, u8)> {
    let mut out = vec![];
    let mut beat = 0.0;
    let mut cur: Option<(u8, u8)> = None;
    for m in &f.parts[ix].measures {
        let sig = (m.num, m.den);
        let changed = match cur {
            None => m.time_explicit || sig != (4, 4),
            Some(c) => sig != c,
        };
        if changed {
            out.push((beat, sig.0, sig.1));
        }
        cur = Some(sig);
        beat += notation::time_sig_to_bar(m.num, m.den);
    }
    out
}

/// `musicxml_import {path, parts?, setTempo?, routeFree?, beat?, track?}` → a new pattern on
/// the Playlist; `musicxml_import {path, parts: [i], into: {pattern, ch, replace?}}` → that
/// part's notes in a channel.
pub fn import(app: &dyn Host, a: &Value, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let e = app.engine();
    let path = need_str(a, "path")?;
    let f = read(path)?;
    let picks = chosen(&f, a)?;
    if let Some(into) = arg(a, "into") {
        return import_into(app, &f, &picks, into, if_revision, label);
    }
    let set_tempo = arg(a, "setTempo").and_then(Value::as_bool).unwrap_or(false);
    let route_free = arg(a, "routeFree").and_then(Value::as_bool).unwrap_or(false);
    let beat = opt_f64(a, "beat").unwrap_or(0.0).max(0.0);
    let track_arg = opt_f64(a, "track").map(|t| t.max(0.0) as u32);
    let stem = Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Score".into());
    // the score's key and meters travel with the notes when the import adopts them
    let m0 = &f.parts[picks[0]].measures[0];
    let (key, scale) = notation::key_scale_from_fifths(m0.fifths, m0.mode.as_deref());
    let sigs = sig_transitions(&f, picks[0]);
    let mut made = Value::Null;
    let rev = e
        .apply_with_library_labeled(&[], if_revision, Some(label.unwrap_or("Import MusicXML")), |p: &Project, _src| {
            let mut next = p.next_id;
            let mut id = || {
                next += 1;
                next - 1
            };
            let mut ops = vec![];
            if set_tempo && (!f.tempo.is_empty() || !sigs.is_empty() || m0.fifths != 0 || m0.mode.is_some()) {
                // the score's key signature: one project key (a signature no StinStudio scale
                // spells keeps its fifths and reads major, like the round trip spells it)
                ops.push(Op::SetKey { key, scale });
                if !sigs.is_empty() {
                    ops.push(Op::SetSigPoints {
                        points: sigs.iter().map(|s| SigPoint { beat: s.0 + beat, num: s.1, den: s.2 }).collect(),
                    });
                }
                if let Some(&(b, bpm)) = f.tempo.first() {
                    // The base tempo moves only when the score's first mark IS the song's
                    // first beat: a score placed later adds its map at the placement beat
                    // and the beats before it keep the project's tempo. The map is
                    // REPLACED, not merged — the opt-in is one musical decision, and one
                    // undo step takes it back (the same contract as the MIDI import).
                    if b <= 1e-9 && beat <= 1e-9 {
                        ops.push(Op::SetBpm { bpm: bpm.clamp(20.0, 300.0) });
                    }
                    ops.push(Op::SetTempoPoints {
                        points: f
                            .tempo
                            .iter()
                            .map(|(b, v)| wave_engine::model::TempoPoint { beat: b + beat, bpm: *v, ramp: false })
                            .collect(),
                    });
                }
            }
            let pattern_id = id();
            let mut notes: Vec<Note> = vec![];
            let mut channels: Vec<Id> = vec![];
            let mut router = route_free.then(|| InsertRouter::new(p));
            for &ix in &picks {
                let part = &f.parts[ix];
                let cid = id();
                let mut ch = Channel::new(cid, &part.name, "#eba9cf", ChannelSrc::Keys { keys: Default::default() });
                if let Some(r) = router.as_mut() {
                    r.route(&mut ops, p, &mut id, &mut ch);
                }
                ops.push(Op::PutChannel { channel: ch, index: None });
                channels.push(cid);
                for n in part_notes(&f, ix) {
                    notes.push(Note {
                        ch: cid,
                        step: steps(n.start),
                        len: steps(n.len).max(0.01),
                        p: n.midi,
                        v: 1.0,
                        trig: Some(false),
                        pan: 0.0,
                        lyric: None,
                        fine: 0.0,
                        slide: false,
                        muted: false,
                        mch: 0,
                    });
                }
            }
            let end = notes.iter().map(|n| f64::from(n.step) + f64::from(n.len)).fold(0.0, f64::max);
            let _ = end;
            // The pattern carries the score's own meter whether or not the tempo opt-in
            // moved the project timeline — a 3/4 MuseScore export imported with the
            // dialog's defaults still lands as 3/4. Without a stated signature the
            // project's map stands (MIDI's implicit 4/4 does the same).
            let map = if !sigs.is_empty() {
                wave_engine::SigMap::compile(
                    &sigs.iter().map(|s| SigPoint { beat: s.0 + beat, num: s.1, den: s.2 }).collect::<Vec<_>>(),
                )
            } else {
                p.sig_map()
            };
            let bar = map.bar_beats_at(beat);
            // the pattern's own fit: last note end rounded up to whole bars, in BEATS (the
            // engine re-derives it on putPattern; the clip and the reply must agree with it)
            let len = Pattern::content_len_in(&notes, bar).max(bar);
            let pattern = Pattern { id: pattern_id, name: stem.clone(), color: "#c4a9ee".into(), len, min_len: bar, bar, notes, swing: 0.0, channel_loops: BTreeMap::new(), channel_rates: BTreeMap::new(), channel_loop_modes: BTreeMap::new(), cc: Vec::new(), feel: Default::default() };
            ops.push(Op::PutPattern { pattern: pattern.clone() });
            // the first track with nothing where the pattern goes (else the chosen or first one)
            let free = |t: u32| !p.clips.iter().any(|c| c.track == t && c.start < beat + len && c.start + c.len > beat);
            let ntracks = p.tracks.len() as u32;
            let track = track_arg.filter(|t| *t < ntracks).or_else(|| (0..ntracks).find(|t| free(*t))).unwrap_or(0);
            let clip_id = id();
            if ntracks > 0 {
                ops.push(Op::PutClips {
                    clips: vec![Clip {
                        warp: Vec::new(),
                        polarity: false,
                        swap_stereo: false,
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
            made = json!({ "patternId": pattern_id, "channelIds": channels, "clipId": if ntracks > 0 { json!(clip_id) } else { Value::Null }, "track": track, "beat": beat, "len": len, "bar": bar, "tempoSet": set_tempo });
            Ok(ops)
        })
        .map_err(|x| x.to_string())?;
    made["revision"] = json!(rev);
    Ok(made)
}

fn import_into(app: &dyn Host, f: &MusicXmlFile, picks: &[usize], into: &Value, if_revision: Option<u64>, label: Option<&str>) -> R<Value> {
    let e = app.engine();
    let [ix] = picks else { return Err("import into a channel takes exactly one part".into()) };
    let pid = arg(into, "pattern").and_then(as_index).ok_or("`into.pattern` is required")?;
    let ch = arg(into, "ch").and_then(as_index).ok_or("`into.ch` is required")?;
    let replace = arg(into, "replace").and_then(Value::as_bool).unwrap_or(false);
    let notes = part_notes(f, *ix);
    let added = notes.len();
    // Built against the live project under the commit lock, like the batch import: a
    // concurrent edit to the pattern (another apply_ops call, a live CLI) is not clobbered
    // by a stale snapshot. The caller's revision guard still applies when supplied.
    let rev = e
        .apply_with_library_labeled(&[], if_revision, Some(label.unwrap_or("Import MusicXML")), |p: &Project, _src| {
            let mut pat = p.patterns.iter().find(|x| x.id == pid).cloned().ok_or(format!("no pattern {pid}"))?;
            if p.channel(ch).is_none() {
                return Err(format!("no channel {ch}"));
            }
            if replace {
                pat.notes.retain(|n| n.ch != ch);
                // replacing the channel's notes replaces its loop too: notes beyond a loop
                // that stays behind would sit in the pattern without ever playing. The
                // automatic loop MODE goes as well — putPattern's fit re-derives the loop
                // from it, undoing the removal above
                pat.channel_loops.remove(&ch);
                pat.channel_loop_modes.remove(&ch);
            }
            pat.notes.extend(notes.iter().map(|n| Note {
                pan: 0.0,
                fine: 0.0,
                ch,
                step: steps(n.start),
                len: steps(n.len).max(0.01),
                p: n.midi,
                v: 1.0,
                lyric: None,
                trig: Some(false),
                slide: false,
                muted: false,
                mch: 0,
            }));
            Ok(vec![Op::PutPattern { pattern: pat }])
        })
        .map_err(|x| x.to_string())?;
    Ok(json!({ "patternId": pid, "channelIds": [ch], "notes": added, "revision": rev }))
}

/// `musicxml_export {out, pattern}`: one pattern as a score-partwise document the notation
/// apps open as a piano part. The song export (multi-part arrangement) comes later.
pub fn export(app: &dyn Host, a: &Value) -> R<Value> {
    let p = app.engine().project();
    let out = PathBuf::from(need_str(a, "out")?);
    let pid = arg(a, "pattern")
        .and_then(as_index)
        .ok_or("`pattern` is required: MusicXML exports one pattern (the full-score export comes later)")?;
    let pat = p.patterns.iter().find(|x| x.id == pid).ok_or(format!("no pattern {pid}"))?;
    // the same notes a MIDI export writes: played notes, a slide note has no sound of its own
    let roots: std::collections::HashMap<Id, u8> = p.channels.iter().map(|c| (c.id, c.root)).collect();
    let notes: Vec<InNote> = wave_engine::model::played_notes(pat)
        .iter()
        .filter(|n| !n.slide)
        .map(|n| InNote { midi: n.p.or_else(|| roots.get(&n.ch).copied()).unwrap_or(60), step: n.step, len: n.len })
        .collect();
    if notes.is_empty() {
        return Err(format!("the pattern {} has no notes to export", pat.name));
    }
    // the pattern's fitted length (beats) travels too: trailing silent measures survive
    let score = notation::notate(&notes, pat.bar, pat.len * 4.0, p.key, p.scale);
    let title = app
        .engine()
        .state()
        .path
        .as_deref()
        .and_then(|s| Path::new(s).file_stem().map(|x| x.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "StinStudio".into());
    let bytes = musicxml::write(&score, Some(&title), &pat.name, Some(p.bpm));
    if let Some(d) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(&out, bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(json!({
        "out": out.display().to_string(),
        "what": pat.name,
        "measures": score.measures.len(),
        "notes": score.events.iter().filter(|e| !e.rest).count(),
        "dropped": score.dropped,
        "quantized": score.quantized,
        "bpm": p.bpm,
    }))
}

/// `staff_view {pattern, ch, layout?}`: the selected channel's played notes as a notation
/// layout (the Piano Roll's Score view). A pure read — no op, no undo step — so the view
/// can recompute on every edit. `layout` picks the staff split: "grand" (the default, C4),
/// "treble" or "bass" put every note on one staff.
pub fn staff_view(app: &dyn Host, a: &Value) -> R<Value> {
    let p = app.engine().project();
    let pid = arg(a, "pattern").and_then(as_index).ok_or("`pattern` is required")?;
    let ch = arg(a, "ch").and_then(as_index).ok_or("`ch` is required")?;
    let layout = arg(a, "layout").and_then(Value::as_str).unwrap_or("grand");
    let split: u8 = match layout {
        "grand" => notation::STAFF_SPLIT_MIDI,
        "treble" => 0,
        "bass" => 128,
        other => return Err(format!("unknown layout {other:?} (grand, treble or bass)")),
    };
    let pat = p.patterns.iter().find(|x| x.id == pid).ok_or(format!("no pattern {pid}"))?;
    if p.channel(ch).is_none() {
        return Err(format!("no channel {ch}"));
    }
    // the same notes a MIDI export of this channel writes: played (loops expanded, mutes
    // left out), a slide note has no sound of its own, step notes sound at the root
    let roots: std::collections::HashMap<Id, u8> = p.channels.iter().map(|c| (c.id, c.root)).collect();
    let notes: Vec<InNote> = wave_engine::model::played_notes(pat)
        .iter()
        .filter(|n| n.ch == ch && !n.slide)
        .map(|n| InNote { midi: n.p.or_else(|| roots.get(&n.ch).copied()).unwrap_or(60), step: n.step, len: n.len })
        .collect();
    let score = notation::notate_split(&notes, pat.bar, pat.len * 4.0, p.key, p.scale, split);
    Ok(json!({
        "pattern": pid, "ch": ch, "layout": layout,
        "score": score,
        "dropped": score.dropped, "quantized": score.quantized,
    }))
}

#[cfg(test)]
#[path = "score_actions_tests.rs"]
mod tests;
