//! The CLI verb layer on its own: every `stinstudio` verb builds the JSON request its action
//! answers. A spy `Doc` records what each verb sends, so the marshalling — flag names, id
//! parsing, defaults, and the usage errors that must not silently skip a flag — is pinned
//! without an app running.

use super::*;

fn args(s: &[&str]) -> Args {
    Args::parse(s.iter().map(|x| x.to_string()).collect())
}

/// Records the last (command, args) pair the verb layer sent.
struct Spy {
    last: std::cell::RefCell<Option<(String, Value)>>,
}

impl Spy {
    fn new() -> Self {
        Self { last: std::cell::RefCell::new(None) }
    }
    fn sent(&self) -> (String, Value) {
        self.last.borrow().clone().unwrap()
    }
}

impl Doc for Spy {
    fn call(&self, command: &str, args: &Value, _: Option<u64>) -> Result<Value, String> {
        *self.last.borrow_mut() = Some((command.to_string(), args.clone()));
        Ok(json!({}))
    }
    fn revision(&self) -> u64 {
        1
    }
    fn dirty(&self) -> bool {
        false
    }
    fn save(&self, _: &Path) -> Result<(), String> {
        Ok(())
    }
}

fn cx<'a>(spy: &'a dyn Doc) -> Cx<'a> {
    Cx { doc: Some(spy) }
}

fn sent_for(argv: &[&str]) -> (String, Value) {
    let spy = Spy::new();
    run(&cx(&spy), argv[0], &args(argv)).expect("the verb runs");
    spy.sent()
}

fn usage_of(argv: &[&str]) -> String {
    match run(&cx(&Spy::new()), argv[0], &args(argv)) {
        Err(Fail::Usage(m)) => m,
        other => panic!("expected a usage error, got {other:?}"),
    }
}

#[test]
fn chord_audition_flags_and_stop_reach_the_running_app() {
    let (cmd, a) = sent_for(&[
        "chords",
        "--clip",
        "9007199254740993",
        "--play",
        "--loop",
        "2",
        "--channel",
        "10",
        "--mix",
        "chords",
        "--structure",
        "--simple",
        "--once",
    ]);
    assert_eq!(cmd, "chords_audition");
    assert_eq!(
        a,
        json!({
            "clipId": 9007199254740993_u64, "loop": 2, "channel": 10, "from": null, "to": null,
            "mix": "chords", "structure": true, "detail": "simple", "once": true, "chord": null,
        })
    );
    let (_, a) = sent_for(&["chords", "--clip", "8", "--play", "--from", "3.25", "--to", "5"]);
    assert_eq!(a["mix"], "both");
    assert_eq!(a["from"], 3.25);
    assert_eq!(a["to"], 5.0);
    let (_, a) = sent_for(&["chords", "--clip", "8", "--play", "--loop", "2", "--chord", "1"]);
    assert_eq!(a["loop"], 2);
    assert_eq!(a["chord"], 1);
    assert_eq!(a["mix"], "chords");
    assert_eq!(a["once"], true);
    assert_eq!(sent_for(&["preview-stop"]), ("preview_stop".into(), json!({})));
    assert!(usage_of(&["chords", "--clip", "8", "--play", "--mix", "dry"]).contains("--mix"));
    assert!(usage_of(&["chords", "--clip", "8", "--play", "--from", "3"]).contains("pair"));
}

#[test]
fn analyze_apply_and_bpm_build_their_requests() {
    // analyze: --clip and --exclude-fx travel as ids, absent as null
    let (c, v) = sent_for(&["analyze", "--clip", "5", "--exclude-fx", "2"]);
    assert_eq!(c, "music_analyze");
    assert_eq!(v, json!({ "clipId": 5, "excludeFx": 2 }));
    let (_, v) = sent_for(&["analyze"]);
    assert_eq!(v, json!({ "clipId": null, "excludeFx": null }));
    // apply: a JSON array, an object with ops, a bare object, and the refusals
    let (c, v) = sent_for(&["apply", "--json", r#"[{"op":"setBpm","bpm":90}]"#]);
    assert_eq!(c, "apply");
    assert_eq!(v, json!({ "ops": [{ "op": "setBpm", "bpm": 90 }] }));
    let (_, v) = sent_for(&["apply", "--json", r#"{"ops":[{"op":"x"}]}"#]);
    assert_eq!(v, json!({ "ops": [{ "op": "x" }] }));
    let (_, v) = sent_for(&["apply", "--json", r#"{"op":"x"}"#]);
    assert_eq!(v, json!({ "ops": [{ "op": "x" }] }), "a single op object is wrapped");
    assert_eq!(usage_of(&["apply"]), "apply needs --file ops.json or --json '[...]'");
    assert!(usage_of(&["apply", "--json", "{not json"]).contains("not valid JSON"));
    // bpm: the value is the op's, a non-number is a usage error
    let (c, v) = sent_for(&["bpm", "140"]);
    assert_eq!((c, v), ("apply".into(), json!({ "ops": [{ "op": "setBpm", "bpm": 140.0 }] })));
    assert_eq!(usage_of(&["bpm"]), "bpm <value>");
}

#[test]
fn routing_and_fx_verbs_demand_the_ids_they_need() {
    let (c, v) = sent_for(&["route", "--from", "1", "--to", "2", "--gain", "-3", "--only"]);
    assert_eq!(c, "route");
    assert_eq!(v, json!({ "from": 1, "to": 2, "gain": -3.0, "only": true }));
    let (c, v) = sent_for(&["unroute", "--from", "1", "--to", "2"]);
    assert_eq!((c, v), ("unroute".into(), json!({ "from": 1, "to": 2 })));
    let (c, v) = sent_for(&["sidechain", "--fx", "3", "--from", "1", "--off"]);
    assert_eq!(c, "sidechain");
    assert_eq!(v, json!({ "fxId": 3, "from": 1, "to": null, "off": true, "label": "Sidechain" }), "the verb layer defaults the undo label");
    let (c, v) = sent_for(&["add-fx", "--insert", "1", "--type", "delay", "--preset", "2"]);
    assert_eq!(c, "add_fx");
    assert_eq!(v, json!({ "insertId": 1, "type": "delay", "preset": 2.0 }));
    let (c, v) = sent_for(&["set-param", "--fx", "5", "--param", "mix", "--value", "80"]);
    assert_eq!(c, "set_param");
    assert_eq!(v, json!({ "fxId": 5, "param": "mix", "value": 80.0 }));
    let (c, v) = sent_for(&["preset", "--fx", "5", "--index", "3"]);
    assert_eq!((c, v), ("load_preset".into(), json!({ "fxId": 5, "index": 3 })));
    // each missing id is a usage error, not a silent default
    for bad in [
        vec!["route", "--to", "2"],
        vec!["route", "--from", "1"],
        vec!["unroute", "--from", "1"],
        vec!["add-fx", "--type", "delay"],
        vec!["set-param", "--param", "mix", "--value", "1"],
        vec!["set-param", "--fx", "5", "--value", "1"],
        vec!["preset", "--fx", "5"],
    ] {
        assert!(!usage_of(&bad).is_empty(), "{bad:?}");
    }
}

#[test]
fn channels_args_marshall_every_kind_of_channel_edit() {
    let (c, v) = sent_for(&["channels", "--add", "kick-808"]);
    assert_eq!(c, "channels");
    assert_eq!(v, json!({ "add": "kick-808" }));
    let (_, v) = sent_for(&["channels", "--sample", "7", "--remove", "Kick", "--ch", "3", "--group", "Drums", "--value", "-3"]);
    assert_eq!(v, json!({ "sample": 7, "remove": "Kick", "ch": 3, "group": "Drums", "value": -3.0 }));
    let (_, v) = sent_for(&["channels", "--keys", "--musicbox"]);
    assert_eq!(v, json!({ "keys": true, "musicbox": true }));
    // a switch with a value and the bare form both arrive
    let (_, v) = sent_for(&["channels", "--synth"]);
    assert_eq!(v, json!({ "synth": "" }));
    let (_, v) = sent_for(&["channels", "--synth", "Saw", "--hybrid"]);
    assert_eq!(v, json!({ "synth": "Saw", "hybrid": "" }));
    let (_, v) = sent_for(&["channels", "--ch", "Bass", "--instrument", "wurlitzer", "--articulation", "Fall"]);
    assert_eq!(v["ch"], json!("Bass"), "a name travels as a name");
    assert_eq!(v["instrument"], json!("wurlitzer"));
    assert_eq!(v["articulation"], json!("Fall"));
    let (_, v) = sent_for(&["channels", "--remove", "12"]);
    assert_eq!(v["remove"], json!(12), "a whole number travels as an id");
    // a bad number is a usage error, not a truncation
    assert!(!usage_of(&["channels", "--sample", "x"]).is_empty(), "a bad sample id is a usage error");
    // with --ch, a Hybrid's sample layer takes a source's name or `none`
    let (_, v) = sent_for(&["channels", "--ch", "Pad", "--sample", "my loop"]);
    assert_eq!(v["sample"], "my loop");
    let (_, v) = sent_for(&["channels", "--ch", "Pad", "--sample", "none"]);
    assert_eq!(v["sample"], "none");
}

#[test]
fn session_verbs_send_their_commands() {
    assert_eq!(sent_for(&["session", "launch", "--clip", "300"]), ("session_launch".into(), json!({ "clipId": 300 })));
    assert_eq!(sent_for(&["session", "launch-scene", "--scene", "201"]), ("session_launch_scene".into(), json!({ "sceneId": 201 })));
    // --track is the Playlist's number (Track 1 = 1); the engine's index is one less
    assert_eq!(sent_for(&["session", "stop", "--track", "2"]), ("session_stop".into(), json!({ "track": 1 })));
    assert_eq!(sent_for(&["session", "bounce", "--clip", "300"]), ("bounce_slot".into(), json!({ "clipId": 300 })));
    assert_eq!(sent_for(&["session", "stop-all"]).0, "session_stop_all");
    assert_eq!(sent_for(&["session", "back"]).0, "session_back_to_arrangement");
    assert_eq!(sent_for(&["session", "quantize", "twoBars"]), ("session_quantize".into(), json!({ "quantize": "twoBars" })));
    assert!(usage_of(&["session", "launch"]).contains("--clip"));
    assert!(usage_of(&["session", "stop"]).contains("--track"));
    assert!(!usage_of(&["session", "dance"]).is_empty());
    assert!(!usage_of(&["session"]).is_empty());
}

#[test]
fn markers_args_keep_names_and_ids_apart() {
    let (c, v) = sent_for(&["markers", "--add", "Hook", "--at", "8"]);
    assert_eq!(c, "markers");
    assert_eq!(v, json!({ "add": "Hook", "at": 8.0 }));
    let (_, v) = sent_for(&["markers", "--marker", "3", "--name", "Intro", "--bar", "9"]);
    assert_eq!(v, json!({ "marker": 3, "name": "Intro", "bar": 9.0 }));
    let (_, v) = sent_for(&["markers", "--marker", "Hook", "--color", "#e0a3da"]);
    assert_eq!(v, json!({ "marker": "Hook", "color": "#e0a3da" }));
    let (_, v) = sent_for(&["markers", "--remove", "Hook", "--loop", "12"]);
    assert_eq!(v, json!({ "remove": "Hook", "loop": 12 }));
}

#[test]
fn grooves_args_reach_the_pool_command() {
    assert_eq!(sent_for(&["grooves"]), ("grooves".into(), json!({})));
    let (_, v) = sent_for(&["grooves", "--extract-clip", "12", "--bars", "1", "--base", "eighth", "--pattern", "3", "--timing", "80"]);
    assert_eq!(v, json!({ "extractClip": 12, "bars": 1, "base": "eighth", "pattern": 3, "timing": 80.0 }));
    let (_, v) = sent_for(&["grooves", "--pattern", "3", "--groove", "Lazy", "--velocity", "-50"]);
    assert_eq!(v, json!({ "pattern": 3, "groove": "Lazy", "velocity": -50.0 }));
    let (_, v) = sent_for(&["grooves", "--remove", "7", "--amount", "120"]);
    assert_eq!(v, json!({ "remove": 7, "amount": 120.0 }));
}

#[test]
fn pattern_edit_sends_new_clear_and_the_step_args() {
    let (c, v) = sent_for(&["pattern", "--new", "--name", "Drop", "--color", "#fff", "--bars", "2", "--swing", "12"]);
    assert_eq!(c, "pattern");
    assert_eq!(v["new"], json!(true));
    assert_eq!(v["name"], json!("Drop"));
    assert_eq!(v["color"], json!("#fff"));
    assert_eq!(v["bars"], json!(2.0));
    assert_eq!(v["swing"], json!(12.0));
    let (_, v) = sent_for(&["pattern", "--id", "1", "--ch", "Kick", "--steps", "x... x...", "--vel", "0.5"]);
    assert_eq!(v["steps"], json!("x... x..."));
    assert_eq!(v["vel"], json!(0.5));
    assert_eq!(v["ch"], json!("Kick"));
    let (_, v) = sent_for(&["pattern", "--id", "1", "--clear"]);
    assert_eq!(v["clear"], json!(true));
    let (_, v) = sent_for(&["pattern", "--id", "1", "--ch", "7", "--notes", r#"[{"step":0,"len":2}]"#]);
    assert_eq!(v["notes"], json!([{ "step": 0, "len": 2 }]));
    // --notes that is not JSON is a usage error; --loop without a value too
    assert!(usage_of(&["pattern", "--id", "1", "--notes", "{"]).contains("not JSON"));
    assert!(usage_of(&["pattern", "--id", "1", "--loop"]).contains("step count"));
    // --play is pattern_play with an id; --stop needs none
    let (c, v) = sent_for(&["pattern", "--play", "--id", "3", "--from", "2", "--loop", "0:8"]);
    assert_eq!(c, "pattern_play");
    assert_eq!(v, json!({ "id": 3, "from": 2.0, "range": [0.0, 8.0] }));
    let (c, v) = sent_for(&["pattern", "--stop"]);
    assert_eq!(c, "pattern_play");
    assert_eq!(v["id"], Value::Null);
    assert_eq!(usage_of(&["pattern", "--play"]), "--play needs --id");
    assert!(usage_of(&["pattern", "--play", "--id", "1", "--loop", "x"]).contains("A:B"));
}

#[test]
fn rack_makes_and_takes_apart() {
    let (c, v) = sent_for(&["rack", "--channels", "Kick, 12", "--drums", "--name", "Kit"]);
    assert_eq!(c, "rack_make");
    assert_eq!(v, json!({ "mode": "drums", "channels": ["Kick", 12], "name": "Kit" }));
    let (_, v) = sent_for(&["rack"]);
    assert_eq!(v, json!({ "mode": "layers" }));
    let (c, v) = sent_for(&["rack", "--explode", "Kit"]);
    assert_eq!(c, "rack_explode");
    assert_eq!(v, json!({ "id": "Kit" }));
    assert!(usage_of(&["rack", "--explode"]).contains("--explode needs"));
}

#[test]
fn relink_takes_a_folder_or_a_source_and_a_path() {
    let (c, v) = sent_for(&["relink", "--folder", "samples"]);
    assert_eq!(c, "relink");
    assert_eq!(v["folder"], json!(std::path::absolute("samples").unwrap().display().to_string()), "the folder is made absolute");
    let (c, v) = sent_for(&["relink", "--source", "5", "--path", "a/b.wav"]);
    assert_eq!(c, "relink");
    assert_eq!(v["sourceId"], json!(5));
    assert_eq!(v["path"], json!(std::path::absolute("a/b.wav").unwrap().display().to_string()), "the path is made absolute");
    // exactly one of the two shapes
    for bad in [
        vec!["relink"],
        vec!["relink", "--source", "5"],
        vec!["relink", "--path", "x"],
        vec!["relink", "--folder", "d", "--source", "5", "--path", "x"],
    ] {
        assert!(!usage_of(&bad).is_empty(), "{bad:?}");
    }
}

#[test]
fn clip_verbs_take_comma_lists_and_demand_their_ids() {
    let (c, v) = sent_for(&["sampler-from-clip", "--clip", "9", "--index", "2"]);
    assert_eq!(c, "sampler_from_clip");
    assert_eq!(v, json!({ "clipId": 9, "index": 2 }));
    assert_eq!(usage_of(&["sampler-from-clip"]), "missing --clip");
    let (c, v) = sent_for(&["make-unique", "--clip", " 1 , 2 ,3 "]);
    assert_eq!(c, "make_unique");
    assert_eq!(v, json!({ "clipIds": [1, 2, 3] }));
    assert!(usage_of(&["make-unique", "--clip", "1,x"]).contains("--clip takes clip ids"));
    let (c, v) = sent_for(&["export-in-place", "--clip", "1,2"]);
    assert_eq!(c, "export_in_place");
    assert_eq!(v, json!({ "clipIds": [1, 2] }));
    let (_, v) = sent_for(&["export-in-place", "--from", "0", "--to", "8"]);
    assert_eq!(v, json!({ "fromBeat": 0.0, "toBeat": 8.0 }));
    // consolidate / unfreeze name the track as the Playlist numbers it
    let (c, v) = sent_for(&["consolidate", "--track", "3"]);
    assert_eq!(c, "consolidate_track");
    assert_eq!(v, json!({ "track": 2, "fromSongStart": false }));
    let (_, v) = sent_for(&["consolidate", "--track", "1", "--from-song-start"]);
    assert_eq!(v, json!({ "track": 0, "fromSongStart": true }));
    assert_eq!(usage_of(&["consolidate"]), "missing --track");
    let (c, v) = sent_for(&["unfreeze", "--track", "2"]);
    assert_eq!(c, "unfreeze_track");
    assert_eq!(v, json!({ "track": 1 }));
    // half a range is refused, not half-applied
    assert_eq!(usage_of(&["export-in-place"]), "export-in-place needs --clip, or --from and --to");
    assert_eq!(usage_of(&["export-in-place", "--from", "1"]), "--from and --to go together");
    assert!(usage_of(&["export-in-place", "--clip", "1,x"]).contains("--clip takes clip ids"));
}

#[test]
fn variation_forwards_selection_model_and_device() {
    let (cmd, args) = sent_for(&["variation", "--clip", "9", "--from", "1.5", "--to", "4", "--model", "weights.gguf", "--device", "CUDA0"]);
    assert_eq!(cmd, "generate_variation");
    assert_eq!(args, json!({"clip":9,"from":1.5,"to":4.0,"direction":"","options":{"model":"weights.gguf","device":"CUDA0"}}));
}

#[test]
fn takes_and_comp_demand_a_track_or_a_clip() {
    let (c, v) = sent_for(&["takes", "--track", "2"]);
    assert_eq!(c, "takes");
    assert_eq!(v, json!({ "track": 1 }));
    assert_eq!(usage_of(&["takes"]), "missing --track");
    let (c, v) = sent_for(&["comp", "--track", "1", "--take", "5", "--xfade", "40", "--remove-unused"]);
    assert_eq!(c, "comp");
    assert_eq!(v, json!({ "track": 0, "clip": null, "take": 5, "xfadeMs": 40.0, "removeUnused": true }));
    let (c, v) = sent_for(&["comp", "--clip", "9", "--set", r#"[{"take":1,"from":0,"to":2}]"#]);
    assert_eq!(c, "comp");
    assert_eq!(v["clip"], json!(9));
    assert_eq!(v["regions"], json!([{ "take": 1, "from": 0, "to": 2 }]));
    let (c, v) = sent_for(&["comp", "--track", "1", "--flatten"]);
    assert_eq!(c, "flatten_comp");
    assert_eq!(v["track"], json!(0));
    // audition off arrives as an explicit null take
    let (c, v) = sent_for(&["comp", "--track", "1", "--audition", "off"]);
    assert_eq!(c, "comp_audition");
    assert_eq!(v["take"], Value::Null);
    let (c, v) = sent_for(&["comp", "--track", "1", "--audition", "7"]);
    assert_eq!(c, "comp_audition");
    assert_eq!(v["take"], json!(7));
    // no target at all, a bad audition value and bad --set JSON are usage errors
    assert_eq!(usage_of(&["comp"]), "comp needs --track N (or --clip ID)");
    assert!(usage_of(&["comp", "--track", "1", "--audition", "x"]).contains("--audition takes a take id"));
    assert!(usage_of(&["comp", "--track", "1", "--set", "{"]).contains("not JSON"));
}

#[test]
fn render_sends_the_whole_format_matrix() {
    let (c, v) = sent_for(&["render", "--out", "mix.wav", "--format", "flac", "--wav-bits", "16", "--dither", "--stems", "--pattern", "2"]);
    assert_eq!(c, "render");
    assert_eq!(v["format"], json!("flac"));
    assert_eq!(v["wavBits"], json!(16));
    assert_eq!(v["dither"], json!(true));
    assert_eq!(v["stems"], json!(true));
    assert_eq!(v["master"], json!(true));
    assert_eq!(v["pattern"], json!(2.0));
    let (_, v) = sent_for(&["render", "--out", "x.wav", "--tail", "auto"]);
    assert_eq!(v["tail"], json!("auto"));
    let (_, v) = sent_for(&["render", "--out", "x.wav", "--tail", "3"]);
    assert_eq!(v["tail"], json!(3.0));
    let (_, v) = sent_for(&["render", "--out", "x.wav", "--no-master"]);
    assert_eq!(v["master"], json!(false));
    assert_eq!(usage_of(&["render", "--out", "x.wav", "--wav-bits", "8"]), "--wav-bits must be 16, 24 or 32");
    assert_eq!(usage_of(&["render"]), missing_out_message());
}

fn missing_out_message() -> String {
    usage_of(&["render"])
}

#[test]
fn plugin_and_zip_verbs_demand_their_ids() {
    let (c, v) = sent_for(&["plugin-add", "--insert", "1", "--cid", "abc", "--path", "p.vst3", "--format", "vst3"]);
    assert_eq!(c, "plugin_add");
    assert_eq!(v, json!({ "insertId": 1, "format": "vst3", "path": "p.vst3", "cid": "abc" }));
    let (c, v) = sent_for(&["plugin-params", "--fx", "4", "--query", "gain"]);
    assert_eq!(c, "plugin_params");
    assert_eq!(v, json!({ "fxId": 4, "query": "gain" }));
    let (c, v) = sent_for(&["plugin-set", "--fx", "4", "--id", "2", "--value", "0.5"]);
    assert_eq!(c, "plugin_set_param");
    assert_eq!(v, json!({ "fxId": 4, "id": 2, "value": 0.5 }));
    let (c, v) = sent_for(&["plugin-load-anyway", "--fx", "4"]);
    assert_eq!(c, "plugin_load_anyway");
    assert_eq!(v, json!({ "fxId": 4 }));
    let (c, v) = sent_for(&["vst3-add", "--insert", "1", "--path", "p", "--cid", "c"]);
    assert_eq!(c, "vst3_add");
    assert_eq!(v["path"], json!("p"));
    assert_eq!(usage_of(&["plugin-add", "--insert", "1"]), "missing --cid");
    assert_eq!(usage_of(&["plugin-params"]), "missing --fx");
    assert_eq!(usage_of(&["plugin-set", "--fx", "4", "--value", "1"]), "missing --id");
    assert_eq!(usage_of(&["plugin-load-anyway"]), "missing --fx");
    let (c, v) = sent_for(&["plugin-isolate", "--fx", "4"]);
    assert_eq!(c, "plugin_isolation");
    assert_eq!(v, json!({ "fxId": 4, "isolated": true }));
    let (_, v) = sent_for(&["plugin-in-process", "--format", "vst3", "--cid", "abc", "--path", "p.vst3"]);
    assert_eq!(v, json!({ "format": "vst3", "cid": "abc", "path": "p.vst3", "isolated": false }));
    let (_, v) = sent_for(&["plugin-isolate", "--fx", "4", "--status"]);
    assert_eq!(v, json!({ "fxId": 4 }), "--status only asks");
    assert_eq!(usage_of(&["plugin-isolate", "--format", "lv2"]), "missing --cid");
    let (c, v) = sent_for(&["plugin-reload", "--fx", "4"]);
    assert_eq!(c, "plugin_reload");
    assert_eq!(v, json!({ "fxId": 4 }));
    assert_eq!(usage_of(&["plugin-reload"]), "missing --fx");
    // export-project: --dry-run is refused here (a ZIP cannot be a dry run)
    let spy = Spy::new();
    match run(&cx(&spy), "export-project", &args(&["export-project", "--out", "s.zip", "--dry-run"])) {
        Err(Fail::Usage(m)) => assert_eq!(m, "export-project writes a ZIP; omit --dry-run"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn notes_drums_voices_parse_strictly() {
    let (c, v) = sent_for(&["notes", "drums", "--pattern", "1", "--voice", "1:4:16", "--voice", "3:8:8:2:0.9", "--bars", "4"]);
    assert_eq!(c, "apply");
    let op = &v["ops"][0];
    assert_eq!(op["op"], json!("transformNotes"));
    assert_eq!(
        op["verb"],
        json!({ "kind": "euclidDrums", "bars": 4, "voices": [
        { "ch": 1, "k": 4, "n": 16, "rotate": 0, "vel": 0.7 },
        { "ch": 3, "k": 8, "n": 8, "rotate": 2, "vel": 0.9 },
    ] })
    );
    // a voice with fewer than three parts, or a malformed number, is a usage error
    assert!(usage_of(&["notes", "drums", "--pattern", "1", "--voice", "1:4"]).contains("--voice is CH:K:N"));
    assert!(usage_of(&["notes", "drums", "--pattern", "1", "--voice", "1:x:4"]).contains("bad number"));
    assert!(usage_of(&["notes", "drums", "--pattern", "1"]).contains("at least one --voice"));
}

#[test]
fn tune_ref_marshals_percentages_octaves_and_the_melody_channel() {
    let (c, v) = sent_for(&[
        "tune-ref",
        "--clip",
        "5",
        "--reference",
        "3",
        "--correction",
        "80",
        "--speed",
        "200",
        "--octave",
        "auto",
        "--melody",
        "7",
    ]);
    assert_eq!(c, "tune_ref");
    assert_eq!(v["clipId"], json!(5));
    assert_eq!(v["reference"], json!(3.0));
    assert_eq!(v["correction"], json!(80.0));
    assert_eq!(v["speed"], json!(200.0));
    assert_eq!(v["octave"], json!("auto"));
    assert_eq!(v["melodyChannel"], json!(7.0));
    let (_, v) = sent_for(&["tune-ref", "--clip", "5", "--off", "--octave", "-12"]);
    assert_eq!(v["off"], json!(true));
    assert_eq!(v["octave"], json!(-12));
    assert_eq!(usage_of(&["tune-ref"]), "missing --clip");
    assert_eq!(usage_of(&["tune-ref", "--clip", "5", "--octave", "up"]), "--octave is auto or semitones (-12, 0, 12…)");
}

#[test]
fn auto_add_builds_the_envelope_and_its_clip_from_the_context() {
    struct CtxSpy {
        last: std::cell::RefCell<Option<(String, Value)>>,
    }
    impl Doc for CtxSpy {
        fn call(&self, command: &str, args: &Value, _: Option<u64>) -> Result<Value, String> {
            *self.last.borrow_mut() = Some((command.to_string(), args.clone()));
            if command == "context" {
                return Ok(json!({ "nextId": 7 }));
            }
            Ok(json!({}))
        }
        fn revision(&self) -> u64 {
            1
        }
        fn dirty(&self) -> bool {
            false
        }
        fn save(&self, _: &Path) -> Result<(), String> {
            Ok(())
        }
    }
    let spy = CtxSpy { last: std::cell::RefCell::new(None) };
    run(
        &cx(&spy),
        "auto-add",
        &args(&["auto-add", "--fx", "4", "--param", "2", "--points", "0:0.2,4:0.8", "--track", "1", "--name", "Sweep"]),
    )
    .unwrap();
    let (c, v) = spy.last.borrow().clone().unwrap();
    assert_eq!(c, "apply");
    let auto = &v["ops"][0]["automation"];
    assert_eq!(auto["target"], json!({ "kind": "plugin", "fxId": 4, "paramId": 2 }));
    assert_eq!(auto["name"], json!("Sweep"));
    assert_eq!(auto["points"], json!([{ "t": 0.0, "v": 0.2 }, { "t": 4.0, "v": 0.8 }]));
    let clip = &v["ops"][1]["clips"][0];
    assert_eq!(
        (clip["id"].clone(), clip["kind"].clone(), clip["ref"].clone(), clip["track"].clone()),
        (json!(8), json!("auto"), json!(7), json!(0))
    );

    // --value without points: one point at t 0
    run(&cx(&spy), "auto-add", &args(&["auto-add", "--fx", "4", "--param", "2", "--value", "0.5"])).unwrap();
    let (_, sent) = spy.last.borrow().clone().unwrap();
    assert_eq!(sent["ops"][0]["automation"]["points"], json!([{ "t": 0.0, "v": 0.5 }]));

    // the other targets, and the refusals
    run(&cx(&spy), "auto-add", &args(&["auto-add", "--target", "mix", "--fx", "4", "--value", "0.5"])).unwrap();
    assert_eq!(spy.last.borrow().as_ref().unwrap().1["ops"][0]["automation"]["target"], json!({ "kind": "mix", "fxId": 4 }));
    run(&cx(&spy), "auto-add", &args(&["auto-add", "--target", "chanVol", "--id", "9", "--value", "0.5"])).unwrap();
    assert_eq!(spy.last.borrow().as_ref().unwrap().1["ops"][0]["automation"]["target"], json!({ "kind": "chanVol", "id": 9 }));
    assert!(usage_of(&["auto-add", "--target", "loudness"]).contains("unknown --target"));
    assert!(usage_of(&["auto-add"]).contains("missing --fx"));
    assert!(usage_of(&["auto-add", "--fx", "4", "--param", "2"]).contains("--points"));
    assert!(usage_of(&["auto-add", "--fx", "4", "--param", "2", "--points", "0:2"]).contains("outside 0..1"));
    assert!(usage_of(&["auto-add", "--fx", "4", "--param", "2", "--points", "0-1"]).contains("t:v pairs"));
    assert!(usage_of(&["auto-add", "--target", "mix", "--value", "0.5"]).contains("needs --fx"));
    assert!(usage_of(&["auto-add", "--target", "chanVol", "--value", "0.5"]).contains("needs --id"));
}

#[test]
fn video_switches_do_not_swallow_the_next_word() {
    // `--video render --out x.webm` must parse `render` as the command, not as --video's value
    let a = args(&["--video", "render", "--out", "x.webm", "--portrait", "--accent", "emerald"]);
    assert_eq!(a.pos, ["render"]);
    assert!(a.has("video"));
    assert!(a.has("portrait"));
    assert_eq!(a.get("accent"), Some("emerald"));
}

#[test]
fn voice_bank_install_takes_the_bank_name_positionally() {
    // `--install` is a valueless switch shared with the model installers, so
    // the documented form reads the bank's name as the positional word
    let (c, v) = sent_for(&["voice-bank", "--install", "Chiaki"]);
    assert_eq!(c, "voice_bank_install");
    assert_eq!(v, json!({ "bank": "Chiaki" }));
    // no name is a usage error naming the documented form
    let m = usage_of(&["voice-bank", "--install"]);
    assert!(m.contains("--install needs a bank's name"), "{m}");
    // the other two forms are untouched
    let (c, _) = sent_for(&["voice-bank"]);
    assert_eq!(c, "voice_banks");
    let (c, _) = sent_for(&["voice-bank", "--g2p"]);
    assert_eq!(c, "voice_g2p_install");
}

/// `--track N` is the Playlist's Track N (#580): every command that takes it sends index N − 1,
/// and 0, negatives and fractions are refused instead of landing on a neighbouring track.
#[test]
fn track_option_counts_from_one_like_the_playlist() {
    let (c, v) = sent_for(&["import", "loop.wav", "--track", "1", "--beat", "8"]);
    assert_eq!(c, "import");
    assert_eq!((v["track"].clone(), v["beat"].clone()), (json!(0), json!(8.0)));
    let (_, v) = sent_for(&["import", "loop.wav"]);
    assert_eq!(v["track"], Value::Null);
    assert_eq!(sent_for(&["takes", "--track", "30"]).1, json!({ "track": 29 }));
    assert_eq!(sent_for(&["midi", "import", "song.mid", "--track", "3"]).1["track"], json!(2));
    assert_eq!(sent_for(&["musicxml", "import", "song.musicxml", "--track", "3"]).1["track"], json!(2));
    for bad in ["0", "-1", "1.5", "two"] {
        assert!(usage_of(&["takes", "--track", bad]).contains("Track 1 = 1"), "--track {bad}");
        assert!(usage_of(&["import", "a.wav", "--track", bad]).contains("Track 1 = 1"), "--track {bad}");
    }
}
