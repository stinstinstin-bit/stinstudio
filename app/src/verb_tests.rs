//! The edit and sampling verbs through the shared action on a project file, as the app's
//! session commands and `stinstudio --project` both run them: the zip export, the sampler made
//! from a clip, FX parameters and presets, the plugin refusals, the comping flow and the
//! Tune-to-Reference switches. Error paths assert the exact named refusal a caller matches on.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{json, Value};
use wave_engine::sources::write_wav;
use wave_engine::{ClipKind, Engine, Project};

use super::{control, ExportFormat, Host, WavEncoding, R};
use crate::headless::Headless;
use crate::plugins::Plugins;

const SR: f32 = 44100.0;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("wave-verb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn wav(path: &std::path::Path) {
    let n = (SR * 2.0) as usize;
    let mono: Vec<f32> = (0..n).map(|i| (i as f64 * 220.0 * std::f64::consts::TAU / SR as f64).sin() as f32 * 0.4).collect();
    let st: Vec<f32> = mono.iter().flat_map(|&x| [x, x]).collect();
    write_wav(path, &st, SR as u32).unwrap();
}

/// An empty project with one imported audio clip: (host, clip id, source id).
fn with_a_clip(d: &std::path::Path) -> (Headless, u64, u64) {
    let h = Headless::new(Project::empty());
    let f = d.join("take.wav");
    wav(&f);
    let r = control(&h, "import", &json!({ "paths": [f.display().to_string()], "track": 0, "beat": 0 }), None, None).unwrap();
    let clip = r["clipIds"][0].as_u64().unwrap();
    let src = h.engine().project().clips.iter().find(|c| c.id == clip).unwrap().source;
    (h, clip, src)
}

/// The `comp` clip of a project: the file imported twice on track 0, landed as takes with the
/// second pass on top. Returns (host, comp clip id, comp id, [take 1 id, take 2 id]).
fn with_a_comp(d: &std::path::Path) -> (Headless, u64, u64, [u64; 2]) {
    let h = Headless::new(Project::empty());
    let f = d.join("take.wav");
    wav(&f);
    let path = f.display().to_string();
    let mut srcs = vec![];
    for beat in [0.0, 2.0] {
        let r = control(&h, "import", &json!({ "paths": [path], "track": 0, "beat": beat }), None, None).unwrap();
        let clip = r["clipIds"][0].as_u64().unwrap();
        srcs.push(h.engine().project().clips.iter().find(|c| c.id == clip).unwrap().source);
    }
    let mut p = h.engine().project();
    wave_engine::comp::land_takes(&mut p, 0, &[(srcs[1], 0.0, 2.0, 0.0)]);
    control(&h, "set_project", &json!({ "project": serde_json::to_value(&p).unwrap() }), None, None).unwrap();
    let p = h.engine().project();
    let clip = p.clips.iter().find(|c| c.kind == ClipKind::Comp).expect("the passes became a comp clip");
    let comp = p.comp(clip.source).unwrap();
    (h, clip.id, comp.id, [comp.takes[0].id, comp.takes[1].id])
}

/// An fx on a mixer insert of the sketch project: (host, fx id, insert id).
fn with_an_fx() -> (Headless, u64, u64) {
    let h = Headless::new(Project::sketch());
    let p = h.engine().project();
    let insert = p.inserts[0].id;
    let r = control(&h, "add_fx", &json!({ "insertId": insert, "type": "delay" }), None, None).unwrap();
    (h, r["fxId"].as_u64().unwrap(), insert)
}

/// Owned reads of the project, so the assertions do not borrow the engine lock's temporary.
fn chan(h: &Headless, id: u64) -> wave_engine::Channel {
    h.engine().project().channel(id).unwrap().clone()
}
fn fx(h: &Headless, id: u64) -> wave_engine::Fx {
    h.engine().project().find_fx(id).unwrap().1.clone()
}
fn clip_of(h: &Headless, id: u64) -> wave_engine::Clip {
    h.engine().project().clips.iter().find(|c| c.id == id).unwrap().clone()
}

/// A [`Host`] that forwards to a [`Headless`] but claims the app is live, so the transport
/// verbs (`pattern_play`, `pattern_loop`, `note_audition`) run their parsing against the engine.
struct Live<'a>(&'a Headless);

impl Host for Live<'_> {
    fn engine(&self) -> &Arc<Engine> {
        self.0.engine()
    }
    fn plugins(&self) -> &Arc<Plugins> {
        self.0.plugins()
    }
    fn live(&self) -> bool {
        true
    }
    fn audio_json(&self) -> Value {
        self.0.audio_json()
    }
    fn cli_json(&self) -> Value {
        self.0.cli_json()
    }
    fn model_error(&self) -> Option<String> {
        self.0.model_error()
    }
    fn wait_keys(&self) -> R<()> {
        self.0.wait_keys()
    }
}

// ---------------------------------------------------------------- the zip export

#[test]
fn the_zip_lands_where_asked_and_gains_the_extension() {
    let d = tmp("zip");
    let h = Headless::new(Project::empty());
    // no extension given: `.zip` is added
    let r = control(&h, "export_project_zip", &json!({ "out": d.join("song").display().to_string() }), None, None).unwrap();
    let made = d.join("song.zip");
    assert_eq!(r["path"], json!(made.display().to_string()), "{r}");
    assert!(made.is_file(), "the archive exists");

    // a named extension is kept
    let r = control(&h, "export_project_zip", &json!({ "out": d.join("again.zip").display().to_string() }), None, None).unwrap();
    assert!(d.join("again.zip").is_file(), "{r}");
}

#[test]
fn the_zip_refuses_without_an_output_and_from_an_unwritable_folder() {
    let h = Headless::new(Project::empty());
    let e = control(&h, "export_project_zip", &json!({}), None, None).unwrap_err();
    assert_eq!(e, "`out` (string) is required", "{e}");
    // a path whose folder does not exist cannot be written
    let e = control(&h, "export_project_zip", &json!({ "out": "/no/such/folder/song.zip" }), None, None).unwrap_err();
    assert!(!e.is_empty(), "the failure is named, not swallowed");
}

// ---------------------------------------------------------------- beat ranges (the live verbs' parser)

#[test]
fn a_range_is_two_beats_or_nothing_at_all() {
    let h = Headless::new(Project::sketch());
    let h = Live(&h);
    let r = control(&h, "pattern_loop", &json!({ "range": [0.0, 8.0] }), None, None).unwrap();
    assert_eq!(r["range"], json!([0.0, 8.0]), "{r}");
    let r = control(&h, "pattern_loop", &json!({}), None, None).unwrap();
    assert_eq!(r["range"], Value::Null, "no range given: none is set");
    // not an array, or the wrong length: one message; two non-numbers: another
    for bad in [json!("x"), json!([1.0]), json!(7)] {
        let e = control(&h, "pattern_loop", &json!({ "range": bad }), None, None).unwrap_err();
        assert_eq!(e, "`range` must be [from, to] in beats", "{bad}: {e}");
    }
    let e = control(&h, "pattern_loop", &json!({ "range": [1.0, "a"] }), None, None).unwrap_err();
    assert_eq!(e, "`range` must be two numbers (beats)", "{e}");
}

#[test]
fn pattern_play_echoes_what_it_was_asked_to_play() {
    let h = Headless::new(Project::sketch());
    let h = Live(&h);
    let r = control(&h, "pattern_play", &json!({ "id": 1, "from": 2.0, "range": [0.0, 8.0] }), None, None).unwrap();
    assert_eq!(r, json!({ "patternPlaying": 1, "from": 2.0, "range": [0.0, 8.0] }), "{r}");
    let r = control(&h, "pattern_play", &json!({}), None, None).unwrap();
    assert_eq!(r["patternPlaying"], Value::Null, "no id: the song plays, no pattern is named");
}

#[test]
fn note_audition_plays_a_channel_and_refuses_an_unknown_one() {
    let h = Headless::new(Project::sketch());
    let h = Live(&h);
    let r = control(&h, "note_audition", &json!({ "ch": "Kick", "key": 60 }), None, None).unwrap();
    assert_eq!(r, json!({}), "{r}");
    let e = control(&h, "note_audition", &json!({}), None, None).unwrap_err();
    assert_eq!(e, "`ch` is required", "{e}");
    let e = control(&h, "note_audition", &json!({ "ch": "zzz" }), None, None).unwrap_err();
    assert_eq!(e, "no channel named `zzz` (see `stinstudio channels`)", "{e}");
}

// ---------------------------------------------------------------- clip → sampler

#[test]
fn clip_sample_reports_what_a_sampler_channel_would_play() {
    let d = tmp("clip-sample");
    let (h, clip, src) = with_a_clip(&d);
    let r = serde_json::to_value(super::clip_sample(&h, clip).unwrap()).unwrap();
    assert_eq!(r["sourceId"], json!(src), "a plain clip keeps its own source: {r}");
    assert!(r["name"].as_str().unwrap().contains("take"), "{r}");
    assert!(r["sampler"].is_object(), "{r}");
    let e = super::clip_sample(&h, 4242).unwrap_err();
    assert_eq!(e, "no such clip", "{e}");
}

#[test]
fn chop_import_answers_a_multi_saves_an_sfz_and_refuses_a_bad_file() {
    let d = tmp("chop-import");
    wav(&d.join("a.wav"));
    std::fs::write(d.join("i.sfz"), "<region> sample=a.wav pitch_keycenter=57").unwrap();
    let h = Headless::new(Project::empty());
    let r = super::chop_import(&h, &d.join("i.sfz").display().to_string(), None).unwrap();
    assert_eq!((r["format"].clone(), r["zones"].clone(), r["root"].clone()), (json!("SFZ"), json!(1), json!(57)), "{r}");
    assert!(r["chop"]["multi"]["sfz"].as_str().unwrap().contains("sample=src"), "{r}");
    let e = super::chop_import(&h, &d.join("nope.sfz").display().to_string(), None).unwrap_err();
    assert!(e.contains("nope.sfz"), "{e}");
    let e = super::chop_import_presets(&d.join("i.sfz").display().to_string()).unwrap_err();
    assert!(e.contains("SoundFont"), "{e}");
    let e = super::chop_export_sfz(&h, 4242, &d.join("out.sfz").display().to_string(), None).unwrap_err();
    assert!(e.contains("no channel"), "{e}");
}

#[test]
fn a_sampler_channel_from_a_clip_plays_what_the_clip_played() {
    let d = tmp("sampler-from-clip");
    let (h, clip, src) = with_a_clip(&d);
    let rev = h.engine().revision();
    let r = control(&h, "sampler_from_clip", &json!({ "clipId": clip }), None, None).unwrap();
    let id = r["channelId"].as_u64().unwrap();
    assert_eq!(r["sourceId"], json!(src), "{r}");
    assert_eq!(r["rendered"], json!(false), "a plain clip needs no render: {r}");
    assert!(r["revision"].as_u64().unwrap() > rev, "{r}");
    let p = h.engine().project();
    let ch = p.channel(id).unwrap();
    let wave_engine::ChannelSrc::Sample { source, sampler, .. } = &ch.src else { panic!("not a sampler: {:?}", ch.src) };
    assert_eq!(*source, src);
    assert!(sampler.start < sampler.end, "the sampler plays the clip's part of the file");
    // a comp clip cannot become a sampler
    let (h2, _, _, _) = with_a_comp(&d);
    let comp_clip = h2.engine().project().clips.iter().find(|c| c.kind == ClipKind::Comp).unwrap().id;
    let e = control(&h2, "sampler_from_clip", &json!({ "clipId": comp_clip }), None, None).unwrap_err();
    assert_eq!(e, "only an audio clip can become a sampler channel", "{e}");
    let e = control(&h2, "sampler_from_clip", &json!({}), None, None).unwrap_err();
    assert_eq!(e, "`clipId` (an audio clip id) is required", "{e}");
}

#[test]
fn a_comp_flattens_to_one_audio_source() {
    let d = tmp("flatten");
    let (h, clip, comp_id, _) = with_a_comp(&d);
    let rev = h.engine().revision();
    let r = control(&h, "flatten_comp", &json!({ "clip": clip }), None, None).unwrap();
    let source = r["sourceId"].as_u64().unwrap();
    assert_eq!(r["clipId"], json!(clip), "{r}");
    assert!(r["revision"].as_u64().unwrap() > rev, "{r}");
    let p = h.engine().project();
    let c = p.clips.iter().find(|c| c.id == clip).unwrap();
    assert_eq!(c.kind, ClipKind::Audio, "the comp clip now plays plain audio");
    assert_eq!(c.source, source, "and it plays the render");
    // the original comp itself is gone from the project
    assert!(!p.comps.iter().any(|cp| cp.id == comp_id), "{:?}", p.comps);
}

// ---------------------------------------------------------------- fx parameters and presets

#[test]
fn set_param_writes_the_value_and_refuses_unknown_or_out_of_range_ones() {
    let (h, fx_id, _) = with_an_fx();
    let rev = h.engine().revision();
    let r = control(&h, "set_param", &json!({ "fxId": fx_id, "param": "time", "value": 375.0 }), None, None).unwrap();
    assert!(r["revision"].as_u64().unwrap() >= rev, "{r}");
    let f = fx(&h, fx_id);
    assert_eq!(f.params["time"], json!(375.0));

    let e = control(&h, "set_param", &json!({ "fxId": fx_id, "param": "nope", "value": 1.0 }), None, None).unwrap_err();
    assert!(e.starts_with("Delay has no parameter `nope` (has: "), "{e}");
    let e = control(&h, "set_param", &json!({ "fxId": fx_id, "param": "fb", "value": 999.0 }), None, None).unwrap_err();
    assert!(e.starts_with("fb must be within 0..125 %"), "{e}");
    let e = control(&h, "set_param", &json!({ "fxId": fx_id, "param": "fb" }), None, None).unwrap_err();
    assert_eq!(e, "`value` is required", "{e}");
    let e = control(&h, "set_param", &json!({ "fxId": 4242, "param": "fb", "value": 1.0 }), None, None).unwrap_err();
    assert_eq!(e, "no effect 4242", "{e}");
}

#[test]
fn a_preset_recalls_and_an_unknown_index_is_refused_by_name() {
    let (h, fx_id, _) = with_an_fx();
    let r = control(&h, "load_preset", &json!({ "fxId": fx_id, "index": 1 }), None, None).unwrap();
    assert!(r["revision"].is_u64(), "{r}");
    let f = fx(&h, fx_id);
    assert_eq!(f.preset, Some(1), "the preset index is remembered");
    let e = control(&h, "load_preset", &json!({ "fxId": fx_id, "index": 999 }), None, None).unwrap_err();
    assert_eq!(e, "no preset 999", "{e}");
    let e = control(&h, "load_preset", &json!({ "fxId": 4242, "index": 0 }), None, None).unwrap_err();
    assert_eq!(e, "no effect 4242", "{e}");
}

// ---------------------------------------------------------------- hosted plugins

#[test]
fn plugin_add_refuses_bad_formats_and_plugins_it_never_scanned() {
    let h = Headless::new(Project::sketch());
    let insert = h.engine().project().inserts[0].id;
    let e = control(&h, "plugin_add", &json!({ "insertId": insert, "format": "au", "path": "x", "cid": "abc" }), None, None).unwrap_err();
    assert_eq!(e, "unknown plugin format `au` (vst3, clap, lv2)", "{e}");
    let e = control(&h, "plugin_add", &json!({ "insertId": insert, "format": "clap", "cid": "abc" }), None, None).unwrap_err();
    assert_eq!(e, "`path` is required for a CLAP plugin", "{e}");
    let e = control(&h, "plugin_add", &json!({ "insertId": insert, "format": "vst3", "cid": "abc" }), None, None).unwrap_err();
    assert_eq!(e, "`path` is required for a VST3 plugin", "{e}");
    let e = control(&h, "plugin_add", &json!({ "insertId": 4242, "format": "vst3", "path": "x", "cid": "abc" }), None, None).unwrap_err();
    assert_eq!(e, "no insert 4242", "{e}");
    let e = control(&h, "plugin_add", &json!({ "insertId": insert, "format": "vst3", "path": "x", "cid": "abc" }), None, None).unwrap_err();
    assert_eq!(e, "that plugin is not in the scan results; run a plugin scan first", "{e}");
    // `vst3_add` forces the format; the same refusals apply
    let e = control(&h, "vst3_add", &json!({ "insertId": insert, "path": "", "cid": "abc" }), None, None).unwrap_err();
    assert_eq!(e, "`path` is required for a VST3 plugin", "{e}");
}

#[test]
fn load_anyway_needs_a_hosted_plugin_to_trust() {
    let (h, fx_id, _) = with_an_fx();
    // an eq is not hosted
    let e = control(&h, "plugin_load_anyway", &json!({ "fxId": fx_id }), None, None).unwrap_err();
    assert_eq!(e, "that effect is not a hosted plugin", "{e}");
    let e = control(&h, "plugin_load_anyway", &json!({ "fxId": 4242 }), None, None).unwrap_err();
    assert_eq!(e, "no plugin effect or plugin channel has id 4242", "{e}");
    let e = control(&h, "plugin_load_anyway", &json!({}), None, None).unwrap_err();
    assert_eq!(e, "`fxId` (whole number) is required", "{e}");
}

/// Setting the choice is covered with a throwaway store in `plugins::tests` (here it would
/// write this computer's real `plugin-isolation.json`): this checks what is refused, and asking.
#[test]
fn isolation_and_reload_need_a_hosted_plugin() {
    let (h, fx_id, _) = with_an_fx();
    for verb in ["plugin_isolation", "plugin_reload"] {
        let e = control(&h, verb, &json!({ "fxId": fx_id }), None, None).unwrap_err();
        assert_eq!(e, "that effect is not a hosted plugin", "{verb}: {e}");
        let e = control(&h, verb, &json!({ "fxId": 4242, "isolated": true }), None, None).unwrap_err();
        assert_eq!(e, "no plugin effect or plugin channel has id 4242", "{verb}: {e}");
    }
    let e = control(&h, "plugin_reload", &json!({}), None, None).unwrap_err();
    assert_eq!(e, "`fxId` (whole number) is required", "{e}");
    let e = control(&h, "plugin_isolation", &json!({}), None, None).unwrap_err();
    assert_eq!(e, "`fxId`, or `format` and `cid`, is required", "{e}");
    let e = control(&h, "plugin_isolation", &json!({ "format": "au", "cid": "x", "isolated": true }), None, None).unwrap_err();
    assert_eq!(e, "unknown plugin format `au` (vst3, clap, lv2)", "{e}");
    let e = control(&h, "plugin_isolation", &json!({ "format": "vst3", "isolated": true }), None, None).unwrap_err();
    assert_eq!(e, "`cid` is required", "{e}");
    // asking changes nothing
    let r = control(&h, "plugin_isolation", &json!({ "format": "lv2", "cid": "urn:wave:never-chosen" }), None, None).unwrap();
    assert_eq!(r, json!({ "isolated": false }));
}

// ---------------------------------------------------------------- export formats

#[test]
fn mp3_kbps_and_unknown_formats_are_named_in_the_refusal() {
    assert_eq!(ExportFormat::parse(Some("mp3"), Some(192), None, false).unwrap(), ExportFormat::Mp3 { kbps: 192 });
    assert_eq!(ExportFormat::parse(Some("mp3"), None, None, false).unwrap(), ExportFormat::Mp3 { kbps: 320 });
    let e = ExportFormat::parse(Some("mp3"), Some(160), None, false).unwrap_err();
    assert_eq!(e, "mp3Kbps must be 128, 192, 256 or 320", "{e}");
    let e = ExportFormat::parse(Some("ogg"), None, None, false).unwrap_err();
    assert_eq!(e, "format must be wav, flac or mp3, not `ogg`", "{e}");
    // the format is matched case-insensitively
    assert_eq!(ExportFormat::parse(Some("WAV"), None, None, false).unwrap(), ExportFormat::Wav(WavEncoding::Float32));
}

// ---------------------------------------------------------------- relink

#[test]
fn relink_points_a_moved_file_back_at_the_project() {
    let d = tmp("relink");
    let (h, _, src) = with_a_clip(&d);
    let moved = d.join("moved.wav");
    std::fs::rename(d.join("take.wav"), &moved).unwrap();
    // the source is missing now, and the relink finds it again
    let r = control(&h, "relink", &json!({ "sourceId": src, "path": moved.display().to_string() }), None, None).unwrap();
    let relinked = &r["relinked"][0];
    assert_eq!(relinked["sourceId"], json!(src), "{r}");
    assert_eq!(relinked["error"], Value::Null, "{r}");
    assert!(r["revision"].as_u64().unwrap() > 0, "{r}");
    assert!(h.engine().state().missing.is_empty(), "the source plays again: {:?}", h.engine().state().missing);
}

#[test]
fn relink_refuses_an_empty_batch_and_files_that_do_not_decode() {
    let d = tmp("relink-bad");
    let (h, _, src) = with_a_clip(&d);
    let e = control(&h, "relink", &json!({ "items": [] }), None, None).unwrap_err();
    assert_eq!(e, "nothing to relink", "{e}");
    let e = control(&h, "relink", &json!({}), None, None).unwrap_err();
    assert_eq!(e, "`sourceId` (whole number) is required", "{e}");
    let e = control(&h, "relink", &json!({ "sourceId": src }), None, None).unwrap_err();
    assert_eq!(e, "`path` (string) is required", "{e}");
    // a missing file decodes to nothing: the whole relink is an error naming the file
    let e = control(&h, "relink", &json!({ "sourceId": src, "path": d.join("gone.wav").display().to_string() }), None, None).unwrap_err();
    assert!(e.contains("gone.wav"), "{e}");
    let e = control(&h, "relink", &json!({ "sourceId": 4242, "path": d.join("take.wav").display().to_string() }), None, None).unwrap_err();
    assert_eq!(e, "no source 4242", "{e}");
    // a folder search outside any folder names the folder
    let e = control(&h, "relink", &json!({ "folder": d.join("nowhere").display().to_string() }), None, None).unwrap_err();
    assert!(e.contains("not a folder"), "{e}");
}

// ---------------------------------------------------------------- the channels verb

#[test]
fn the_channels_verb_lists_the_rack_when_asked_nothing() {
    let h = Headless::new(Project::sketch());
    let r = control(&h, "channels", &json!({}), None, None).unwrap();
    let list = r.as_array().unwrap();
    assert!(!list.is_empty());
    let first = &list[0];
    assert!(first["id"].is_u64() && first["name"].is_string() && first["kind"].is_string() && first["index"].is_u64(), "{first}");
}

#[test]
fn a_channel_added_from_the_standard_library_plays_the_sample() {
    let h = Headless::new(Project::empty());
    let r = control(&h, "channels", &json!({ "add": "kick-808" }), None, None).unwrap();
    let id = r["added"].as_u64().unwrap();
    let ch = chan(&h, id);
    assert_eq!(ch.name, "808 Kick", "{r}");
    let wave_engine::ChannelSrc::Sample { source, .. } = &ch.src else { panic!("not a sampler") };
    let source = *source;
    let src = h.engine().project().sources.into_iter().find(|s| s.id == source).unwrap();
    assert!(src.path.starts_with("lib:"), "the sample is the library's: {}", src.path);
    // a name that is in no group of the library is refused with the exact hint
    let e = control(&h, "channels", &json!({ "add": "zzz-tuba" }), None, None).unwrap_err();
    assert!(e.starts_with("no standard-library sample `zzz-tuba`: try kick-808,"), "{e}");
}

#[test]
fn a_channel_from_an_imported_source_and_its_refusal() {
    let d = tmp("ch-sample");
    let (h, _, src) = with_a_clip(&d);
    let r = control(&h, "channels", &json!({ "sample": src }), None, None).unwrap();
    let id = r["added"].as_u64().unwrap();
    let ch = chan(&h, id);
    let wave_engine::ChannelSrc::Sample { source, .. } = &ch.src else { panic!("not a sampler") };
    assert_eq!(*source, src);
    assert_eq!(ch.name, "take", "the channel is named after the source");
    let e = control(&h, "channels", &json!({ "sample": 4242 }), None, None).unwrap_err();
    assert_eq!(e, "no source 4242 (see `stinstudio context`)", "{e}");
}

#[test]
fn synth_channels_come_from_the_factory_presets_or_the_blank_patch() {
    let h = Headless::new(Project::empty());
    let r = control(&h, "channels", &json!({ "synth": "" }), None, None).unwrap();
    let id = r["added"].as_u64().unwrap();
    let ch = chan(&h, id);
    assert_eq!(ch.name, "Synth");
    assert!(matches!(ch.src, wave_engine::ChannelSrc::Synth { .. }));
    let e = control(&h, "channels", &json!({ "synth": "no-such-patch" }), None, None).unwrap_err();
    assert_eq!(e, "no synth preset `no-such-patch` (see `stinstudio catalog`)", "{e}");
}

#[test]
fn a_hybrid_channel_is_added_and_switches_instruments_but_takes_no_articulation() {
    let h = Headless::new(Project::empty());
    let r = control(&h, "channels", &json!({ "hybrid": true, "instrument": "wurlitzer" }), None, None).unwrap();
    let id = r["added"].as_u64().unwrap();
    let c = chan(&h, id);
    let wave_engine::ChannelSrc::Hybrid { hybrid } = &c.src else { panic!("not a Hybrid") };
    assert_eq!(hybrid.instrument.as_str(), "wurlitzer");
    assert_eq!(hybrid.synth.preset, None, "another instrument's recordings bring no factory patch");
    // the sample layer of a Hybrid has no articulation of its own
    let e = control(&h, "channels", &json!({ "ch": id, "articulation": "Fall" }), None, None).unwrap_err();
    assert_eq!(e, "channel `Hybrid` is a Hybrid: its sample layer plays the instrument's first articulation", "{e}");
    let e = control(&h, "channels", &json!({ "ch": id, "instrument": "zzz-nope" }), None, None).unwrap_err();
    assert!(e.starts_with("Hybrid has no instrument or texture `zzz-nope` ("), "{e}");
    // a built-in texture by id, `tex:` id or name; an instrument wins over a texture's name
    for (arg, want) in
        [("glass-rim", "tex:glass-rim"), ("tex:choir-oo", "tex:choir-oo"), ("Bowed Strings", "tex:bowed-strings"), ("strings", "strings")]
    {
        control(&h, "channels", &json!({ "ch": id, "instrument": arg }), None, None).unwrap();
        let wave_engine::ChannelSrc::Hybrid { hybrid } = &chan(&h, id).src else { panic!("not a Hybrid") };
        assert_eq!(hybrid.instrument, want, "{arg}");
    }
}

#[test]
fn keys_articulations_are_named_or_listed() {
    let h = Headless::new(Project::empty());
    let id = control(&h, "channels", &json!({ "keys": true }), None, None).unwrap()["added"].as_u64().unwrap();
    // the grand piano's mapping has no articulations: its own exact refusal
    let e = control(&h, "channels", &json!({ "ch": id, "articulation": "zzz-nope" }), None, None).unwrap_err();
    assert_eq!(e, "grand-piano has no articulations", "{e}");
    // an instrument that has them lists them
    let with_arts = wave_engine::keys::CATALOG.iter().map(|i| i.id).find(|id| !wave_engine::keys::articulations(id).is_empty());
    if let Some(inst) = with_arts {
        let id = control(&h, "channels", &json!({ "keys": true, "instrument": inst }), None, None).unwrap()["added"].as_u64().unwrap();
        let e = control(&h, "channels", &json!({ "ch": id, "articulation": "zzz-nope" }), None, None).unwrap_err();
        assert!(e.contains("has no articulation `zzz-nope` ("), "{e}");
    }
}

#[test]
fn a_music_box_channel_is_added_and_takes_its_knobs() {
    let h = Headless::new(Project::empty());
    let id = control(&h, "channels", &json!({ "musicbox": true }), None, None).unwrap()["added"].as_u64().unwrap();
    let ch = chan(&h, id);
    assert_eq!(ch.name, "Music Box");
    control(&h, "channels", &json!({ "ch": id, "param": "ring", "value": 50 }), None, None).unwrap();
    let c = chan(&h, id);
    let wave_engine::ChannelSrc::MusicBox { music_box } = &c.src else { panic!("not a MusicBox") };
    assert_eq!(music_box.ring, 50.0, "the value lands in the parameter's own unit");
    let e = control(&h, "channels", &json!({ "ch": id, "param": "crush", "value": 1 }), None, None).unwrap_err();
    assert!(e.starts_with("the music box has no parameter `crush` (ring, brightness, body,"), "{e}");
}

#[test]
fn a_synth_preset_is_loaded_or_named_in_the_refusal() {
    let h = Headless::new(Project::empty());
    let id = control(&h, "channels", &json!({ "synth": "" }), None, None).unwrap()["added"].as_u64().unwrap();
    let e = control(&h, "channels", &json!({ "ch": id, "preset": "no-such-patch" }), None, None).unwrap_err();
    assert_eq!(e, "no synth preset `no-such-patch` (see `stinstudio catalog`)", "{e}");
    // a preset on a sampler channel is refused: it is not a synth
    let d = tmp("ch-preset");
    let src = {
        let f = d.join("take.wav");
        wav(&f);
        let r = control(&h, "import", &json!({ "paths": [f.display().to_string()], "track": 0, "beat": 0 }), None, None).unwrap();
        h.engine().project().clips.iter().find(|c| c.id == r["clipIds"][0].as_u64().unwrap()).unwrap().source
    };
    let sid = control(&h, "channels", &json!({ "sample": src }), None, None).unwrap()["added"].as_u64().unwrap();
    let e = control(&h, "channels", &json!({ "ch": sid, "preset": "" }), None, None).unwrap_err();
    assert!(e.contains("is not a synth, Hybrid or Resonator"), "{e}");
}

#[test]
fn one_synth_knob_clamps_and_an_unknown_one_is_named() {
    let h = Headless::new(Project::empty());
    let id = control(&h, "channels", &json!({ "synth": "" }), None, None).unwrap()["added"].as_u64().unwrap();
    control(&h, "channels", &json!({ "ch": id, "param": "noise_level", "value": 500 }), None, None).unwrap();
    let c = chan(&h, id);
    let wave_engine::ChannelSrc::Synth { synth } = &c.src else { panic!("not a Synth") };
    assert!(synth.params["noise_level"] <= 100.0, "clamped into the parameter's range");
    assert_eq!(synth.preset, None, "a turned knob leaves the factory patch");
    let e = control(&h, "channels", &json!({ "ch": id, "param": "zzz", "value": 1 }), None, None).unwrap_err();
    assert!(e.starts_with("the synth has no parameter `zzz` (see `stinstudio catalog`)"), "{e}");
    // `value` is required with `param`
    let e = control(&h, "channels", &json!({ "ch": id, "param": "noise_level" }), None, None).unwrap_err();
    assert_eq!(e, "`value` is required", "{e}");
}

#[test]
fn a_hybrid_takes_the_synth_knobs_and_the_sample_layers() {
    let h = Headless::new(Project::empty());
    let id = control(&h, "channels", &json!({ "hybrid": true }), None, None).unwrap()["added"].as_u64().unwrap();
    control(&h, "channels", &json!({ "ch": id, "param": "smp_level", "value": 80 }), None, None).unwrap();
    let c = chan(&h, id);
    let wave_engine::ChannelSrc::Hybrid { hybrid } = &c.src else { panic!("not a Hybrid") };
    assert_eq!(hybrid.synth.params["smp_level"], json!(80.0));
    let e = control(&h, "channels", &json!({ "ch": id, "param": "zzz", "value": 1 }), None, None).unwrap_err();
    assert!(e.starts_with("the Hybrid has no parameter `zzz` (see `stinstudio catalog`)"), "{e}");
}

#[test]
fn keys_knobs_clamp_and_zero_release_gives_the_instruments_own() {
    let h = Headless::new(Project::empty());
    let id = control(&h, "channels", &json!({ "keys": true }), None, None).unwrap()["added"].as_u64().unwrap();
    control(&h, "channels", &json!({ "ch": id, "param": "release", "value": 0 }), None, None).unwrap();
    let c = chan(&h, id);
    let wave_engine::ChannelSrc::Keys { keys } = &c.src else { panic!("not Keys") };
    assert_eq!(keys.release, None, "0 = the instrument's own release");
    let e = control(&h, "channels", &json!({ "ch": id, "param": "reverb", "value": 1 }), None, None).unwrap_err();
    assert!(e.starts_with("StinStudio Instruments has no parameter `reverb` ("), "{e}");
}

#[test]
fn a_sampler_channel_takes_its_sample_editor_knobs() {
    let d = tmp("ch-sampler-param");
    let (h, _, src) = with_a_clip(&d);
    let id = control(&h, "channels", &json!({ "sample": src }), None, None).unwrap()["added"].as_u64().unwrap();
    control(&h, "channels", &json!({ "ch": id, "param": "semi", "value": -12 }), None, None).unwrap();
    control(&h, "channels", &json!({ "ch": id, "param": "reverse", "value": 1 }), None, None).unwrap();
    let c = chan(&h, id);
    let wave_engine::ChannelSrc::Sample { sampler, .. } = &c.src else { panic!("not a sampler") };
    assert_eq!((sampler.semi, sampler.reverse), (-12, true));
    let e = control(&h, "channels", &json!({ "ch": id, "param": "zzz", "value": 1 }), None, None).unwrap_err();
    assert!(e.starts_with("the sampler has no parameter `zzz` (start, end: 0..1;"), "{e}");
}

#[test]
fn a_channel_joins_a_group_and_the_group_is_bounded() {
    let h = Headless::new(Project::sketch());
    let id = h.engine().project().channels[0].id;
    let r = control(&h, "channels", &json!({ "ch": id, "group": "Drums" }), None, None).unwrap();
    assert!(r["revision"].is_u64(), "{r}");
    assert_eq!(chan(&h, id).group.as_deref(), Some("Drums"));
    // "" clears the group
    control(&h, "channels", &json!({ "ch": id, "group": "" }), None, None).unwrap();
    assert_eq!(chan(&h, id).group, None);
    let e = control(&h, "channels", &json!({ "ch": id, "group": "x".repeat(41) }), None, None).unwrap_err();
    assert_eq!(e, "a group name has at most 40 characters", "{e}");
}

#[test]
fn a_channel_is_removed_by_its_id_and_an_unknown_one_is_named() {
    let h = Headless::new(Project::sketch());
    let id = h.engine().project().channels[0].id;
    let n = h.engine().project().channels.len();
    control(&h, "channels", &json!({ "remove": id }), None, None).unwrap();
    assert_eq!(h.engine().project().channels.len(), n - 1);
    assert!(h.engine().project().channel(id).is_none());
    let e = control(&h, "channels", &json!({ "remove": 4242 }), None, None).unwrap_err();
    assert_eq!(e, "no channel 4242 (see `stinstudio channels`)", "{e}");
}

// ---------------------------------------------------------------- the pattern verb

#[test]
fn the_pattern_swing_is_a_percentage_and_lands_on_the_pattern() {
    let h = Headless::new(Project::sketch());
    let e = control(&h, "pattern", &json!({ "id": 1, "swing": 150 }), None, None).unwrap_err();
    assert_eq!(e, "--swing is 0..100 (%)", "{e}");
    control(&h, "pattern", &json!({ "id": 1, "swing": 25 }), None, None).unwrap();
    assert_eq!(h.engine().project().patterns.iter().find(|p| p.id == 1).unwrap().swing, 0.25);
}

#[test]
fn a_stamp_names_its_unknown_chord_and_its_out_of_range_root() {
    let h = Headless::new(Project::sketch());
    let e = control(&h, "pattern", &json!({ "id": 1, "ch": "Kick", "stamp": { "step": 0, "root": 60, "type": "nope" } }), None, None)
        .unwrap_err();
    assert!(e.starts_with("stamp: unknown chord type `nope` ("), "{e}");
    let e = control(&h, "pattern", &json!({ "id": 1, "ch": "Kick", "stamp": { "step": 0, "root": 126, "type": "maj7" } }), None, None)
        .unwrap_err();
    assert_eq!(e, "stamp: root 126 pushes the top voice past MIDI 127", "{e}");
    // a stamp that fits replaces the step's notes and names the chord
    let r =
        control(&h, "pattern", &json!({ "id": 1, "ch": "Kick", "stamp": { "step": 0, "root": 60, "type": "min" } }), None, None).unwrap();
    assert_eq!(r["notes"].as_array().unwrap().len(), 3, "{r}");
    assert_eq!(r["label"], json!("Cm"), "{r}");
    let p = h.engine().project();
    let kick = p.channels.iter().find(|c| c.name == "Kick").unwrap().id;
    let at_zero = p.patterns.iter().find(|pt| pt.id == 1).unwrap().notes.iter().filter(|n| n.ch == kick && n.step == 0.0).count();
    assert_eq!(at_zero, 3, "the chord replaced the step, nothing piled up");
}

// ---------------------------------------------------------------- takes & comps

#[test]
fn comp_clip_refusal_names_the_track_and_its_clips() {
    let d = tmp("comp-refusals");
    let (h, clip, _) = with_a_clip(&d);
    // a plain audio clip is not a comp clip
    let e = control(&h, "flatten_comp", &json!({ "clip": clip }), None, None).unwrap_err();
    assert_eq!(e, format!("clip {clip} is not a comp clip"), "{e}");
    // a track out of range, and a track with no takes
    let tracks = h.engine().project().tracks.len();
    let past = tracks as u64;
    // (the range check lives in comp_clip, so `comp` names it; `takes` itself filters)
    let e = control(&h, "comp", &json!({ "track": past }), None, None).unwrap_err();
    assert_eq!(e, format!("no track {past} (tracks are 0..{})", tracks - 1), "{e}");
    let e = control(&h, "takes", &json!({ "track": 1 }), None, None).unwrap_err();
    assert_eq!(e, "track 1 has no takes", "{e}");
    let e = control(&h, "takes", &json!({}), None, None).unwrap_err();
    assert_eq!(e, "`track` (whole number) is required", "{e}");
}

#[test]
fn takes_lists_the_comp_clips_of_a_track_in_timeline_beats() {
    let d = tmp("takes");
    let (h, clip, comp, takes) = with_a_comp(&d);
    let r = control(&h, "takes", &json!({ "track": 0 }), None, None).unwrap();
    let arr = r.as_array().unwrap();
    assert_eq!(arr.len(), 1, "{r}");
    let entry = &arr[0];
    assert_eq!(entry["clipId"], json!(clip), "{r}");
    assert_eq!(entry["compId"], json!(comp), "{r}");
    let listed: Vec<u64> = entry["takes"].as_array().unwrap().iter().map(|t| t["id"].as_u64().unwrap()).collect();
    assert_eq!(listed, takes, "{r}");
    // each take's `usedBeats` sums the regions that play it
    let used: Vec<f64> = entry["takes"].as_array().unwrap().iter().map(|t| t["usedBeats"].as_f64().unwrap()).collect();
    let len = entry["len"].as_f64().unwrap();
    assert!((used[0] - (len - 2.0)).abs() < 1e-9, "take 1 plays where take 2 is not on top: {entry}");
    assert!((used[1] - 2.0).abs() < 1e-9, "{entry}");
}

#[test]
fn comp_takes_a_whole_take_as_the_comp() {
    let d = tmp("comp-take");
    let (h, clip, _, [t1, t2]) = with_a_comp(&d);
    let r = control(&h, "comp", &json!({ "clip": clip, "take": t2 }), None, None).unwrap();
    assert_eq!(r["changed"], json!(["take"]), "{r}");
    let p = h.engine().project();
    let c = p.clips.iter().find(|c| c.id == clip).unwrap();
    let cp = p.comp(c.source).unwrap();
    assert!(cp.regions.iter().all(|rg| rg.take == t2), "{:?}", cp.regions);
    // an unknown take is named
    let e = control(&h, "comp", &json!({ "clip": clip, "take": 4242 }), None, None).unwrap_err();
    assert_eq!(e, "the comp has no take 4242", "{e}");
    let _ = t1;
}

#[test]
fn comp_regions_replace_the_comp_clipped_to_their_takes() {
    let d = tmp("comp-regions");
    let (h, clip, _, [t1, t2]) = with_a_comp(&d);
    // take 2 only spans 2 beats: a wider range plays the take only
    let r = control(&h, "comp", &json!({ "clip": clip, "regions": [{ "take": t2, "from": 0.0, "to": 100.0 }] }), None, None).unwrap();
    assert_eq!(r["changed"], json!(["regions"]), "{r}");
    let p = h.engine().project();
    let c = p.clips.iter().find(|c| c.id == clip).unwrap();
    let cp = p.comp(c.source).unwrap();
    assert_eq!(cp.regions.len(), 1, "{:?}", cp.regions);
    assert_eq!((cp.regions[0].take, cp.regions[0].from, cp.regions[0].to), (t2, 0.0, 2.0), "clipped to the take's extent");
    // a region list that is not an array, or one without its edges, is named
    let e = control(&h, "comp", &json!({ "clip": clip, "regions": "x" }), None, None).unwrap_err();
    assert_eq!(e, "`regions` must be an array of {take, from, to, xfadeMs?}", "{e}");
    let e = control(&h, "comp", &json!({ "clip": clip, "regions": [{ "take": t1 }] }), None, None).unwrap_err();
    assert_eq!(e, "each region needs `from`", "{e}");
}

#[test]
fn comp_crossfade_and_unused_takes() {
    let d = tmp("comp-xfade");
    let (h, clip, _, [t1, _]) = with_a_comp(&d);
    let r = control(&h, "comp", &json!({ "clip": clip, "xfadeMs": 40 }), None, None).unwrap();
    assert_eq!(r["changed"], json!(["xfade"]), "{r}");
    let p = h.engine().project();
    let c = p.clips.iter().find(|c| c.id == clip).unwrap();
    assert_eq!(p.comp(c.source).unwrap().xfade, 0.04);

    // only take 1 plays: removing the unused ones drops take 2 and says so
    control(&h, "comp", &json!({ "clip": clip, "regions": [{ "take": t1, "from": 0.0, "to": 100.0 }] }), None, None).unwrap();
    let r = control(&h, "comp", &json!({ "clip": clip, "removeUnused": true }), None, None).unwrap();
    assert_eq!(r["changed"], json!(["removeUnused"]), "{r}");
    let p = h.engine().project();
    let c = p.clips.iter().find(|c| c.id == clip).unwrap();
    let cp = p.comp(c.source).unwrap();
    assert_eq!(cp.takes.iter().map(|t| t.id).collect::<Vec<_>>(), [t1], "{:?}", cp.takes);
    assert!(cp.regions.iter().all(|rg| rg.take == t1), "{:?}", cp.regions);

    // nothing is unused any more: it says so instead of removing
    let r = control(&h, "comp", &json!({ "clip": clip, "removeUnused": true }), None, None).unwrap();
    assert_eq!(r["changed"], json!(["nothingUnused"]), "{r}");
    // an unknown take is named
    let e = control(&h, "comp", &json!({ "clip": clip, "take": 4242 }), None, None).unwrap_err();
    assert_eq!(e, "the comp has no take 4242", "{e}");
    let r = control(&h, "comp", &json!({ "clip": clip, "regions": [{ "take": 0, "from": 0.0, "to": 1.0 }] }), None, None);
    let _ = r; // regions with an unknown take are simply dropped by the clipping rule
    let e = control(&h, "comp", &json!({ "clip": clip }), None, None).unwrap_err();
    assert_eq!(e, "nothing to do: pass regions, take, xfadeMs or removeUnused", "{e}");
}

#[test]
fn a_comp_that_would_play_no_take_is_refused() {
    let d = tmp("comp-empty");
    let (h, clip, _, [t1, _]) = with_a_comp(&d);
    // drop every region, then ask to remove the takes none of them plays
    control(&h, "comp", &json!({ "clip": clip, "regions": [] }), None, None).unwrap();
    let e = control(&h, "comp", &json!({ "clip": clip, "removeUnused": true }), None, None).unwrap_err();
    assert_eq!(e, "the comp plays no take; keep at least one", "{e}");
    let _ = t1;
}

// ---------------------------------------------------------------- tune to reference

#[test]
fn tune_ref_switches_a_clip_to_a_recording_and_back() {
    let d = tmp("tune-ref");
    let (h, clip, src) = with_a_clip(&d);
    let rev = h.engine().revision();
    let r = control(
        &h,
        "tune_ref",
        &json!({ "clipId": clip, "reference": src, "correction": 80, "key": 2, "scale": 5, "octave": -12, "speed": 200 }),
        None,
        None,
    )
    .unwrap();
    assert!(r["revision"].as_u64().unwrap() > rev, "{r}");
    let tune = clip_of(&h, clip).tune.clone().unwrap();
    let rf = tune.reference.as_ref().unwrap();
    assert_eq!((rf.source, rf.key, rf.scale, rf.octave, rf.speed), (src, 2, 5, Some(-12), Some(200.0)));
    assert_eq!(rf.correction, 0.8, "80 % of the range");
    // `off` clears the reference; with nothing else edited the clip stops being pitch-edited
    control(&h, "tune_ref", &json!({ "clipId": clip, "off": true }), None, None).unwrap();
    let clip_now = clip_of(&h, clip);
    assert!(clip_now.tune.is_none(), "an empty tune is dropped entirely");
}

#[test]
fn tune_ref_keeps_what_it_had_and_names_its_missing_reference() {
    let d = tmp("tune-ref-keep");
    let (h, clip, src) = with_a_clip(&d);
    control(&h, "tune_ref", &json!({ "clipId": clip, "reference": src, "correction": 80, "speed": 200 }), None, None).unwrap();
    // a second call naming only the key keeps the percentages and the reference
    control(&h, "tune_ref", &json!({ "clipId": clip, "key": 9 }), None, None).unwrap();
    let tune = clip_of(&h, clip).tune.unwrap();
    let rf = tune.reference.as_ref().unwrap();
    assert_eq!((rf.source, rf.correction, rf.speed, rf.key), (src, 0.8, Some(200.0), 9));
    // `octave` "auto" clears a set octave
    control(&h, "tune_ref", &json!({ "clipId": clip, "octave": "auto" }), None, None).unwrap();
    let tune = clip_of(&h, clip).tune.unwrap();
    let rf = tune.reference.as_ref().unwrap();
    assert_eq!(rf.octave, None);
}

#[test]
fn tune_ref_refuses_a_clip_without_a_reference_and_out_of_range_percentages() {
    let d = tmp("tune-ref-bad");
    let (h, clip, _) = with_a_clip(&d);
    let e = control(&h, "tune_ref", &json!({ "clipId": clip }), None, None).unwrap_err();
    assert_eq!(e, "`reference` (source id) or `melodyChannel` is required", "{e}");
    let e = control(&h, "tune_ref", &json!({ "clipId": 4242, "reference": 1 }), None, None).unwrap_err();
    assert_eq!(e, "no clip 4242", "{e}");
    let e = control(&h, "tune_ref", &json!({}), None, None).unwrap_err();
    assert_eq!(e, "`clipId` (whole number) is required", "{e}");
    for (bad, why) in [
        ("correction", "`correction` is a percentage 0..100"),
        ("vibrato", "`vibrato` is a percentage 0..100"),
        ("influence", "`influence` is a percentage 0..100"),
    ] {
        let e = control(&h, "tune_ref", &json!({ "clipId": clip, "reference": 1, bad: 150 }), None, None).unwrap_err();
        assert_eq!(e, why, "{bad}: {e}");
    }
    let e = control(&h, "tune_ref", &json!({ "clipId": clip, "reference": 1, "speed": 2000 }), None, None).unwrap_err();
    assert_eq!(e, "`speed` is 0..1000 ms", "{e}");
    let e = control(&h, "tune_ref", &json!({ "clipId": clip, "reference": 1, "octave": "up" }), None, None).unwrap_err();
    assert_eq!(e, "`octave` is auto or a whole number of semitones", "{e}");
}

#[test]
fn a_channel_over_the_clip_can_become_the_reference() {
    let d = tmp("tune-ref-melody");
    // the clip joins a sketch (one pattern, its channels), so a channel's notes can play over it
    let h = Headless::new(Project::sketch());
    let f = d.join("take.wav");
    wav(&f);
    let r = control(&h, "import", &json!({ "paths": [f.display().to_string()], "track": 6, "beat": 0 }), None, None).unwrap();
    let clip = r["clipIds"][0].as_u64().unwrap();
    // a synth channel with notes over the clip: its notes are the reference melody
    let id = control(&h, "channels", &json!({ "synth": "" }), None, None).unwrap()["added"].as_u64().unwrap();
    control(
        &h,
        "pattern",
        &json!({ "id": 1, "clear": true, "ch": id, "notes": [{ "step": 0.0, "len": 2.0, "p": 60 }, { "step": 2.0, "len": 2.0, "p": 64 }] }),
        None,
        None,
    )
    .expect("the notes land on the sketch's first pattern");
    // the channel's notes play over the clip, so it can be picked as the melody reference
    control(&h, "melody_reference", &json!({ "clipId": clip, "channel": id }), None, None).expect("the melody is collected");
    control(&h, "tune_ref", &json!({ "clipId": clip, "melodyChannel": id }), None, None).expect("the melody becomes the reference");
    let tune = clip_of(&h, clip).tune.clone().unwrap();
    let rf = tune.reference.unwrap();
    assert!(rf.melody.is_some(), "the melody travels with the reference");
    assert_eq!(rf.influence, 1.0, "a melody gives every note its pitch: no scale share");
    assert_eq!(rf.source, 0, "a melody reference needs no recording");
}

// ---------------------------------------------------------------- the front door

#[test]
fn an_unknown_command_is_refused_with_the_catalog_hint() {
    let h = Headless::new(Project::empty());
    let e = control(&h, "zzz", &json!({}), None, None).unwrap_err();
    assert_eq!(e, "UNKNOWN_COMMAND: `zzz` (see `stinstudio catalog`)", "{e}");
}

#[test]
fn a_hybrid_plays_a_source_of_the_project_and_lets_it_go() {
    let mut p = Project::empty();
    p.sources.push(wave_engine::Source {
        id: 77,
        name: "my loop".into(),
        color: "#fff".into(),
        path: "my-loop.wav".into(),
        dur: 2.0,
        sr: 48000,
        ch: 2,
        peak_db: -3.0,
    });
    let h = Headless::new(p);
    let id = control(&h, "channels", &json!({ "hybrid": "Glass Bell" }), None, None).unwrap()["added"].as_u64().unwrap();
    let r = control(&h, "channels", &json!({ "ch": id, "sample": "My Loop" }), None, None).unwrap();
    let wave_engine::ChannelSrc::Hybrid { hybrid } = &chan(&h, id).src else { panic!("not a Hybrid") };
    assert_eq!(hybrid.sample, Some(77), "{r}");
    assert_eq!(hybrid.synth.preset, None, "another recording is no longer the factory preset");
    let e = control(&h, "channels", &json!({ "ch": id, "sample": "nope" }), None, None).unwrap_err();
    assert!(e.starts_with("no source `nope`"), "{e}");
    // a source id sets the layer too, and adds no Sampler next to it
    let before = h.engine().project().channels.len();
    control(&h, "channels", &json!({ "ch": id, "sample": 77 }), None, None).unwrap();
    assert_eq!(h.engine().project().channels.len(), before);
    assert!(control(&h, "channels", &json!({ "ch": id, "sample": 78 }), None, None).unwrap_err().starts_with("no source 78"));
    control(&h, "channels", &json!({ "ch": id, "sample": "none" }), None, None).unwrap();
    let wave_engine::ChannelSrc::Hybrid { hybrid } = &chan(&h, id).src else { panic!("not a Hybrid") };
    assert_eq!(hybrid.sample, None);
    // only a Hybrid has a sample layer
    let s = control(&h, "channels", &json!({ "synth": "" }), None, None).unwrap()["added"].as_u64().unwrap();
    assert!(control(&h, "channels", &json!({ "ch": s, "sample": "my loop" }), None, None).unwrap_err().contains("is not a Hybrid"));
}

#[test]
fn session_verbs_launch_known_slots_and_quantize_through_the_op() {
    let h = Headless::new(Project::sketch());
    // the launch quantization is an edit: it works on a project file and is one undo step
    let r = control(&h, "session_quantize", &json!({ "quantize": "twoBars" }), None, None).unwrap();
    assert!(r["revision"].is_u64(), "{r}");
    assert_eq!(h.engine().project().stin.session.quantize, wave_engine::LaunchQuantize::TwoBars);
    let e = control(&h, "session_quantize", &json!({ "quantize": "often" }), None, None).unwrap_err();
    assert!(e.contains("twoBars"), "{e}");
    // launching plays: it needs the running app, and refuses what the grid does not hold
    assert!(control(&h, "session_launch", &json!({ "clipId": 1 }), None, None).unwrap_err().starts_with("NEEDS_APP"));
    let live = Live(&h);
    let e = control(&live, "session_launch", &json!({ "clipId": 999_999 }), None, None).unwrap_err();
    assert_eq!(e, "no Session slot holds clip 999999", "{e}");
    let e = control(&live, "session_launch_scene", &json!({ "sceneId": 999_999 }), None, None).unwrap_err();
    assert_eq!(e, "no scene with id 999999", "{e}");
    let e = control(&live, "session_stop", &json!({ "track": 9999 }), None, None).unwrap_err();
    assert_eq!(e, "no Session track 9999", "{e}");
    assert_eq!(control(&live, "session_stop", &json!({ "track": 0 }), None, None).unwrap(), json!({ "stopped": true }));
    assert_eq!(control(&live, "session_stop_all", &json!({}), None, None).unwrap(), json!({ "stopped": true }));
    assert_eq!(control(&live, "session_back_to_arrangement", &json!({}), None, None).unwrap(), json!({ "back": true }));
}
