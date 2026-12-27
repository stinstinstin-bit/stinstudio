//! Plugin-instrument channels (a hosted VST3 in the Channel Rack) from the engine's side,
//! with a stand-in factory: the project format, validation, instances made and released as
//! channels come and go, sample-accurate notes from patterns, live keys and auditions, the
//! render's own offline instance, saved state, and a plugin that does not load.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use wave_engine::midi::MidiMsg;
use wave_engine::*;

const SR: u32 = 48000;
const BLOCK: usize = 256;

/// Holds a level per sounding note (velocity × `level`); outputs their sum as DC on both
/// sides. `level` comes from the state ("level=0.5").
struct Toy {
    level: f32,
    on: Vec<(i32, f32)>,
    events: Arc<Mutex<Vec<InstMsg>>>,
    editor_key: Arc<AtomicBool>,
    /// What the host set through `set_plugin_param` (parameter 0 is `level`).
    params: Arc<Mutex<Vec<(u32, f32)>>>,
}

impl Instrument for Toy {
    fn prepare(&mut self, _: f32, _: usize) {}
    fn process(&mut self, events: &[InstEvent], l: &mut [f32], r: &mut [f32], _: &ProcessCtx) {
        let mut next = 0;
        let editor_level = if self.editor_key.load(Relaxed) { self.level } else { 0.0 };
        for i in 0..l.len() {
            while next < events.len() && events[next].offset as usize == i {
                let e = events[next];
                self.events.lock().unwrap().push(e.msg);
                match e.msg {
                    InstMsg::NoteOn { vel, id, .. } => self.on.push((id, vel)),
                    InstMsg::NoteOff { id, .. } => self.on.retain(|n| n.0 != id),
                    _ => {}
                }
                next += 1;
            }
            let v = editor_level + self.on.iter().map(|n| n.1 * self.level).sum::<f32>();
            l[i] = v;
            r[i] = v;
        }
    }
    fn set_plugin_param(&mut self, param_id: u32, normalized: f32) {
        self.params.lock().unwrap().push((param_id, normalized));
        if param_id == 0 {
            self.level = normalized;
        }
    }
}

#[derive(Default)]
struct Factory {
    live: AtomicUsize,
    offline: AtomicUsize,
    released: Mutex<Vec<Id>>,
    /// What `state` reports for a live channel (as if its editor had changed it).
    state: Mutex<Option<String>>,
    events: Arc<Mutex<Vec<InstMsg>>>,
    editor_key: Arc<AtomicBool>,
    params: Arc<Mutex<Vec<(u32, f32)>>>,
    /// New instances no longer start (as a plugin whose separate process cannot start).
    broken: AtomicBool,
}

impl PluginFactory for Factory {
    fn create(&self, _: Id, p: &PluginRef, _: f32, _: usize, _: bool) -> Result<Box<dyn Processor>, String> {
        Err(format!("{} is an instrument", p.name))
    }
    fn create_instrument(&self, _: Id, p: &PluginRef, _: f32, _: usize, live: bool) -> Result<Box<dyn Instrument>, String> {
        if p.cid == "missing" {
            return Err(format!("{} is not installed", p.name));
        }
        if self.broken.load(Relaxed) {
            return Err(format!("{}: the plugin process could not start", p.name));
        }
        let level = p.state.as_deref().and_then(|s| s.strip_prefix("level=")).and_then(|v| v.parse().ok()).unwrap_or(1.0);
        if live { &self.live } else { &self.offline }.fetch_add(1, Relaxed);
        Ok(Box::new(Toy {
            level,
            on: vec![],
            events: Arc::clone(&self.events),
            editor_key: Arc::clone(&self.editor_key),
            params: Arc::clone(&self.params),
        }))
    }
    fn release(&self, id: Id) {
        self.released.lock().unwrap().push(id);
    }
    fn state(&self, _: Id) -> Option<String> {
        self.state.lock().unwrap().clone()
    }
    /// The toy lists parameters 0 (level) and 1.
    fn has_plugin_param(&self, _: Id, param_id: u32) -> bool {
        param_id <= 1
    }
}

fn plugin(cid: &str, state: Option<&str>) -> PluginRef {
    PluginRef {
        format: "vst3".into(),
        path: "C:\\Program Files\\Common Files\\VST3\\Toy.vst3".into(),
        cid: cid.into(),
        name: "Toy Synth".into(),
        vendor: "Test".into(),
        state: state.map(Into::into),
    }
}

/// An empty project (no master limiter) with one plugin channel and one pattern clip.
fn song(state: Option<&str>, notes: &[(f32, f32, u8)], beats: f64) -> (Project, Id) {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    let id = p.alloc_id();
    p.channels.push(Channel::new(id, "Toy", "#9b7cf8", ChannelSrc::Plugin { plugin: plugin("0011", state) }));
    let pid = p.alloc_id();
    p.patterns = vec![Pattern {
        id: pid,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: beats,
        min_len: beats,
        bar: 4.0,
        notes: notes.iter().map(|&(s, l, k)| Note::new(id, s, l, Some(k))).collect(),
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    let cid = p.alloc_id();
    p.clips = vec![Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: cid,
        track: 0,
        start: 0.0,
        len: beats,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: pid,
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
        root: 60,
        group: None,
    }];
    (p, id)
}

fn run(rt: &mut Rt, frames: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
    let mut out = Vec::with_capacity(frames);
    let mut done = 0;
    while done < frames {
        let n = BLOCK.min(frames - done);
        rt.process(&mut l[..n], &mut r[..n], None);
        out.extend_from_slice(&l[..n]);
        done += n;
    }
    out
}

fn first_sound(x: &[f32]) -> Option<usize> {
    x.iter().position(|v| v.abs() > 1e-6)
}

#[test]
fn plugin_channels_round_trip_as_kind_plugin() {
    let (p, id) = song(Some("level=0.5"), &[], 4.0);
    let json = serde_json::to_value(&p).unwrap();
    let ch = json["channels"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap();
    assert_eq!(ch["kind"], "plugin");
    assert_eq!(ch["plugin"]["cid"], "0011");
    assert_eq!(ch["plugin"]["state"], "level=0.5");
    let back: Project = serde_json::from_value(json).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.channel(id).unwrap().plugin().unwrap().name, "Toy Synth");
}

#[test]
fn put_channel_refuses_formats_and_references_that_cannot_be_hosted() {
    let (p, id) = song(None, &[], 4.0);
    let e = Engine::new(p, Arc::new(Factory::default()));
    let mut c = e.project().channel(id).unwrap().clone();
    let ChannelSrc::Plugin { plugin } = &mut c.src else { unreachable!() };
    plugin.format = "lv2".into();
    let err = e.apply(&[Op::PutChannel { channel: c.clone(), index: None }], false, None).unwrap_err();
    assert!(err.to_string().contains("VST3 and CLAP only"), "{err}");
    let ChannelSrc::Plugin { plugin } = &mut c.src else { unreachable!() };
    plugin.format = "clap".into();
    assert!(e.apply(&[Op::PutChannel { channel: c.clone(), index: None }], false, None).is_ok());
    let ChannelSrc::Plugin { plugin } = &mut c.src else { unreachable!() };
    plugin.format = "vst3".into();
    plugin.cid = " ".into();
    assert!(e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).is_err());
}

#[test]
fn a_render_plays_pattern_notes_on_the_offline_instance_sample_accurately() {
    // a note on beat 1 starts exactly one beat in and lasts one beat
    let (p, _) = song(Some("level=0.5"), &[(4.0, 4.0, 60)], 4.0);
    let beat = (60.0 / p.bpm * f64::from(SR)).round() as usize;
    let f = Arc::new(Factory::default());
    let e = Engine::new(p, f.clone());
    let x = e.render(0.0, 4.0, 0.0, SR).unwrap();
    let l: Vec<f32> = x.chunks(2).map(|s| s[0]).collect();
    let on = first_sound(&l).expect("the note sounds");
    assert_eq!(on, beat, "note-on lands on its sample");
    let off = l.iter().rposition(|v| v.abs() > 1e-6).unwrap() + 1;
    assert_eq!(off, 2 * beat, "note-off one beat later");
    assert!((l[on + 100] - 0.5).abs() < 1e-5, "velocity 1 × state level 0.5 at unity: {}", l[on + 100]);
    assert_eq!(f.offline.load(Relaxed), 1, "the render made its own instance");
    assert_eq!(f.live.load(Relaxed), 0, "and did not touch a live one");
}

#[test]
fn the_channel_fader_pan_and_mute_shape_the_instruments_output() {
    let (mut p, id) = song(None, &[(0.0, 4.0, 60)], 4.0);
    let c = p.channels.iter_mut().find(|c| c.id == id).unwrap();
    c.pan = 1.0;
    let x = Engine::new(p.clone(), Arc::new(Factory::default())).render(0.0, 1.0, 0.0, SR).unwrap();
    let mid = (SR as usize / 4) * 2;
    assert!(x[mid].abs() < 1e-6 && x[mid + 1] > 0.9, "hard right: {} {}", x[mid], x[mid + 1]);
    p.channels.iter_mut().find(|c| c.id == id).unwrap().mute = true;
    let x = Engine::new(p, Arc::new(Factory::default())).render(0.0, 1.0, 0.0, SR).unwrap();
    assert!(x.iter().all(|v| v.abs() < 1e-6), "muted");
}

#[test]
fn live_keys_auditions_and_the_wheel_reach_the_live_instance() {
    let (p, id) = song(None, &[], 4.0);
    let f = Arc::new(Factory::default());
    let e = Engine::new(p, f.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    assert_eq!(f.live.load(Relaxed), 1, "a live instance per plugin channel");
    e.midi_configure(Some(id), true);
    assert!(first_sound(&run(&mut rt, BLOCK * 4)).is_none());
    e.midi_event(MidiMsg::NoteOn { ch: 0, key: 60, vel: 127 });
    e.midi_event(MidiMsg::ModWheel { ch: 0, value: 127 });
    e.midi_event(MidiMsg::Sustain { ch: 0, down: true });
    let held = run(&mut rt, BLOCK * 4);
    assert!(held.iter().any(|v| *v > 0.9), "the held key sounds");
    e.midi_event(MidiMsg::NoteOff { ch: 0, key: 60 });
    run(&mut rt, BLOCK);
    let ev = f.events.lock().unwrap().clone();
    assert!(ev.contains(&InstMsg::Control { cc: 1, value: 1.0 }), "{ev:?}");
    assert!(ev.contains(&InstMsg::Control { cc: 64, value: 1.0 }), "the pedal goes to the plugin: {ev:?}");
    assert!(ev.iter().any(|m| matches!(m, InstMsg::NoteOff { key: 60, .. })), "{ev:?}");
    assert!(first_sound(&run(&mut rt, BLOCK)).is_none(), "the toy has no release");
    // a Channel Rack / piano-roll audition
    e.note_audition(id, Some(64), 1.0, None).unwrap();
    assert!(first_sound(&run(&mut rt, BLOCK * 2)).is_some(), "the audition sounds");
}

#[test]
fn the_plugin_editors_keyboard_sounds_before_any_host_note() {
    let (mut p, id) = song(None, &[], 4.0);
    let insert = p.inserts[1].id;
    let fader = 0.5;
    p.inserts[1].vol = fader;
    p.channels.iter_mut().find(|c| c.id == id).unwrap().insert = Some(insert);
    let f = Arc::new(Factory::default());
    let e = Engine::new(p, f.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    assert!(first_sound(&run(&mut rt, BLOCK * 2)).is_none());
    // The editor plays a note inside the plugin without sending a note to the host.
    f.editor_key.store(true, Relaxed);
    let out = run(&mut rt, BLOCK * 4);
    let last = *out.last().unwrap();
    assert!((last - fader_gain(fader)).abs() < 1e-5, "the editor reaches the channel's assigned mixer insert: {last}");
    assert!(f.events.lock().unwrap().is_empty());
}

#[test]
fn instances_follow_the_channel_and_its_plugin_not_its_name_or_state() {
    let (p, id) = song(None, &[], 4.0);
    let f = Arc::new(Factory::default());
    let e = Engine::new(p, f.clone());
    let _rt = e.create_rt(SR as f32, BLOCK);
    assert_eq!(f.live.load(Relaxed), 1);
    // renaming, a new volume or a stale state keep the running instance
    let mut c = e.project().channel(id).unwrap().clone();
    c.name = "Lead".into();
    c.vol = 0.5;
    if let ChannelSrc::Plugin { plugin } = &mut c.src {
        plugin.state = Some("level=0.1".into());
    }
    e.apply(&[Op::PutChannel { channel: c.clone(), index: None }], false, None).unwrap();
    assert_eq!(f.live.load(Relaxed), 1, "same plugin: same instance");
    // another plugin: a new instance, the old one released
    if let ChannelSrc::Plugin { plugin } = &mut c.src {
        plugin.cid = "0022".into();
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    assert_eq!(f.live.load(Relaxed), 2);
    assert_eq!(*f.released.lock().unwrap(), vec![id]);
    // removed, then back by undo
    e.apply(&[Op::RemoveChannel { id }], false, None).unwrap();
    assert_eq!(f.released.lock().unwrap().len(), 2);
    assert!(e.undo());
    assert_eq!(f.live.load(Relaxed), 3, "undo brings an instance back");
}

#[test]
fn saving_stores_the_live_instances_state_in_the_channel() {
    let (p, id) = song(Some("level=0.5"), &[], 4.0);
    let f = Arc::new(Factory::default());
    let e = Engine::new(p, f.clone());
    let _rt = e.create_rt(SR as f32, BLOCK);
    *f.state.lock().unwrap() = Some("level=0.25".into());
    let d = std::env::temp_dir().join(format!("wave-plugin-inst-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("song.wave");
    e.save(&path).unwrap();
    let back = Engine::new(Project::empty(), Arc::new(NoPlugins));
    back.open(&path).unwrap();
    assert_eq!(back.project().channel(id).unwrap().plugin().unwrap().state.as_deref(), Some("level=0.25"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_plugin_that_does_not_load_is_reported_by_channel_and_kept_intact() {
    let (mut p, id) = song(Some("bWlzc2luZw=="), &[(0.0, 4.0, 60)], 4.0);
    if let ChannelSrc::Plugin { plugin } = &mut p.channels.iter_mut().find(|c| c.id == id).unwrap().src {
        plugin.cid = "missing".into();
    }
    let f = Arc::new(Factory::default());
    let e = Engine::new(p, f.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let err = e.state().fx_errors.get(&id).cloned().expect("an error under the channel id");
    assert!(err.contains("not installed"), "{err}");
    e.play(0.0);
    assert!(first_sound(&run(&mut rt, SR as usize / 2)).is_none(), "silent, not a crash");
    // the render of a project with it is silent for that channel, not an error
    assert!(e.render(0.0, 1.0, 0.0, SR).is_ok());
    let d = std::env::temp_dir().join(format!("wave-plugin-missing-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("song.wave");
    e.save(&path).unwrap();
    let back = Engine::new(Project::empty(), Arc::new(NoPlugins));
    back.open(&path).unwrap();
    assert_eq!(back.project().channel(id).unwrap().plugin().unwrap().state.as_deref(), Some("bWlzc2luZw=="));
    // removing the channel clears its error
    e.apply(&[Op::RemoveChannel { id }], false, None).unwrap();
    assert!(!e.state().fx_errors.contains_key(&id));
    let _ = std::fs::remove_dir_all(&d);
}

/// A reload whose new instance does not start (another hosting choice, a crashed process)
/// leaves the channel silent with its error and says so: the old instance does not play on.
#[test]
fn a_reload_that_cannot_start_the_new_instance_silences_the_old_one() {
    let (p, id) = song(None, &[], 4.0);
    let f = Arc::new(Factory::default());
    let e = Engine::new(p, f.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.midi_configure(Some(id), true);
    e.midi_event(MidiMsg::NoteOn { ch: 0, key: 60, vel: 127 });
    assert!(run(&mut rt, BLOCK * 2).iter().any(|v| *v > 0.9), "the held key sounds");
    // a working reload keeps the channel and makes one new instance
    e.reload_plugin(id).unwrap();
    assert_eq!(f.live.load(Relaxed), 2);
    assert_eq!(f.released.lock().unwrap().as_slice(), &[id], "the old instance's handle is let go");
    f.broken.store(true, Relaxed);
    e.midi_event(MidiMsg::NoteOn { ch: 0, key: 62, vel: 127 });
    run(&mut rt, BLOCK);
    let err = e.reload_plugin(id).expect_err("the reload reports that the new instance did not start");
    assert!(err.contains("could not start"), "{err}");
    assert_eq!(e.state().fx_errors.get(&id), Some(&err));
    assert!(first_sound(&run(&mut rt, BLOCK * 4)).is_none(), "the old instance stopped playing");
    assert!(e.project().channel(id).is_some(), "the channel stays");
    // once it starts again, Reload brings it back
    f.broken.store(false, Relaxed);
    e.reload_plugin(id).unwrap();
    assert!(!e.state().fx_errors.contains_key(&id));
    e.midi_event(MidiMsg::NoteOn { ch: 0, key: 64, vel: 127 });
    assert!(run(&mut rt, BLOCK * 2).iter().any(|v| *v > 0.9), "the new instance sounds");
}

#[test]
fn a_stop_and_replay_ends_every_sounding_note() {
    let (p, _) = song(None, &[(0.0, 64.0, 60)], 16.0);
    let f = Arc::new(Factory::default());
    let e = Engine::new(p, f.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.play(0.0);
    assert!(first_sound(&run(&mut rt, BLOCK * 8)).is_some());
    e.play(8.0);
    run(&mut rt, BLOCK * 4);
    let ev = f.events.lock().unwrap().clone();
    assert!(ev.iter().any(|m| matches!(m, InstMsg::NoteOff { key: 60, .. })), "the jump ended the held note: {ev:?}");
    assert!(first_sound(&run(&mut rt, BLOCK * 4)).is_none(), "nothing plays from beat 8");
}

// ---- automation and MIDI learn of the instrument's parameters (`AutoTarget::PluginInst`) ----

/// An automation of parameter `param_id` of channel `chan`'s plugin from `from` to `to` over
/// `beats`, played by a clip on track 0 from the song start.
fn automate(p: &mut Project, chan: Id, param_id: u32, from: f32, to: f32, beats: f64) -> (Id, Id) {
    let aid = p.alloc_id();
    p.automations.push(Automation {
        id: aid,
        name: "Level".into(),
        color: "#eba9cf".into(),
        target: AutoTarget::PluginInst { chan_id: chan, param_id },
        points: vec![AutoPoint::at(0.0, from), AutoPoint::at(beats, to)],
    });
    let cid = p.alloc_id();
    let mut clip = p.clips[0].clone();
    clip.id = cid;
    clip.kind = ClipKind::Auto;
    clip.source = aid;
    clip.len = beats;
    p.clips.push(clip);
    (aid, cid)
}

#[test]
fn the_target_round_trips_as_plugin_inst_and_older_targets_still_load() {
    let t = AutoTarget::PluginInst { chan_id: 12, param_id: 7 };
    let v = serde_json::to_value(&t).unwrap();
    assert_eq!(v, serde_json::json!({"kind": "pluginInst", "chanId": 12, "paramId": 7}));
    assert_eq!(serde_json::from_value::<AutoTarget>(v).unwrap(), t);
    let old: AutoTarget = serde_json::from_value(serde_json::json!({"kind": "plugin", "fxId": 3, "paramId": 1})).unwrap();
    assert_eq!(old, AutoTarget::Plugin { fx_id: 3, param_id: 1 });
}

#[test]
fn an_export_plays_the_envelope_into_the_instruments_parameter() {
    // one held note over 4 beats; the envelope ramps the toy's level 0 -> 1 under it
    let (mut p, id) = song(None, &[(0.0, 16.0, 60)], 4.0);
    automate(&mut p, id, 0, 0.0, 1.0, 4.0);
    let beat = (60.0 / p.bpm * f64::from(SR)).round() as usize;
    let f = Arc::new(Factory::default());
    let e = Engine::new(p.clone(), f.clone());
    let x = e.render(0.0, 4.0, 0.0, SR).unwrap();
    let l: Vec<f32> = x.chunks(2).map(|s| s[0]).collect();
    assert_eq!(f.offline.load(Relaxed), 1, "the export's own instance played it");
    for k in 1..4 {
        let want = k as f32 / 4.0;
        let got = l[k * beat];
        assert!((got - want).abs() < 0.02, "beat {k}: level {got}, the envelope says {want}");
    }
    assert!(l[100] < 0.02, "it starts where the envelope does: {}", l[100]);
    // without the clip the level is the state's (1), all the way
    let mut q = p.clone();
    q.clips.retain(|c| c.kind != ClipKind::Auto);
    let x = Engine::new(q, Arc::new(Factory::default())).render(0.0, 4.0, 0.0, SR).unwrap();
    assert!((x[2 * beat * 2] - 1.0).abs() < 1e-5);
}

#[test]
fn the_envelope_reaches_the_live_instance_while_playing() {
    let (mut p, id) = song(None, &[(0.0, 16.0, 60)], 4.0);
    automate(&mut p, id, 1, 0.25, 0.25, 4.0);
    let f = Arc::new(Factory::default());
    let e = Engine::new(p, f.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    run(&mut rt, BLOCK * 4);
    assert!(f.params.lock().unwrap().is_empty(), "stopped: the envelope writes nothing");
    e.play(0.0);
    run(&mut rt, BLOCK * 8);
    let sent = f.params.lock().unwrap().clone();
    assert!(!sent.is_empty() && sent.iter().all(|&(q, v)| q == 1 && (v - 0.25).abs() < 1e-6), "{sent:?}");
}

#[test]
fn an_automation_of_a_parameter_the_plugin_does_not_list_is_refused() {
    let (p, id) = song(None, &[], 4.0);
    let e = Engine::new(p, Arc::new(Factory::default()));
    let _rt = e.create_rt(SR as f32, BLOCK);
    let a = |chan_id, param_id| Op::PutAutomation {
        automation: Automation {
            id: 9000,
            name: "x".into(),
            color: "#eba9cf".into(),
            target: AutoTarget::PluginInst { chan_id, param_id },
            points: vec![AutoPoint::at(0.0, 0.5)],
        },
    };
    let err = e.apply(&[a(id, 5)], false, None).unwrap_err().to_string();
    assert!(err.starts_with(errors::ERR_INVALID_TARGET), "{err}");
    let err = e.apply(&[a(424242, 0)], false, None).unwrap_err().to_string();
    assert!(err.starts_with(errors::ERR_INVALID_TARGET), "not a plugin channel: {err}");
    e.apply(&[a(id, 0)], false, None).unwrap();
}

#[test]
fn a_lane_on_a_parameter_the_plugin_does_not_list_now_can_still_be_edited() {
    // saved where the plugin listed parameter 5; here it does not (missing or failed to load)
    let (mut p, id) = song(None, &[], 4.0);
    let (aid, _) = automate(&mut p, id, 5, 0.0, 1.0, 4.0);
    let e = Engine::new(p, Arc::new(Factory::default()));
    let _rt = e.create_rt(SR as f32, BLOCK);
    let mut a = e.project().automations.iter().find(|a| a.id == aid).unwrap().clone();
    a.points.push(AutoPoint::at(2.0, 0.3));
    a.name = "Renamed".into();
    e.apply(&[Op::PutAutomation { automation: a.clone() }], false, None).unwrap();
    assert_eq!(e.project().automations.iter().find(|x| x.id == aid).unwrap().points.len(), 3);
    // aiming the lane at another unlisted parameter is still refused
    a.target = AutoTarget::PluginInst { chan_id: id, param_id: 6 };
    let err = e.apply(&[Op::PutAutomation { automation: a }], false, None).unwrap_err().to_string();
    assert!(err.starts_with(errors::ERR_INVALID_TARGET), "{err}");
}

#[test]
fn removing_the_channel_or_replacing_its_plugin_drops_its_automations_and_bindings() {
    let (mut p, id) = song(None, &[(0.0, 16.0, 60)], 4.0);
    let (aid, clip) = automate(&mut p, id, 0, 0.0, 1.0, 4.0);
    // a channel volume automation stays: it does not name a plugin parameter
    let vol = p.alloc_id();
    p.automations.push(Automation {
        id: vol,
        name: "Vol".into(),
        color: "#eba9cf".into(),
        target: AutoTarget::ChanVol { id },
        points: vec![AutoPoint::at(0.0, 0.5)],
    });
    p.cc_maps.push(MidiMap {
        id: 77,
        cc: 20,
        target: AutoTarget::PluginInst { chan_id: id, param_id: 1 },
        min: 0.0,
        max: 1.0,
        enabled: true,
        curve: CcCurve::Linear,
        time_ms: 0,
    });
    let e = Engine::new(p, Arc::new(Factory::default()));
    let gone = |e: &Engine| {
        let p = e.project();
        !p.automations.iter().any(|a| a.id == aid) && !p.clips.iter().any(|c| c.id == clip) && p.cc_maps.is_empty()
    };
    // a new state (or a moved file) of the same plugin keeps them
    let mut c = e.project().channel(id).unwrap().clone();
    if let ChannelSrc::Plugin { plugin } = &mut c.src {
        plugin.state = Some("level=0.3".into());
        plugin.path = "D:\\Moved\\Toy.vst3".into();
    }
    e.apply(&[Op::PutChannel { channel: c.clone(), index: None }], false, None).unwrap();
    assert!(!gone(&e), "the same plugin class keeps its automation");
    // another plugin in the channel: its parameter ids mean something else
    if let ChannelSrc::Plugin { plugin } = &mut c.src {
        plugin.cid = "0022".into();
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    assert!(gone(&e), "replaced plugin: automation, its clip and the binding are gone");
    assert!(e.project().automations.iter().any(|a| a.id == vol), "the channel's own volume automation stays");
    assert!(e.undo());
    assert!(!gone(&e), "undo brings them back");
    // removing the channel takes them too
    e.apply(&[Op::RemoveChannel { id }], false, None).unwrap();
    assert!(gone(&e));
    assert!(e.undo());
    assert!(!gone(&e));
}

#[test]
fn a_learned_controller_drives_the_instruments_parameter_with_pickup() {
    let (p, id) = song(None, &[], 4.0);
    let f = Arc::new(Factory::default());
    let e = Engine::new(p, f.clone());
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let target = AutoTarget::PluginInst { chan_id: id, param_id: 1 };
    e.apply(
        &[Op::SetCcMaps {
            maps: vec![MidiMap { id: 1, cc: 20, target, min: 0.0, max: 1.0, enabled: true, curve: CcCurve::Linear, time_ms: 0 }],
        }],
        false,
        None,
    )
    .unwrap();
    e.midi_configure(None, true);
    e.cc_learn_arm(20, 0.5, None);
    let cc = |v: u8| e.midi_event(MidiMsg::Controller { ch: 0, cc: 20, value: v });
    cc(40); // below the parameter's 0.5: no pickup yet
    run(&mut rt, BLOCK * 4);
    assert!(f.params.lock().unwrap().is_empty(), "no write before the knob crosses the value");
    cc(100); // crosses 0.5: picks up and glides to 100/127
    run(&mut rt, BLOCK * 80);
    let last = f.params.lock().unwrap().last().copied();
    let (q, v) = last.expect("the glide reached the instrument");
    assert_eq!(q, 1);
    assert!((v - 100.0 / 127.0).abs() < 0.01, "landed at {v}");
    let n = f.params.lock().unwrap().len();
    run(&mut rt, BLOCK * 20);
    assert_eq!(f.params.lock().unwrap().len(), n, "a held value is not resent every block");
    // a hand on the generic slider (its handle id is the channel's) lets the controller go
    e.plugin_param_manual(id, 1, 0.2);
    run(&mut rt, BLOCK * 4);
    let n = f.params.lock().unwrap().len();
    cc(101);
    run(&mut rt, BLOCK * 20);
    assert_eq!(f.params.lock().unwrap().len(), n, "no crossing of the manual value, no write");
    cc(10);
    run(&mut rt, BLOCK * 20);
    assert!(f.params.lock().unwrap().len() > n, "pickup at the manual value");
}
