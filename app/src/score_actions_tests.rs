//! MusicXML through the shared actions, as the app and `stinstudio --project FILE musicxml …`
//! use them: inspect, import (a new pattern with a Keys channel per part, key/meter/tempo
//! adoption, one part into a channel), export of one pattern, and an import → export round
//! trip that keeps every note.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use wave_cli::Files as _;
use wave_engine::musicxml;
use wave_engine::notation::{self, InNote};

use crate::headless::Files;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("wave-musicxml-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn n(midi: u8, step: f32, len: f32) -> InNote {
    InNote { midi, step, len }
}

/// A 4/4 sketch written with our own writer: a melody over a held chord, two staves, 97 BPM.
fn score_file(d: &Path) -> (PathBuf, Vec<InNote>) {
    let melody = [n(72, 0.0, 4.0), n(71, 4.0, 2.0), n(67, 6.0, 2.0), n(69, 8.0, 4.0), n(72, 12.0, 4.0)];
    let chords = [n(48, 0.0, 16.0), n(55, 0.0, 16.0), n(60, 8.0, 8.0), n(64, 8.0, 8.0)];
    let notes: Vec<InNote> = melody.iter().chain(chords.iter()).copied().collect();
    let score = notation::notate(&notes, 4.0, 16.0, Some(0), 1);
    let path = d.join("sketch.musicxml");
    std::fs::write(&path, musicxml::write(&score, Some("Sketch"), "Piano", Some(97.0))).unwrap();
    (path, notes)
}

fn call(doc: &dyn wave_cli::Doc, cmd: &str, a: Value) -> Value {
    doc.call(cmd, &a, None).unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

/// The pattern's notes as the export writes them: `(midi, start_units, len_units)`.
fn exported_notes(d: &Path, doc: &dyn wave_cli::Doc, pid: u64) -> Vec<(u8, u32, u32)> {
    let out = d.join("back.musicxml");
    call(doc, "musicxml_export", json!({ "out": out, "pattern": pid }));
    let f = musicxml::parse(&std::fs::read(&out).unwrap()).unwrap();
    let raw: Vec<musicxml::XmlNote> = f.parts[0].measures.iter().flat_map(|m| m.notes.iter().copied()).collect();
    let mut got: Vec<(u8, u32, u32)> =
        musicxml::join_ties(&raw).iter().filter(|n| !n.rest).map(|n| (n.midi.unwrap(), n.start, n.len)).collect();
    got.sort_by_key(|x| (x.1, x.0));
    got
}

#[test]
fn inspect_reports_parts_signature_and_tempo() {
    let d = tmp("inspect");
    let (path, notes) = score_file(&d);
    let doc = Files.create("empty").unwrap();
    let r = call(&*doc, "musicxml_inspect", json!({ "path": path }));
    assert_eq!(r["num"], 4);
    assert_eq!(r["den"], 4);
    assert_eq!(r["fifths"], 0);
    assert_eq!(r["tempoPoints"][0]["bpm"], 97.0);
    let parts = r["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 1, "the grand staff is one part");
    assert_eq!(parts[0]["staves"], 2);
    assert_eq!(parts[0]["notes"], notes.len());
    assert!(!doc.dirty(), "inspecting is not an edit");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn import_makes_a_pattern_and_the_export_round_trips_it() {
    let d = tmp("roundtrip");
    let (path, notes) = score_file(&d);
    let doc = Files.create("empty").unwrap();
    let r = call(&*doc, "musicxml_import", json!({ "path": path, "setTempo": true }));
    assert_eq!(r["tempoSet"], true);
    assert_eq!(r["bar"], 4.0);
    assert_eq!(r["beat"], 0.0);
    // the clip and the pattern agree in beats: the sketch is one bar, not sixteen beats
    assert_eq!(r["len"], 4.0, "the clip is sized in beats");
    assert_eq!(r["channelIds"].as_array().unwrap().len(), 1, "one Keys channel for the one part");
    // the project took the score's tempo (the score opens at beat 0, placed at beat 0)
    let ctx = call(&*doc, "context", json!({ "full": true }));
    let bpm = ctx["bpm"].as_f64().or(ctx["project"]["bpm"].as_f64()).unwrap_or(0.0);
    assert!((bpm - 97.0).abs() < 0.01, "{bpm}");

    // the pattern exported back gives the same notes: keys, positions, lengths
    let pid = r["patternId"].as_u64().unwrap();
    let got = exported_notes(&d, &*doc, pid);
    let mut want: Vec<(u8, u32, u32)> =
        notes.iter().map(|n| (n.midi, (n.step as f64 * 12.0) as u32, (n.len as f64 * 12.0) as u32)).collect();
    want.sort_by_key(|x| (x.1, x.0));
    assert_eq!(got, want, "every note back as it went in");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn the_pattern_takes_the_scores_meter_without_the_tempo_opt_in() {
    // A user's 3/4 MuseScore export: the pitches and lengths land, and the pattern's own
    // meter must follow the score even with the tempo opt-in left off — the default —
    // or every barline draws a beat short.
    let d = tmp("meter");
    let notes: Vec<InNote> = [n(72, 0.0, 3.0), n(71, 3.0, 3.0), n(69, 6.0, 3.0), n(67, 9.0, 3.0)].to_vec();
    let score = notation::notate(&notes, 3.0, 12.0, Some(0), 1);
    let path = d.join("waltz.musicxml");
    std::fs::write(&path, musicxml::write(&score, Some("Waltz"), "Piano", None)).unwrap();
    let doc = Files.create("empty").unwrap();
    // no setTempo: the import dialog's default
    let r = call(&*doc, "musicxml_import", json!({ "path": path }));
    assert_eq!(r["bar"], 3.0, "the pattern keeps the score's 3/4 without the tempo opt-in");
    assert_eq!(r["tempoSet"], false, "the project timeline is untouched");
    // the round trip: the pattern exported back is a 3/4 score
    let pid = r["patternId"].as_u64().unwrap();
    let out = d.join("back.musicxml");
    call(&*doc, "musicxml_export", json!({ "out": out, "pattern": pid }));
    let f = musicxml::parse(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!((f.parts[0].measures[0].num, f.parts[0].measures[0].den), (3, 4), "the meter round trips");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_score_placed_later_keeps_the_project_tempo_until_it_starts() {
    let d = tmp("placement");
    let (path, _) = score_file(&d);
    let doc = Files.create("empty").unwrap();
    let r = call(&*doc, "musicxml_import", json!({ "path": path, "setTempo": true, "beat": 16 }));
    assert_eq!(r["tempoSet"], true);
    // the score opens at 97 but starts at beat 16: beats 0–16 keep the project's tempo
    let ctx = call(&*doc, "context", json!({ "full": true }));
    let bpm = ctx["bpm"].as_f64().or(ctx["project"]["bpm"].as_f64()).unwrap_or(0.0);
    assert!((bpm - 128.0).abs() < 0.01, "base tempo untouched, got {bpm}");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn key_and_meter_travel_with_the_notes_when_adopted() {
    let d = tmp("adopt");
    // an Eb-major 7/8 score: three held notes, one measure
    let notes = [n(63, 0.0, 4.0), n(65, 4.0, 3.0), n(67, 7.0, 7.0)];
    let score = notation::notate(&notes, 3.5, 14.0, Some(3), 1);
    let path = d.join("adopt.musicxml");
    std::fs::write(&path, musicxml::write(&score, None, "Piano", None)).unwrap();
    let doc = Files.create("empty").unwrap();
    let r = call(&*doc, "musicxml_import", json!({ "path": path, "setTempo": true }));
    assert_eq!(r["bar"], 3.5, "the pattern inherits the score's meter");
    // the export reads the key back: the project key Eb major writes fifths -3
    let pid = r["patternId"].as_u64().unwrap();
    let out = d.join("back.musicxml");
    call(&*doc, "musicxml_export", json!({ "out": out, "pattern": pid }));
    let f = musicxml::parse(&std::fs::read(&out).unwrap()).unwrap();
    let m = &f.parts[0].measures[0];
    assert_eq!((m.num, m.den, m.fifths, m.mode.as_deref()), (7, 8, -3, Some("major")));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_part_goes_into_a_channel_adding_or_replacing() {
    let d = tmp("into");
    let (path, notes) = score_file(&d);
    let doc = Files.create("sketch").unwrap();
    let chans = call(&*doc, "channels", json!({}));
    let ch = chans.as_array().unwrap()[0]["id"].as_u64().unwrap();
    let into = |replace: bool| {
        call(&*doc, "musicxml_import", json!({ "path": path, "parts": [0], "into": { "pattern": 1, "ch": ch, "replace": replace } }))
    };
    assert_eq!(into(true)["notes"], notes.len());
    assert_eq!(into(false)["notes"], notes.len(), "without replace it adds");
    assert_eq!(into(true)["notes"], notes.len(), "replace takes the channel back to the part alone");
    assert!(doc.dirty());
    std::fs::remove_dir_all(&d).ok();
}

/// The notated events (notes only) of a `staff_view` reply.
fn sounding(v: &Value) -> Vec<&Value> {
    v["score"]["events"].as_array().unwrap().iter().filter(|e| e["rest"].as_bool() == Some(false)).collect()
}

#[test]
fn staff_view_lays_out_one_channel_and_is_a_read() {
    let d = tmp("staffview");
    let (path, notes) = score_file(&d);
    let doc = Files.create("empty").unwrap();
    let r = call(&*doc, "musicxml_import", json!({ "path": path }));
    let pid = r["patternId"].as_u64().unwrap();
    let ch = r["channelIds"][0].as_u64().unwrap();
    let view = |layout: &str| call(&*doc, "staff_view", json!({ "pattern": pid, "ch": ch, "layout": layout }));
    // grand staff: the melody and the C4+ chord halves read on staff 1, the low chord on 2
    // (events are ordered by measure, staff, voice, onset — the two staves come out grouped)
    let grand = view("grand");
    assert_eq!(grand["pattern"], pid);
    assert_eq!(grand["ch"], ch);
    assert_eq!(sounding(&grand).len(), notes.len(), "every played note notated once");
    let mut staves: Vec<u8> = sounding(&grand).iter().map(|e| e["staff"].as_u64().unwrap() as u8).collect();
    staves.sort();
    assert_eq!(staves, [1, 1, 1, 1, 1, 1, 1, 2, 2]);
    // the single-staff layouts move every notated event onto the one staff; the held chord
    // under the melody then overflows the two-voice limit, so one merge is reported honestly
    let treble = view("treble");
    assert!(treble["score"]["events"].as_array().unwrap().iter().all(|e| e["staff"] == 1), "no bass staff exists");
    assert_eq!(sounding(&treble).len() + treble["dropped"].as_u64().unwrap() as usize, notes.len());
    assert_eq!(treble["dropped"], 1);
    let bass = view("bass");
    assert!(bass["score"]["events"].as_array().unwrap().iter().all(|e| e["staff"] == 2), "no treble staff exists");
    let rev_before = doc.revision();
    view("grand");
    assert_eq!(doc.revision(), rev_before, "the staff view is a read: no undo step");
    assert!(doc.call("staff_view", &json!({ "pattern": pid, "ch": ch, "layout": "alto" }), None).is_err());
    assert!(doc.call("staff_view", &json!({ "pattern": pid, "ch": 999_999 }), None).is_err());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn errors_name_what_is_missing() {
    let d = tmp("errs");
    let (path, _) = score_file(&d);
    let doc = Files.create("empty").unwrap();
    assert!(doc.call("musicxml_export", &json!({ "out": d.join("x.musicxml") }), None).is_err(), "a pattern is required");
    assert!(doc.call("musicxml_export", &json!({ "out": d.join("x.musicxml"), "pattern": 999_999 }), None).is_err());
    assert!(doc.call("musicxml_import", &json!({ "path": path, "into": { "pattern": 1 } }), None).is_err(), "into needs a channel");
    // a compressed archive refuses with the message that says what to do
    let bad = d.join("pack.musicxml");
    std::fs::write(&bad, b"PK\x03\x04 not really a zip").unwrap();
    let e = doc.call("musicxml_inspect", &json!({ "path": bad }), None).unwrap_err();
    assert!(e.contains(".mxl"), "{e}");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn replacing_a_channel_clears_its_loop_and_its_loop_mode() {
    let d = tmp("loopclear");
    let (path, notes) = score_file(&d);
    let doc = Files.create("sketch").unwrap();
    let chans = call(&*doc, "channels", json!({}));
    let ch = chans.as_array().unwrap()[0]["id"].as_u64().unwrap();
    let project = |doc: &dyn wave_cli::Doc| {
        let c = call(doc, "context", json!({ "full": true }));
        if c["project"].is_object() {
            c["project"].clone()
        } else {
            c
        }
    };
    // give the destination channel an automatic beat loop on pattern 1
    let mut pat = project(&*doc)["patterns"][0].clone();
    pat["channelLoopModes"][ch.to_string()] = json!("beat");
    call(&*doc, "apply", json!({ "ops": [{ "op": "putPattern", "pattern": pat }] }));
    let seeded = project(&*doc)["patterns"][0]["channelLoopModes"].clone();
    assert!(seeded.as_object().map(|m| !m.is_empty()).unwrap_or(false), "the loop mode seeds: {seeded}");

    let r = call(&*doc, "musicxml_import", json!({ "path": path, "parts": [0], "into": { "pattern": 1, "ch": ch, "replace": true } }));
    assert_eq!(r["notes"], notes.len());
    // replace clears the loop AND its automatic mode: putPattern's fit would otherwise
    // re-derive the loop from the mode and the imported notes would sit unplayed
    let pat2 = project(&*doc)["patterns"][0].clone();
    assert!(
        pat2["channelLoopModes"].as_object().map(|m| m.is_empty()).unwrap_or(true),
        "the automatic mode goes: {}",
        pat2["channelLoopModes"]
    );
    assert!(
        pat2["channelLoops"].as_object().map(|m| !m.contains_key(ch.to_string().as_str())).unwrap_or(true),
        "the loop goes: {}",
        pat2["channelLoops"]
    );
    std::fs::remove_dir_all(&d).ok();
}
