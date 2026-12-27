//! Harmonize through the shared action (`harmonize_actions.rs`), the way every transport
//! reaches it: the Tauri command hands the payload directly, the browser transport sends the
//! UI's `{ args: … }` envelope — both shapes plan the same melody.

use serde_json::{json, Value};

use crate::headless::Files;
use wave_cli::Files as _;

fn seed() -> (Box<dyn wave_cli::Doc>, u64, u64) {
    let doc = Files.create("empty").unwrap();
    // a keys channel and its melody: C4 E4 G4 C5, a beat each
    let ch = 5001u64;
    let pat = 5002u64;
    let notes: Vec<Value> = [60u64, 64, 67, 72]
        .iter()
        .enumerate()
        .map(|(i, p)| json!({ "ch": ch, "step": 4 * i as u64, "len": 4u64, "p": p, "v": 0.9 }))
        .collect();
    doc.call("apply", &json!({ "ops": [
        { "op": "putChannel", "channel": { "id": ch, "name": "Melody", "color": "#e0a3da", "kind": "keys", "keys": { "instrument": "grand-piano" }, "vol": 0.7937, "pan": 0, "mute": false, "solo": false, "insert": null, "root": 60 } },
        { "op": "putPattern", "pattern": { "id": pat, "name": "Melody", "color": "#e0a3da", "len": 16.0, "bar": 4.0, "notes": notes } },
    ] }), None).unwrap();
    (doc, pat, ch)
}

fn romans(v: &Value) -> Vec<String> {
    v["alternatives"][0]["chords"].as_array().unwrap().iter().map(|c| c["roman"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn the_browser_args_envelope_plans_like_the_direct_payload() {
    let (doc, pat, ch) = seed();
    // the browser transport's shape: the whole payload inside an `args` object
    let enveloped = doc
        .call(
            "harmonize_plan",
            &json!({ "args": { "pattern": pat, "channel": ch, "keyChoice": { "kind": "pick", "root": 0, "minor": false } } }),
            None,
        )
        .unwrap();
    // the app's shape: the payload at the top level
    let direct = doc
        .call("harmonize_plan", &json!({ "pattern": pat, "channel": ch, "keyChoice": { "kind": "pick", "root": 0, "minor": false } }), None)
        .unwrap();
    assert_eq!(enveloped, direct, "both transports parse the same plan");
    assert!(!romans(&enveloped).is_empty(), "a plan came back: {enveloped:#}");
    assert!(!enveloped["alternatives"][0]["notes"].as_array().unwrap().is_empty());
    assert_eq!(enveloped["root"], 0);
    assert_eq!(enveloped["minor"], false);
}

#[test]
fn a_melody_without_notes_refuses_truthfully_through_the_envelope() {
    let (doc, _pat, _ch) = seed();
    let empty = 5003u64;
    doc.call(
        "apply",
        &json!({ "ops": [
        { "op": "putPattern", "pattern": { "id": empty, "name": "Empty", "color": "#e0a3da", "len": 16.0, "bar": 4.0, "notes": [] } },
    ] }),
        None,
    )
    .unwrap();
    let e = doc.call("harmonize_plan", &json!({ "args": { "pattern": empty, "channel": 5001 } }), None).unwrap_err();
    assert!(e.contains("melody notes"), "got {e}");
}

/// The channel id the dialog would allocate for a pattern's first harmonization.
const HARM_CH: u64 = 5004;

/// The apply the dialog performs. Like the dialog's own channel selection, the destination is
/// looked up from the project — the channel marked `harmonyOf` with the melody pattern — and
/// only a fresh apply creates one (the id the dialog would allocate). Returns the channel used.
fn apply_like_the_dialog(doc: &dyn wave_cli::Doc, pat: u64, melody_ch: u64) -> u64 {
    let channels = doc.call("channels", &json!({}), None).unwrap().as_array().unwrap().clone();
    let harm_ch = channels.iter().find(|c| c["harmonyOf"].as_u64() == Some(pat)).and_then(|c| c["id"].as_u64()).unwrap_or(HARM_CH);
    let plan = doc
        .call(
            "harmonize_plan",
            &json!({ "pattern": pat, "channel": melody_ch, "keyChoice": { "kind": "pick", "root": 0, "minor": false } }),
            None,
        )
        .unwrap();
    let chords: Vec<Value> = plan["alternatives"][0]["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| json!({ "ch": harm_ch, "step": n["step"], "len": n["len"], "p": n["key"], "v": n["v"] }))
        .collect();
    let melody: Vec<Value> = json!([
        { "ch": melody_ch, "step": 0, "len": 4, "p": 60, "v": 0.9 },
        { "ch": melody_ch, "step": 4, "len": 4, "p": 64, "v": 0.9 },
        { "ch": melody_ch, "step": 8, "len": 4, "p": 67, "v": 0.9 },
        { "ch": melody_ch, "step": 12, "len": 4, "p": 72, "v": 0.9 }
    ])
    .as_array()
    .unwrap()
    .clone();
    let mut all_notes = melody;
    all_notes.extend(chords);
    let fresh = channels.iter().all(|c| c["harmonyOf"].as_u64() != Some(pat));
    let mut ops = vec![json!({
        "op": "putPattern", "pattern": { "id": pat, "name": "Melody", "color": "#e0a3da", "len": 16.0, "bar": 4.0, "notes": all_notes }
    })];
    if fresh {
        ops.insert(0, json!({
            "op": "putChannel", "channel": { "id": harm_ch, "name": "Chords", "color": "#eba9cf", "kind": "keys", "keys": { "instrument": "grand-piano" }, "vol": 0.7937, "pan": 0, "mute": false, "solo": false, "insert": 0, "root": 60, "harmonyOf": pat }
        }));
    }
    doc.call("apply", &json!({ "ops": ops }), None).unwrap();
    harm_ch
}

/// The association and the reuse are facts of the project: they survive first save, reload and
/// Save As, and a re-apply on any of them replaces the same channel instead of stacking one.
#[test]
fn the_harmony_channel_survives_save_reload_save_as_and_is_reused() {
    let files = Files;
    let (doc, pat, melody_ch) = seed();
    let dir = std::env::temp_dir().join(format!("harmonize-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let saved = dir.join("first.synkopa");
    let save_as = dir.join("renamed.synkopa");

    let channels = |d: &dyn wave_cli::Doc| -> Vec<Value> { d.call("channels", &json!({}), None).unwrap().as_array().unwrap().clone() };
    let chord_count = |d: &dyn wave_cli::Doc, id: u64| -> usize {
        channels(d).iter().find(|c| c["id"].as_u64() == Some(id)).map(|c| c["notes"].as_u64().unwrap_or(0) as usize).unwrap_or(0)
    };
    let harmony_channel =
        |d: &dyn wave_cli::Doc| -> Option<Value> { channels(d).iter().find(|c| c["harmonyOf"].as_u64() == Some(pat)).cloned() };
    let reapply = |d: &dyn wave_cli::Doc| {
        let before = channels(d).len();
        let harm_ch = apply_like_the_dialog(d, pat, melody_ch);
        assert_eq!(channels(d).len(), before, "no second Harmony channel is created");
        assert_eq!(channels(d).iter().filter(|c| c["harmonyOf"].as_u64() == Some(pat)).count(), 1, "exactly one harmony channel");
        assert_eq!(harmony_channel(d).unwrap()["id"].as_u64(), Some(harm_ch), "the looked-up channel is the one reused");
        assert!(chord_count(d, harm_ch) > 0, "the chords are on it");
        assert_eq!(chord_count(d, melody_ch), 4, "the melody is untouched");
    };

    let harm_ch = apply_like_the_dialog(&*doc, pat, melody_ch);
    assert_eq!(harm_ch, HARM_CH);
    assert_eq!(harmony_channel(&*doc).unwrap()["harmonyOf"].as_u64(), Some(pat));

    // first save, reload: the mark and the chords come back with the file
    doc.save(&saved).unwrap();
    let (reloaded, warnings) = files.open(&saved).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(harmony_channel(&*reloaded).unwrap()["harmonyOf"].as_u64(), Some(pat));
    assert_eq!(chord_count(&*reloaded, harm_ch), chord_count(&*doc, harm_ch));
    reapply(&*reloaded);

    // Save As (the reloaded project under a new name): nothing is path-dependent
    reloaded.save(&save_as).unwrap();
    let (moved, warnings) = files.open(&save_as).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(harmony_channel(&*moved).unwrap()["harmonyOf"].as_u64(), Some(pat));
    reapply(&*moved);

    std::fs::remove_dir_all(&dir).ok();
}

/// Auto chords through the shared action: the seeded melody placed on the Playlist at bar 2 is
/// planned from the range, its beats counting from the range start; an empty range refuses.
#[test]
fn auto_chords_plan_what_the_playlist_plays_in_a_range() {
    let (doc, pat, _ch) = seed();
    doc.call(
        "apply",
        &json!({ "ops": [{ "op": "putClips", "clips": [
        { "id": 6002, "track": 0, "start": 4.0, "len": 16.0, "offset": 0.0, "kind": "pat", "ref": pat, "muted": false, "gain": 0.0 }
    ] }] }),
        None,
    )
    .unwrap();
    let args = json!({ "from": 4.0, "to": 20.0, "keyChoice": { "kind": "pick", "root": 0, "minor": false } });
    let plan = doc.call("harmonize_song", &json!({ "args": args.clone() }), None).unwrap();
    assert_eq!(plan, doc.call("harmonize_song", &args, None).unwrap(), "both transports parse the same plan");
    assert_eq!(romans(&plan).first().map(String::as_str), Some("I"), "{plan:#}");
    assert_eq!(plan["alternatives"][0]["chords"][0]["start"], 0.0);
    let err = doc.call("harmonize_song", &json!({ "from": 64.0, "to": 80.0 }), None).unwrap_err();
    assert!(err.to_string().contains("nothing melodic"), "{err}");
}
