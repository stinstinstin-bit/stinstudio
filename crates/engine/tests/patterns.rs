//! Channels, the step sequencer and the piano roll: model, ops, migration and rendering.

use std::path::PathBuf;
use std::sync::Arc;

use wave_engine::*;

const SR: u32 = 48000;

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("wave-pat-{}-{}", std::process::id(), name));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// An empty project (the starter kit in the rack), no master limiter, one pattern on track 0.
fn one_pattern(notes: Vec<Note>, len: f64, swing: f32) -> Project {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    p.patterns = vec![Pattern {
        id: 1,
        name: "P".into(),
        color: "#4f8ef7".into(),
        len,
        min_len: len,
        bar: 4.0,
        notes,
        swing,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    p.clips = vec![clip(1, 0, 0.0, len, 1)];
    p
}

fn clip(id: Id, track: u32, start: f64, len: f64, pat: Id) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id,
        track,
        start,
        len,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: pat,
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
    }
}

/// A starter-kit channel by name (Kick, Clap, Hat, Snare).
fn chan(p: &Project, name: &str) -> Id {
    p.channels.iter().find(|c| c.name == name).unwrap().id
}

fn render(p: Project, beats: f64) -> Vec<f32> {
    Engine::new(p, Arc::new(NoPlugins)).render(0.0, beats, 0.0, SR).unwrap()
}

fn left(x: &[f32]) -> Vec<f32> {
    x.as_chunks::<2>().0.iter().map(|f| f[0]).collect()
}

/// First frame whose level exceeds `thr`.
fn onset(x: &[f32], thr: f32) -> Option<usize> {
    left(x).iter().position(|v| v.abs() > thr)
}

#[test]
fn new_projects_start_with_the_starter_kit_as_samplers() {
    let p = Project::routed();
    assert_eq!(p.channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Kick", "Clap", "Hat", "Snare"]);
    for (c, (file, _)) in p.channels.iter().zip(STARTER_KIT) {
        // every channel is a plain sampler of a standard-library file the project lists
        let ChannelSrc::Sample { source, sampler, .. } = c.src else { panic!("{} is not a sampler", c.name) };
        assert_eq!(sampler, SamplerState::default());
        let src = p.sources.iter().find(|s| s.id == source).unwrap();
        assert_eq!(src.path, format!("lib:Standard/{file}"));
        assert!(c.vol == VOL_UNITY && c.pan == 0.0 && c.insert.is_none() && c.root == SAMPLE_ROOT);
    }
    assert!(p.next_id > p.channels.iter().map(|c| c.id).chain(p.sources.iter().map(|s| s.id)).max().unwrap());
    // and they sound without anything installed on the computer
    let k = chan(&p, "Kick");
    assert!(rms(&render(one_pattern(vec![Note::new(k, 0.0, 1.0, None)], 4.0, 0.0), 4.0)) > 0.01);
}

#[test]
fn velocity_scales_the_output() {
    for inst in ["Kick", "Snare"] {
        let p0 = Project::routed();
        let k = chan(&p0, inst);
        let loud = render(one_pattern(vec![Note::new(k, 0.0, 4.0, None)], 4.0, 0.0), 4.0);
        let mut n = Note::new(k, 0.0, 4.0, None);
        n.v = 0.5;
        let soft = render(one_pattern(vec![n], 4.0, 0.0), 4.0);
        let ratio = rms(&soft) / rms(&loud);
        assert!((ratio - 0.5).abs() < 1e-4, "{inst:?}: velocity 0.5 gave level ratio {ratio}");
        let mut n = Note::new(k, 0.0, 4.0, None);
        n.v = 0.0;
        assert!(rms(&render(one_pattern(vec![n], 4.0, 0.0), 4.0)) < 1e-9);
    }
}

#[test]
fn swing_moves_only_odd_sixteenths() {
    // the mapping itself
    for s in 0..32 {
        let off = swing_offset(s as f32, 1.0);
        if s % 2 == 1 {
            assert_eq!(off, 0.5, "step {s}");
        } else {
            assert_eq!(off, 0.0, "step {s}");
        }
        assert_eq!(swing_offset(s as f32, 0.0), 0.0);
        assert_eq!(swing_offset(s as f32 + 0.25, 1.0), 0.0, "off-grid notes stay");
    }
    assert!((swing_offset(3.0, 0.5) - 0.25).abs() < 1e-6);
    // and in the render: one kick per pattern, at step s, with 100 % swing
    let spb = 60.0 / 128.0;
    let step_frames = spb / 4.0 * SR as f64;
    for s in [0u32, 1, 2, 3, 6, 7] {
        let p0 = Project::routed();
        let k = chan(&p0, "Kick");
        let out = render(one_pattern(vec![Note::new(k, s as f32, 1.0, None)], 4.0, 1.0), 4.0);
        let at = onset(&out, 1e-4).unwrap() as f64;
        let want = (s as f64 + if s % 2 == 1 { 0.5 } else { 0.0 }) * step_frames;
        assert!((at - want).abs() <= 2.0, "step {s}: onset at {at}, expected {want}");
    }
}

#[test]
fn files_with_the_old_synthesised_instruments_open_as_samplers() {
    // a file written before channels existed: its notes say `inst` (kick, clap, hat, bass)
    let dir = tmp("migrate");
    let path = dir.join("demo_v1.wave");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/demo_v1.wave"), &path).unwrap();
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    assert!(e.open(&path).unwrap().is_empty());
    let p = e.project();
    // one sampler channel per instrument the song used, each note on its channel
    assert_eq!(p.channels.len(), 4);
    assert!(p.channels.iter().all(|c| matches!(c.src, ChannelSrc::Sample { .. })));
    let notes: Vec<&Note> = p.patterns.iter().flat_map(|pt| &pt.notes).collect();
    assert_eq!(notes.len(), 23);
    assert!(notes.iter().all(|n| p.channel(n.ch).is_some()));
    // the bass held its notes: it is the one sampler with its envelope on
    let gated: Vec<bool> = p.channels.iter().map(|c| matches!(c.src, ChannelSrc::Sample { sampler, .. } if sampler.env)).collect();
    assert_eq!(gated.iter().filter(|g| **g).count(), 1);
    assert!(rms(&e.render(0.0, 32.0, 0.0, SR).unwrap()) > 0.01);
    // a file with `"kind":"inst"` channels (after channels, before the standard library)
    let mut doc: serde_json::Value = serde_json::to_value(Project::routed()).unwrap();
    doc["channels"] = serde_json::json!([
        { "id": 1000, "name": "My Kick", "color": "#4f8ef7", "kind": "inst", "inst": "kick", "vol": 0.5, "pan": -0.25, "root": 60 },
        { "id": 1001, "name": "Bass", "color": "#7c8cf8", "kind": "inst", "inst": "bass", "root": 36 },
    ]);
    doc["sources"] = serde_json::json!([]);
    doc["patterns"] = serde_json::json!([{ "id": 1, "name": "P", "color": "#fff", "len": 4, "notes": [{ "ch": 1000, "step": 0, "len": 1 }, { "ch": 1001, "step": 4, "len": 4, "p": 33 }] }]);
    let q = Project::from_json(doc).unwrap();
    let kick = q.channel(1000).unwrap();
    // the channel keeps its name and mix; it now plays a sample the project lists
    assert_eq!((kick.name.as_str(), kick.vol, kick.pan), ("My Kick", 0.5, -0.25));
    let src = q.sources.iter().find(|s| Some(s.id) == kick.sample_source()).unwrap();
    assert!(src.path.starts_with("lib:Standard/kick"));
    assert!(q.next_id > q.sources.iter().map(|s| s.id).max().unwrap());
    assert_eq!(q.patterns[0].notes.len(), 2);
    // and reading it again changes nothing
    assert_eq!(Project::from_json(serde_json::to_value(&q).unwrap()).unwrap(), q);
}

#[test]
fn notes_of_unknown_channels_are_refused() {
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let bad = Pattern {
        id: 8,
        name: "x".into(),
        color: "#fff".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes: vec![Note::new(424242, 0.0, 1.0, None)],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    assert!(e.apply(&[Op::PutPattern { pattern: bad }], false, None).is_err());
}

/// A 1 s mono sine at `hz` written to a WAV.
fn sine_wav(path: &std::path::Path, hz: f64) {
    let spec = hound::WavSpec { channels: 1, sample_rate: SR, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..SR {
        w.write_sample((i as f64 / SR as f64 * hz * std::f64::consts::TAU).sin() as f32 * 0.5).unwrap();
    }
    w.finalize().unwrap();
}

/// Frequency from positive-going zero crossings of `x[a..b]`.
fn freq(x: &[f32], a: usize, b: usize) -> f64 {
    let s = &x[a..b];
    let ups: Vec<usize> = (1..s.len()).filter(|&i| s[i - 1] <= 0.0 && s[i] > 0.0).collect();
    (ups.len() - 1) as f64 / ((ups[ups.len() - 1] - ups[0]) as f64 / SR as f64)
}

#[test]
fn sampler_channel_plays_its_sample_at_the_note_pitch() {
    let dir = tmp("sampler");
    let wav = dir.join("a440.wav");
    sine_wav(&wav, 440.0);
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(&[wav], None).unwrap();
    let p = e.project();
    let id = p.next_id;
    let ch = Channel {
        func: Default::default(),
        midi_out: None,
        frozen: false,
        id,
        name: "A440".into(),
        color: "#47b8a8".into(),
        src: ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None },
        vol: VOL_UNITY,
        pan: 0.0,
        mute: false,
        solo: false,
        insert: None,
        root: SAMPLE_ROOT,
        group: None,
        harmony_of: None,
    };
    // no master limiter: a clean measurement
    let lim = p.inserts[0].fx.iter().map(|f| Op::RemoveFx { fx_id: f.id });
    e.apply(&lim.chain([Op::PutChannel { channel: ch, index: None }]).collect::<Vec<_>>(), false, None).unwrap();
    let cases = [
        (None, 440.0),
        (Some(SAMPLE_ROOT + 12), 880.0),
        (Some(SAMPLE_ROOT - 12), 220.0),
        (Some(SAMPLE_ROOT + 7), 440.0 * 2f64.powf(7.0 / 12.0)),
    ];
    for (k, (key, hz)) in cases.into_iter().enumerate() {
        let pat = Pattern {
            id: 50 + k as Id,
            name: "s".into(),
            color: "#fff".into(),
            len: 4.0,
            min_len: 4.0,
            bar: 4.0,
            notes: vec![Note::trigger(id, 0.0, key)],
            swing: 0.0,
            channel_loops: std::collections::BTreeMap::new(),
            channel_rates: std::collections::BTreeMap::new(),
            channel_loop_modes: std::collections::BTreeMap::new(),
            cc: Vec::new(),
            feel: Default::default(),
        };
        let c = clip(60 + k as Id, 0, 0.0, 4.0, pat.id);
        e.apply(
            &[Op::RemoveClips { ids: (60..70).collect() }, Op::PutPattern { pattern: pat }, Op::PutClips { clips: vec![c] }],
            false,
            None,
        )
        .unwrap();
        let out = left(&e.render(0.0, 1.0, 0.0, SR).unwrap());
        let got = freq(&out, 2000, 12000);
        assert!((got / hz - 1.0).abs() < 0.003, "key {key:?}: {got} Hz, want {hz}");
        // one-shot at unity: the level of the file (0.5 peak), not more
        let pk = out[2000..12000].iter().fold(0f32, |a, b| a.max(b.abs()));
        assert!((pk - 0.5).abs() < 0.01, "peak {pk}");
    }
}

#[test]
fn pattern_length_follows_its_notes_and_whole_clips_follow_it() {
    let p0 = Project::routed();
    let k = chan(&p0, "Kick");
    // a length sent by the caller is ignored: the notes reach into bar 2
    let mut p = one_pattern(vec![Note::new(k, 0.0, 1.0, None), Note::new(k, 20.0, 1.0, None)], 4.0, 0.0);
    p.clips[0].len = 8.0;
    p.clips.push(Clip { len: 16.0, ..clip(2, 1, 16.0, 16.0, 1) }); // two passes: sized on purpose
    p.clips.push(Clip { offset: 4.0, len: 4.0, ..clip(3, 2, 40.0, 4.0, 1) }); // second half only
    let e = Engine::new(p, Arc::new(NoPlugins));
    assert_eq!(e.project().patterns[0].len, 8.0, "derived on load from the last note");
    // deleting the note in bar 2: the pattern shrinks to one bar
    let mut pat = e.project().patterns[0].clone();
    pat.notes.truncate(1);
    pat.len = 64.0;
    e.apply(&[Op::PutPattern { pattern: pat.clone() }], false, None).unwrap();
    let p = e.project();
    let len = |p: &Project, id: Id| p.clips.iter().find(|c| c.id == id).unwrap().len;
    assert_eq!(p.patterns[0].len, 4.0);
    assert_eq!(len(&p, 1), 4.0, "a clip showing the whole pattern follows it");
    assert_eq!(len(&p, 2), 16.0);
    assert_eq!(len(&p, 3), 4.0);
    // "+ bar": an empty second bar kept on purpose (minLen), so the kick plays every 2 bars
    pat.min_len = 8.0;
    e.apply(&[Op::PutPattern { pattern: pat.clone() }], false, None).unwrap();
    assert_eq!(e.project().patterns[0].len, 8.0);
    assert_eq!(len(&e.project(), 1), 8.0);
    let out = left(&e.render(0.0, 8.0, 0.0, SR).unwrap());
    let spb = 60.0 / 128.0;
    let bar2 = (4.0 * spb * SR as f64) as usize;
    assert!(out[bar2..bar2 + 4000].iter().all(|v| v.abs() < 1e-6), "the empty bar is silent");
    // a note past the end grows it; minLen is whole bars and at least one
    pat.min_len = 0.5;
    pat.notes.push(Note::new(k, 40.0, 4.0, None));
    e.apply(&[Op::PutPattern { pattern: pat }], false, None).unwrap();
    let pt = &e.project().patterns[0];
    assert_eq!((pt.len, pt.min_len), (12.0, 4.0));
    // undo restores the length and the clip with it
    assert!(e.undo());
    assert_eq!(e.project().patterns[0].len, 8.0);
    assert_eq!(e.project().clips[0].len, 8.0);
}

#[test]
fn removing_a_pattern_removes_its_clips_and_undoes() {
    let e = Engine::new(Project::sketch(), Arc::new(NoPlugins));
    let before = e.project();
    let id = before.patterns[0].id;
    assert!(before.clips.iter().any(|c| c.kind == ClipKind::Pat && c.source == id));
    e.apply(&[Op::RemovePattern { id }], false, None).unwrap();
    let p = e.project();
    assert!(p.patterns.iter().all(|x| x.id != id));
    assert!(!p.clips.iter().any(|c| c.kind == ClipKind::Pat && c.source == id));
    assert!(e.apply(&[Op::RemovePattern { id }], false, None).is_err(), "an unknown pattern is refused");
    assert!(e.undo());
    assert_eq!(e.project(), before);
}

#[test]
fn notes_past_the_song_end_are_refused() {
    let p0 = Project::routed();
    let k = chan(&p0, "Kick");
    let e = Engine::new(one_pattern(vec![], 4.0, 0.0), Arc::new(NoPlugins));
    let mut pat = e.project().patterns[0].clone();
    pat.notes.push(Note::new(k, (TOTAL_BEATS * 4.0) as f32 - 1.0, 2.0, None));
    assert!(e.apply(&[Op::PutPattern { pattern: pat }], false, None).is_err());
}

#[test]
fn step_edits_undo_and_redo() {
    let e = Engine::new(Project::sketch(), Arc::new(NoPlugins));
    let before = e.project();
    let mut pat = before.patterns[0].clone();
    let kick = chan(&before, "Kick");
    pat.notes.push(Note::new(kick, 6.0, 1.0, None));
    e.apply(&[Op::PutPattern { pattern: pat.clone() }], false, None).unwrap();
    pat.notes.retain(|n| n.step != 0.0);
    e.apply(&[Op::PutPattern { pattern: pat.clone() }], false, None).unwrap();
    // a velocity drag: many transient edits, one undo step
    e.begin_gesture(None);
    for v in [0.9, 0.7, 0.5] {
        pat.notes[0].v = v;
        e.apply(&[Op::PutPattern { pattern: pat.clone() }], true, None).unwrap();
    }
    e.end_gesture();
    assert_eq!(e.project().patterns[0].notes[0].v, 0.5);
    assert!(e.undo());
    assert_eq!(e.project().patterns[0].notes[0].v, 1.0);
    assert!(e.undo());
    assert!(e.project().patterns[0].notes.iter().any(|n| n.step == 0.0));
    assert!(e.undo());
    assert_eq!(e.project(), before);
    assert!(e.redo());
    assert!(e.project().patterns[0].notes.iter().any(|n| n.step == 6.0));
}

#[test]
fn channels_mute_solo_route_and_remove() {
    let p0 = Project::routed();
    let (k, h) = (chan(&p0, "Kick"), chan(&p0, "Hat"));
    let p = one_pattern(vec![Note::new(k, 0.0, 1.0, None), Note::new(h, 4.0, 1.0, None)], 4.0, 0.0);
    let e = Engine::new(p, Arc::new(NoPlugins));
    let full = rms(&e.render(0.0, 4.0, 0.0, SR).unwrap());
    let mut kc = e.project().channel(k).unwrap().clone();
    kc.mute = true;
    e.apply(&[Op::PutChannel { channel: kc.clone(), index: None }], false, None).unwrap();
    let hat_only = rms(&e.render(0.0, 4.0, 0.0, SR).unwrap());
    assert!(hat_only < full * 0.5 && hat_only > 0.0);
    kc.mute = false;
    kc.solo = true;
    e.apply(&[Op::PutChannel { channel: kc.clone(), index: None }], false, None).unwrap();
    let kick_only = rms(&e.render(0.0, 4.0, 0.0, SR).unwrap());
    assert!(kick_only > hat_only && kick_only < full);
    kc.solo = false;
    // routed to insert 3 and that insert muted: silence for the kick, the hat still plays (track 0 → insert 1)
    kc.insert = Some(3);
    let mut ins = e.project().inserts[3].clone();
    ins.muted = true;
    e.apply(&[Op::PutChannel { channel: kc.clone(), index: None }, Op::PutInsert { insert: ins }], false, None).unwrap();
    // (the hat is noise: a different seed, same level)
    let routed = rms(&e.render(0.0, 4.0, 0.0, SR).unwrap());
    assert!((routed / hat_only - 1.0).abs() < 0.15, "{routed} vs {hat_only}");
    // pan hard left: nothing on the right
    kc.insert = None;
    kc.pan = -1.0;
    let mut hc = e.project().channel(h).unwrap().clone();
    hc.mute = true;
    e.apply(&[Op::PutChannel { channel: kc, index: None }, Op::PutChannel { channel: hc, index: None }], false, None).unwrap();
    let out = e.render(0.0, 4.0, 0.0, SR).unwrap();
    let r: Vec<f32> = out.as_chunks::<2>().0.iter().map(|f| f[1]).collect();
    assert!(rms(&left(&out)) > 0.01 && rms(&r) < 1e-9);
    // a note's own pan is added to its channel's: hard-right notes on a hard-left channel sit in the middle
    let mut pt = e.project().patterns[0].clone();
    for n in pt.notes.iter_mut().filter(|n| n.ch == k) {
        n.pan = 1.0;
    }
    e.apply(&[Op::PutPattern { pattern: pt.clone() }], false, None).unwrap();
    let out = e.render(0.0, 4.0, 0.0, SR).unwrap();
    let r: Vec<f32> = out.as_chunks::<2>().0.iter().map(|f| f[1]).collect();
    assert!(rms(&left(&out)) > 0.01 && (rms(&r) / rms(&left(&out)) - 1.0).abs() < 1e-3);
    // on a centred channel they play on the right only
    let mut kc = e.project().channel(k).unwrap().clone();
    kc.pan = 0.0;
    e.apply(&[Op::PutChannel { channel: kc, index: None }], false, None).unwrap();
    let out = e.render(0.0, 4.0, 0.0, SR).unwrap();
    let r: Vec<f32> = out.as_chunks::<2>().0.iter().map(|f| f[1]).collect();
    assert!(rms(&r) > 0.01 && rms(&left(&out)) < 1e-9);
    // a pan outside -1..1 is refused
    pt.notes[0].pan = 1.5;
    assert!(e.apply(&[Op::PutPattern { pattern: pt }], false, None).is_err());
    // removing a channel removes its notes everywhere
    e.apply(&[Op::RemoveChannel { id: k }], false, None).unwrap();
    assert!(e.project().patterns[0].notes.iter().all(|n| n.ch != k));
    assert!(e.apply(&[Op::RemoveChannel { id: k }], false, None).is_err());
    // invalid channels are refused
    let mut bad = e.project().channels[0].clone();
    bad.insert = Some(999);
    assert!(e.apply(&[Op::PutChannel { channel: bad, index: None }], false, None).is_err());
}

#[test]
fn save_and_open_round_trip() {
    let dir = tmp("roundtrip");
    let wav = dir.join("tone.wav");
    sine_wav(&wav, 330.0);
    let e = Engine::new(Project::sketch(), Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(&[wav], None).unwrap();
    let p = e.project();
    let id = p.next_id;
    let ch = Channel {
        func: Default::default(),
        midi_out: None,
        frozen: false,
        id,
        name: "Tone".into(),
        color: "#47b8a8".into(),
        src: ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None },
        vol: 0.6,
        pan: 0.25,
        mute: false,
        solo: true,
        insert: Some(4),
        root: 57,
        group: None,
        harmony_of: None,
    };
    let mut pat = p.patterns[0].clone();
    pat.swing = 0.4;
    pat.notes[0].v = 0.35;
    pat.notes.push(Note { v: 0.8, ..Note::new(id, 3.0, 2.5, Some(64)) });
    e.apply(&[Op::PutChannel { channel: ch, index: Some(1) }, Op::PutPattern { pattern: pat }], false, None).unwrap();
    let path = dir.join("song.wave");
    e.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"channels\"") && !text.contains("\"inst\": \"kick\",\n          \"step\""));
    let e2 = Engine::new(Project::routed(), Arc::new(NoPlugins));
    assert!(e2.open(&path).unwrap().is_empty());
    assert_eq!(e2.project(), e.project());
    assert_eq!(e2.project().channels[1].name, "Tone");
    let a = e.render(0.0, 8.0, 0.5, SR).unwrap();
    let b = e2.render(0.0, 8.0, 0.5, SR).unwrap();
    assert!(a == b, "the reopened song sounds different");
}

#[test]
fn pattern_preview_and_auditions_are_not_edits() {
    let e = Engine::new(Project::sketch(), Arc::new(NoPlugins));
    let r = e.revision();
    let k = e.project().channels[0].id;
    e.note_audition(k, None, 0.8, Some(1)).unwrap();
    e.pattern_play(Some(1), 2.0, Some((1.0, 3.0))).unwrap();
    e.pattern_loop(None).unwrap();
    e.pattern_play(None, 0.0, None).unwrap();
    assert_eq!(e.revision(), r);
    assert!(e.note_audition(424242, None, 1.0, None).is_err());
    assert!(e.pattern_play(Some(424242), 0.0, None).is_err());
    assert!(e.pattern_play(Some(1), f64::NAN, None).is_err());
    assert!(e.pattern_loop(Some((0.0, f64::INFINITY))).is_err());
}

/// Runs the live audio thread for `frames` and returns the master's peak.
fn run_rt(rt: &mut Rt, frames: usize) -> f32 {
    const B: usize = 256;
    let (mut l, mut r) = (vec![0f32; B], vec![0f32; B]);
    let (mut peak, mut done) = (0f32, 0);
    while done < frames {
        let n = B.min(frames - done);
        rt.process(&mut l[..n], &mut r[..n], None);
        peak = l[..n].iter().chain(r[..n].iter()).fold(peak, |a, x| a.max(x.abs()));
        done += n;
    }
    peak
}

#[test]
fn pattern_loop_starts_where_asked_and_stays_in_its_range() {
    let p = Project::routed();
    let k = chan(&p, "Kick");
    // one kick on beat 0 (step 0) of a 4-beat pattern
    let e = Engine::new(one_pattern(vec![Note::new(k, 0.0, 1.0, None)], 4.0, 0.0), Arc::new(NoPlugins));
    let bps = e.project().bpm / 60.0 / SR as f64;
    let mut rt = e.create_rt(SR as f32, 256);
    let sh = e.shared();

    // from beat 3: the position starts there and moves on with the audio
    e.pattern_play(Some(1), 3.0, None).unwrap();
    run_rt(&mut rt, 256);
    assert!((sh.pat_beat() - (3.0 + 256.0 * bps)).abs() < 1e-6, "pat beat {}", sh.pat_beat());

    // a range that leaves out the kick: silence however long it loops, and the position never leaves it
    e.pattern_play(Some(1), 0.0, Some((2.0, 3.0))).unwrap();
    for _ in 0..(SR as usize * 3 / 256) {
        run_rt(&mut rt, 256);
        let b = sh.pat_beat();
        assert!((2.0..3.0).contains(&b), "left the loop range: {b}");
    }
    assert!(run_rt(&mut rt, SR as usize) < 1e-4, "a note outside the range played");

    // the range changed while it plays: the kick's beat is in it now and it sounds
    e.pattern_loop(Some((0.0, 1.0))).unwrap();
    assert!(run_rt(&mut rt, SR as usize) > 0.01, "the kick in the new range is silent");
    assert!((0.0..1.0).contains(&sh.pat_beat()));

    // a reversed, out-of-bounds range is kept inside the pattern; a too short one loops it all
    e.pattern_loop(Some((9.0, 3.5))).unwrap();
    run_rt(&mut rt, 256);
    assert!((3.5..4.0).contains(&sh.pat_beat()), "{}", sh.pat_beat());
    e.pattern_loop(Some((1.0, 1.0))).unwrap();
    run_rt(&mut rt, SR as usize * 3);
    assert!((0.0..4.0).contains(&sh.pat_beat()));

    e.pattern_play(None, 0.0, None).unwrap();
    run_rt(&mut rt, 256);
    assert_eq!(sh.pat_beat(), -1.0);
}

#[test]
fn the_metronome_counts_the_pattern_loop() {
    // an empty 2-beat pattern looped on its own: with the metronome on, a click on every beat
    // of it (each loop pass too); off, silence
    let clicks = |metro: bool| {
        let p = one_pattern(vec![], 2.0, 0.0);
        let spb = 60.0 / p.bpm;
        let e = Engine::new(p, Arc::new(NoPlugins));
        let mut rt = e.create_rt(SR as f32, 256);
        e.set_transport(Some(metro), None, None, None);
        e.pattern_play(Some(1), 0.0, None).unwrap();
        let n = (4.5 * spb * SR as f64) as usize / 256;
        let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
        let out: Vec<f32> = (0..n)
            .flat_map(|_| {
                rt.process(&mut l, &mut r, None);
                l
            })
            .collect();
        (out, (spb * SR as f64) as usize)
    };
    let (quiet, _) = clicks(false);
    assert!(rms(&quiet) < 1e-9, "the metronome is off");
    let (out, beat) = clicks(true);
    for b in 0..4 {
        let at = b * beat;
        let win = &out[at..at + beat / 2];
        let first = win.iter().position(|v| v.abs() > 1e-4);
        assert!(first.is_some_and(|i| i < 64), "no click on beat {b} of the pattern loop");
    }
}

/// PAT mode plays the pattern itself: the insert of the playlist track its clip is on (its
/// effects, fader, mute) belongs to the song, so the loop goes past it; a channel's own insert
/// still applies.
#[test]
fn pattern_loop_skips_the_playlist_tracks_insert() {
    let mut p = one_pattern(vec![], 4.0, 0.0);
    let k = chan(&p, "Kick");
    p.channels.iter_mut().find(|c| c.id == k).unwrap().insert = None;
    p.patterns[0].notes = vec![Note::new(k, 0.0, 1.0, None)];
    let track_ins = p.tracks[0].insert;
    assert_ne!(track_ins, 0, "the clip's track plays into an insert of its own");
    p.inserts.iter_mut().find(|m| m.id == track_ins).unwrap().muted = true;
    let other = p.inserts.iter().find(|m| m.id != 0 && m.id != track_ins).unwrap().id;
    let e = Engine::new(p.clone(), Arc::new(NoPlugins));
    assert!(e.render(0.0, 4.0, 0.0, SR).unwrap().iter().all(|x| x.abs() < 1e-6), "the song goes through the muted insert");
    let mut rt = e.create_rt(SR as f32, 256);
    e.pattern_play(Some(1), 0.0, None).unwrap();
    assert!(run_rt(&mut rt, SR as usize / 2) > 0.05, "the loop must not go through the track's insert");
    // a key played over the loop sounds like the loop
    e.pattern_play(Some(1), 0.0, Some((2.0, 3.0))).unwrap();
    run_rt(&mut rt, SR as usize);
    e.note_audition(k, None, 0.8, Some(1)).unwrap();
    assert!(run_rt(&mut rt, SR as usize / 4) > 0.05, "an audition over the loop goes where the loop goes");
    e.pattern_play(None, 0.0, None).unwrap();
    run_rt(&mut rt, SR as usize);

    // the channel's own insert is its sound in every mode
    p.inserts.iter_mut().find(|m| m.id == track_ins).unwrap().muted = false;
    p.inserts.iter_mut().find(|m| m.id == other).unwrap().muted = true;
    p.channels.iter_mut().find(|c| c.id == k).unwrap().insert = Some(other);
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut rt = e.create_rt(SR as f32, 256);
    e.pattern_play(Some(1), 0.0, None).unwrap();
    assert!(run_rt(&mut rt, SR as usize / 2) < 1e-6, "a channel's own (muted) insert still applies");
}

/// Issue #125: a new project's Kick, Clap, Hat and Snare play into inserts 1-4, named after them
/// (FL Studio's default template), so a fader there acts on the drum at once.
#[test]
fn the_starter_kit_plays_into_its_own_named_inserts() {
    let p = Project::empty();
    for (i, name) in ["Kick", "Clap", "Hat", "Snare"].into_iter().enumerate() {
        let ch = p.channels.iter().find(|c| c.name == name).unwrap();
        assert_eq!(ch.insert, Some(i as Id + 1), "{name}");
        assert_eq!(p.inserts.iter().find(|m| m.id == i as Id + 1).unwrap().name, name);
    }
    assert!(p.tracks.iter().all(|t| t.insert == 0), "playlist tracks stay plain lanes");
    // a loaded project keeps its own routing (the starter kit is not rerouted on load)
    let mut q = p.clone();
    q.channels[0].insert = None;
    q.migrate();
    assert_eq!(q.channels[0].insert, None);
}

/// Issue #125: PAT mode's export renders the current pattern alone, with an empty Playlist, through
/// the channels' own inserts, and leaves the project as it was. The song of an empty Playlist is silence.
#[test]
fn a_pattern_exports_with_an_empty_playlist() {
    let mut p = Project::empty();
    p.inserts[0].fx.clear();
    let kick = chan(&p, "Kick");
    p.patterns[0].notes = vec![Note::trigger(kick, 0.0, None)];
    p.patterns[0].fit_len();
    assert!(p.clips.is_empty());
    let e = Engine::new(p, Arc::new(NoPlugins));
    let before = e.state();
    let (from, to) = Engine::export_range(&before.project, false);
    let song = e.render(from, to, 0.0, SR).unwrap();
    assert!(rms(&song) < 1e-6, "the song of an empty Playlist is silence");
    let pid = before.project.patterns[0].id;
    assert_eq!(Engine::pattern_range(&before.project, pid), Some((0.0, 4.0)));
    let no = std::sync::atomic::AtomicBool::new(false);
    let pat = e.render_bounce(None, Some(pid), 0.0, 4.0, RenderTail::Seconds(0.0), SR, &no, &mut |_| {}).unwrap();
    assert!(rms(&pat) > 1e-3, "the pattern sounds: {}", rms(&pat));
    assert_eq!(pat.len(), 2 * (4.0 * 60.0 / 128.0 * SR as f64) as usize);
    let after = e.state();
    assert_eq!(after.revision, before.revision);
    assert!(after.project.clips.is_empty(), "the export does not touch the arrangement");
    // the kick's own insert is in the path: its fader down silences the export
    let mut ins = after.project.inserts.iter().find(|m| m.id == 1).unwrap().clone();
    ins.vol = 0.0;
    e.apply(&[Op::PutInsert { insert: ins }], false, None).unwrap();
    let quiet = e.render_bounce(None, Some(pid), 0.0, 4.0, RenderTail::Seconds(0.0), SR, &no, &mut |_| {}).unwrap();
    assert!(rms(&quiet) < 1e-6, "Insert 1 carries the kick: {}", rms(&quiet));
    // a stem of the pattern: only the insert it plays into has sound
    let stems = Engine::stem_inserts(&pattern_project(e.project(), pid));
    assert!(stems.iter().any(|(id, name)| *id == 1 && name == "Kick"), "{stems:?}");
    assert!(e.render_bounce(None, Some(999_999), 0.0, 4.0, RenderTail::Seconds(0.0), SR, &no, &mut |_| {}).is_err());
}

/// #245: a growing pattern never runs its clips into the next clip on their track, shrinking
/// it does not leave clips looping it, and the whole change is the edit's one undo step.
#[test]
fn whole_pass_clips_grow_up_to_the_next_clip_and_shrink_back_within_the_pattern() {
    let p0 = Project::routed();
    let k = chan(&p0, "Kick");
    let mut p = one_pattern(vec![Note::new(k, 0.0, 1.0, None)], 4.0, 0.0);
    p.clips = vec![
        clip(1, 0, 0.0, 4.0, 1),                                   // followed by clip 2 at beat 6
        clip(2, 0, 6.0, 4.0, 1),                                   // free lane after it
        clip(3, 1, 0.0, 4.0, 1),                                   // overlapped already by clip 4
        clip(4, 1, 2.0, 2.0, 1),                                   // a part of it, sized on purpose
        Clip { len: 12.0, ..clip(5, 2, 0.0, 12.0, 1) },            // a loop from an older project
        Clip { offset: 2.0, len: 2.0, ..clip(6, 3, 0.0, 2.0, 1) }, // the second half only
    ];
    let e = Engine::new(p, Arc::new(NoPlugins));
    let len = |id: Id| e.project().clips.iter().find(|c| c.id == id).unwrap().len;
    // a note in bar 2: the pattern grows to 8 beats
    let mut pat = e.project().patterns[0].clone();
    pat.notes.push(Note::new(k, 16.0, 1.0, None));
    e.apply(&[Op::PutPattern { pattern: pat.clone() }], false, None).unwrap();
    assert_eq!(e.project().patterns[0].len, 8.0);
    assert_eq!(len(1), 6.0, "stops where the next clip starts: no overlap");
    assert_eq!(len(2), 8.0, "nothing after it: the whole pattern");
    assert_eq!(len(3), 4.0, "already under the next clip: never shorter, never longer");
    assert_eq!((len(4), len(5), len(6)), (2.0, 12.0, 2.0), "clips sized on purpose keep their length");
    // back to one bar: clips that showed only the pattern are cut back, the loop stays
    pat.notes.truncate(1);
    e.apply(&[Op::PutPattern { pattern: pat.clone() }], false, None).unwrap();
    assert_eq!(e.project().patterns[0].len, 4.0);
    assert_eq!((len(1), len(2), len(3), len(5), len(6)), (4.0, 4.0, 4.0, 12.0, 2.0));
    // the growth and the clips are one undo step
    assert!(e.undo());
    assert_eq!((e.project().patterns[0].len, len(1), len(2)), (8.0, 6.0, 8.0));
    assert!(e.undo());
    assert_eq!((e.project().patterns[0].len, len(1), len(2)), (4.0, 4.0, 4.0));
}

/// A clip that stopped short of the pattern (it shows part of it) is cut back when the pattern
/// shrinks below it, and a clip trimmed from the left keeps its window within the pattern.
#[test]
fn a_shrinking_pattern_cuts_back_partial_clips_within_it() {
    let p0 = Project::routed();
    let k = chan(&p0, "Kick");
    let mut p = one_pattern(vec![Note::new(k, 0.0, 1.0, None), Note::new(k, 28.0, 1.0, None)], 8.0, 0.0);
    p.patterns[0].min_len = 4.0;
    p.clips = vec![Clip { len: 6.0, ..clip(1, 0, 0.0, 6.0, 1) }, Clip { offset: 2.0, len: 6.0, ..clip(2, 1, 0.0, 6.0, 1) }];
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut pat = e.project().patterns[0].clone();
    pat.notes.truncate(1);
    e.apply(&[Op::PutPattern { pattern: pat }], false, None).unwrap();
    let p = e.project();
    assert_eq!(p.patterns[0].len, 4.0);
    assert_eq!(p.clips[0].len, 4.0);
    assert_eq!((p.clips[1].offset, p.clips[1].len), (2.0, 2.0), "pattern length minus the offset");
}

// ---- Per-channel loops (FL Studio 20.1's channel looping)

/// Hit positions from peaks of a short-window RMS envelope: a ringing sample decays
/// smoothly (a pitched kick oscillates within the envelope, not across it), so every
/// real hit is a new envelope peak. Returns frame indices (window centres).
fn peaks(x: &[f32], thr: f64, min_gap: usize) -> Vec<usize> {
    let l = left(x);
    const WIN: usize = 512;
    let hop = WIN / 2;
    let env: Vec<f64> = (0..l.len())
        .step_by(hop)
        .map(|i| (l[i..(i + WIN).min(l.len())].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / WIN as f64).sqrt())
        .collect();
    let mut out = vec![];
    let mut last = usize::MAX;
    for i in 0..env.len().max(1) - 1 {
        let rising = i == 0 || env[i] >= env[i - 1];
        if env[i] > thr && rising && env[i] > env[i + 1] && (last == usize::MAX || i - last >= min_gap / hop) {
            out.push(i * hop + hop / 2);
            last = i;
        }
    }
    out
}

#[test]
fn channel_loops_repeat_the_cell_in_the_render() {
    // a hat cell of steps 0 and 1 looped every 3 steps: the repeats land at absolute
    // steps 0,1,3,4,6,7,9,10,12,13,15 — in the arrangement (the clip path; the pattern
    // preview and offline render read the same expanded note list)
    let p0 = Project::routed();
    let h = chan(&p0, "Hat");
    let mut pt = one_pattern(vec![Note::trigger(h, 0.0, None), Note::trigger(h, 1.0, None)], 4.0, 0.0);
    pt.patterns[0].channel_loops.insert(h, 3);
    let out = render(pt, 4.0);
    let spb = 60.0 / 128.0;
    let step_frames = spb / 4.0 * SR as f64;
    let hits = peaks(&out, 1e-4, (step_frames * 0.75) as usize);
    let want: Vec<f64> = (0..16u32).filter(|s| s % 3 < 2).map(|s| s as f64 * step_frames).collect();
    let got: Vec<f64> = hits.iter().map(|h| *h as f64).collect();
    assert_eq!(hits.len(), want.len(), "steps at {:?}", got.iter().map(|g| g / step_frames).collect::<Vec<_>>());
    for (g, exp) in got.iter().zip(&want) {
        assert!((g - exp).abs() <= 0.25 * step_frames, "onset at step {}, expected {}", g / step_frames, exp / step_frames);
    }
}

#[test]
fn channel_loop_repeats_rotate_through_the_swing() {
    // one hit per 3-step cell at 100 % swing: swing belongs to the absolute step, so the
    // same cell step lands straight (0,6,12) and swung (3,9,15) on later repeats
    let p0 = Project::routed();
    let k = chan(&p0, "Kick");
    let mut pt = one_pattern(vec![Note::trigger(k, 0.0, None)], 4.0, 1.0);
    pt.patterns[0].channel_loops.insert(k, 3);
    let out = render(pt, 4.0);
    let spb = 60.0 / 128.0;
    let step_frames = spb / 4.0 * SR as f64;
    let hits = peaks(&out, 1e-5, (step_frames * 0.75) as usize);
    let want: Vec<f64> = (0..6u32).map(|r| (r * 3) as f64 + if r * 3 % 2 == 1 { 0.5 } else { 0.0 }).map(|s| s * step_frames).collect();
    assert_eq!(hits.len(), want.len(), "steps at {:?}", hits.iter().map(|h| *h as f64 / step_frames).collect::<Vec<_>>());
    for (g, exp) in hits.iter().map(|h| *h as f64).zip(&want) {
        assert!((g - exp).abs() <= 0.25 * step_frames, "onset at step {}, expected {}", g / step_frames, exp / step_frames);
    }
}

#[test]
fn channel_loop_rules_are_checked() {
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let k = chan(&e.project(), "Kick");
    let pt = |loops: std::collections::BTreeMap<Id, u32>, len: f64, notes: Vec<Note>| Pattern {
        id: 30,
        name: "L".into(),
        color: "#fff".into(),
        len,
        min_len: len,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: loops,
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    // zero steps refused
    let mut bad = std::collections::BTreeMap::new();
    bad.insert(k, 0);
    assert!(e.apply(&[Op::PutPattern { pattern: pt(bad.clone(), 4.0, vec![Note::trigger(k, 0.0, None)]) }], false, None).is_err());
    // longer than the pattern refused
    *bad.get_mut(&k).unwrap() = 17;
    assert!(e.apply(&[Op::PutPattern { pattern: pt(bad.clone(), 4.0, vec![Note::trigger(k, 0.0, None)]) }], false, None).is_err());
    // a channel the pattern does not know refused (and a note of it would be refused too):
    // the earlier entry goes first, or the length error would fire before this branch
    bad.remove(&k);
    bad.insert(424242, 3);
    assert!(e.apply(&[Op::PutPattern { pattern: pt(bad, 4.0, vec![]) }], false, None).is_err());
    // a loop that would expand into too many notes refused (1-step cell, 9 notes in it,
    // a full-length pattern: 65535 repeats x 9 > MAX_LOOP_NOTES)
    let notes: Vec<Note> = (0..9).map(|i| Note::trigger(k, i as f32 / 8.0, None)).collect();
    let mut big = std::collections::BTreeMap::new();
    big.insert(k, 1);
    assert!(e.apply(&[Op::PutPattern { pattern: pt(big.clone(), TOTAL_BEATS, notes) }], false, None).is_err());
    // a valid loop is stored; an entry for a channel with no notes in the pattern is fine
    let mut ok = std::collections::BTreeMap::new();
    ok.insert(k, 3);
    e.apply(&[Op::PutPattern { pattern: pt(ok.clone(), 4.0, vec![Note::trigger(k, 0.0, None)]) }], false, None).unwrap();
    assert_eq!(e.project().patterns.iter().find(|p| p.id == 30).unwrap().channel_loops, ok);
}

#[test]
fn a_loop_never_stretches_the_pattern_or_its_clips() {
    // only a looped 3-step cell, applied through the op (the only path that could stretch
    // a clip): the pattern keeps its minimum length and the whole-pass clip keeps its
    // length, because a loop never changes the pattern's length
    let p0 = Project::routed();
    let h = chan(&p0, "Hat");
    let mut pt = one_pattern(vec![Note::trigger(h, 0.0, None)], 4.0, 0.0);
    let mut loops = std::collections::BTreeMap::new();
    loops.insert(h, 3);
    pt.patterns[0].channel_loops = loops;
    let e = Engine::new(pt, Arc::new(NoPlugins));
    e.apply(&[Op::PutPattern { pattern: e.project().patterns[0].clone() }], false, None).unwrap();
    assert_eq!(e.project().patterns[0].len, 4.0);
    assert_eq!(e.project().clips.iter().find(|c| c.id == 1).unwrap().len, 4.0);
}

#[test]
fn a_loop_stays_inside_the_pattern_and_ignores_notes_past_the_loop() {
    // a 6-step cell with one hit at step 4, in a 1-bar pattern: the repeats land at 10 and
    // would land at 16 — the pattern's end — but never past it (the cycle re-anchors at
    // every pattern pass), and a note the pattern carries past the loop (a script could
    // write one) does not double the repeat that lands on its step
    let p0 = Project::routed();
    let h = chan(&p0, "Hat");
    let mut pt = one_pattern(vec![Note::trigger(h, 4.0, None), Note::trigger(h, 9.0, None)], 4.0, 0.0);
    let mut loops = std::collections::BTreeMap::new();
    loops.insert(h, 6);
    pt.patterns[0].channel_loops = loops;
    let out = render(pt, 4.0);
    let spb = 60.0 / 128.0;
    let step_frames = spb / 4.0 * SR as f64;
    let hits = peaks(&out, 1e-5, (step_frames * 0.75) as usize);
    // 4 and 10 are the cell and its one repeat; 9 is past the loop — not played, so it
    // does not add a hit of its own or double the repeat at 10 (which comes from step 4)
    let want: Vec<f64> = [4.0, 10.0].iter().map(|s| s * step_frames).collect();
    let got: Vec<f64> = hits.iter().map(|h| *h as f64).collect();
    assert_eq!(hits.len(), want.len(), "steps at {:?}", got.iter().map(|g| g / step_frames).collect::<Vec<_>>());
    for (g, exp) in got.iter().zip(&want) {
        assert!((g - exp).abs() <= 0.25 * step_frames, "onset at step {}, expected {}", g / step_frames, exp / step_frames);
    }
}

#[test]
fn played_notes_matches_what_the_render_plays() {
    // the export mirror (`played_notes`, the MIDI export's note source) agrees with the
    // expansion the render tests above hear: the cell repeats over the pattern, a note a
    // script wrote past the loop stays silent, a channel without a loop is untouched
    let p0 = Project::routed();
    let (h, k) = (chan(&p0, "Hat"), chan(&p0, "Kick"));
    let mut pt = one_pattern(
        vec![Note::trigger(h, 0.0, None), Note::trigger(h, 1.0, None), Note::trigger(h, 9.0, None), Note::trigger(k, 0.0, None)],
        4.0,
        0.0,
    );
    pt.patterns[0].channel_loops.insert(h, 3);
    let mut got: Vec<(Id, u32)> =
        wave_engine::model::played_notes(&pt.patterns[0]).iter().map(|n| (n.ch, f64::from(n.step).round() as u32)).collect();
    got.sort();
    let mut want: Vec<(Id, u32)> = (0..16u32).filter(|s| s % 3 < 2).map(|s| (h, s)).chain(std::iter::once((k, 0))).collect();
    want.sort();
    assert_eq!(got, want, "hat repeats at 0,1,3,4,6,7,9,10,12,13,15; the kick once; the past-loop hat at 9 dropped");
}

#[test]
fn removing_a_channel_removes_its_loop_entries() {
    let p0 = Project::routed();
    let h = chan(&p0, "Hat");
    let mut pt = one_pattern(vec![Note::trigger(h, 0.0, None)], 4.0, 0.0);
    pt.patterns[0].channel_loops.insert(h, 3);
    let e = Engine::new(pt, Arc::new(NoPlugins));
    e.apply(&[Op::RemoveChannel { id: h }], false, None).unwrap();
    assert!(e.project().patterns.iter().all(|p| p.channel_loops.is_empty()));
}

#[test]
fn a_triplet_lane_plays_its_loop_in_its_own_steps() {
    // a 1/16-triplet hat (6 steps a beat) with one hit looped every 2 of its steps: the
    // repeats fall every 4/3 of a 16th — 12 hits a bar, off the 16th grid — while a 1/16
    // kick in the same pattern stays on it
    let p0 = Project::routed();
    let (h, k) = (chan(&p0, "Hat"), chan(&p0, "Kick"));
    let mut pt = one_pattern(vec![Note { len: 0.6667, ..Note::trigger(h, 0.0, None) }, Note::trigger(k, 0.0, None)], 4.0, 0.0);
    pt.patterns[0].channel_rates.insert(h, 6);
    pt.patterns[0].channel_loops.insert(h, 2);
    let hats: Vec<f64> =
        wave_engine::model::played_notes(&pt.patterns[0]).iter().filter(|n| n.ch == h).map(|n| f64::from(n.step)).collect();
    assert_eq!(hats.len(), 12, "{hats:?}");
    for (i, s) in hats.iter().enumerate() {
        assert!((s - i as f64 * 4.0 / 3.0).abs() < 1e-3, "hit {i} at 16th {s}");
    }
    let out = render(pt, 4.0);
    let step_frames = 60.0 / 128.0 / 4.0 * SR as f64;
    let got: Vec<f64> = peaks(&out, 1e-4, (step_frames * 0.9) as usize).iter().map(|x| *x as f64 / step_frames).collect();
    assert_eq!(got.len(), 12, "onsets at 16ths {got:?}");
    for (i, g) in got.iter().enumerate() {
        assert!((g - i as f64 * 4.0 / 3.0).abs() <= 0.25, "onset {i} at 16th {g}");
    }
}

#[test]
fn lane_rates_are_checked_and_stretch_the_notes() {
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let h = chan(&e.project(), "Hat");
    let base = Pattern {
        id: 31,
        name: "R".into(),
        color: "#fff".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes: vec![Note::trigger(h, 3.0, None)],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let with = |rate: u32, lp: Option<u32>| {
        let mut p = base.clone();
        p.channel_rates.insert(h, rate);
        if let Some(l) = lp {
            p.channel_loops.insert(h, l);
        }
        p
    };
    // not a lane step size, or the default written out: refused
    assert!(e.apply(&[Op::PutPattern { pattern: with(5, None) }], false, None).is_err());
    assert!(e.apply(&[Op::PutPattern { pattern: with(4, None) }], false, None).is_err());
    // a loop counts the lane's steps: a bar of 1/16 triplets has 24 of them
    e.apply(&[Op::PutPattern { pattern: with(6, Some(24)) }], false, None).unwrap();
    assert!(e.apply(&[Op::PutPattern { pattern: with(6, Some(25)) }], false, None).is_err());
    // a rate entry for a channel the project does not have: refused
    let mut ghost = base.clone();
    ghost.channel_rates.insert(424242, 6);
    assert!(e.apply(&[Op::PutPattern { pattern: ghost }], false, None).is_err());

    // set_lane_rate keeps the step number: step 3 of 1/16 is step 3 of 1/8 (16th 6)
    let mut p = base.clone();
    p.set_lane_rate(h, 2).unwrap();
    assert_eq!((p.notes[0].step, p.notes[0].len), (6.0, 2.0));
    assert_eq!(p.lane_rate(h), 2);
    // to triplets and back lands on the same floats, and 1/16 is stored as nothing
    p.set_lane_rate(h, 6).unwrap();
    assert!((p.notes[0].step - 2.0).abs() < 1e-3);
    p.set_lane_rate(h, 4).unwrap();
    assert_eq!((p.notes[0].step, p.notes[0].len), (3.0, 1.0));
    assert!(p.channel_rates.is_empty());
    assert!(p.set_lane_rate(h, 7).is_err());
    // slower steps carry a loop past the bar: the pattern grows to hold the whole cell
    let mut p = base.clone();
    p.channel_loops.insert(h, 12);
    p.set_lane_rate(h, 2).unwrap();
    assert_eq!(p.len, 8.0);
    e.apply(&[Op::PutPattern { pattern: p }], false, None).unwrap();
}

#[test]
fn removing_a_channel_or_its_sample_removes_its_lane_settings() {
    let p0 = Project::routed();
    let h = chan(&p0, "Hat");
    let mut pt = one_pattern(vec![Note::trigger(h, 0.0, None)], 4.0, 0.0);
    pt.patterns[0].channel_loops.insert(h, 3);
    pt.patterns[0].channel_rates.insert(h, 6);
    let e = Engine::new(pt.clone(), Arc::new(NoPlugins));
    e.apply(&[Op::RemoveChannel { id: h }], false, None).unwrap();
    assert!(e.project().patterns.iter().all(|p| p.channel_loops.is_empty() && p.channel_rates.is_empty()));
    // removing the sample a sampler channel plays removes that channel, and its lane settings
    let src = pt.channels.iter().find(|c| c.id == h).and_then(|c| c.sample_source());
    if let Some(src) = src {
        let e = Engine::new(pt, Arc::new(NoPlugins));
        e.apply(&[Op::RemoveSource { id: src }], false, None).unwrap();
        assert!(e.project().patterns.iter().all(|p| p.channel_loops.is_empty() && p.channel_rates.is_empty()));
    }
}

#[test]
fn an_open_refuses_a_file_whose_loops_expand_past_the_bound() {
    // a hand-edited file skips the write-path validation: opening it must refuse with the
    // write path's error instead of letting the graph expand into millions of notes
    let dir = std::env::temp_dir().join(format!("wave-pat-loop-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loop-bound.wave");
    let p0 = Project::routed();
    let k = chan(&p0, "Kick");
    let notes: Vec<Note> = (0..4096).map(|i| Note::trigger(k, i as f32 / 256.0, None)).collect();
    let mut pt = one_pattern(notes, 256.0, 0.0);
    let mut loops = std::collections::BTreeMap::new();
    loops.insert(k, 1);
    pt.patterns[0].channel_loops = loops;
    let e = Engine::new(pt, Arc::new(NoPlugins));
    e.save(&path).unwrap();
    let f = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let err = f.open(&path).unwrap_err().to_string();
    assert!(err.contains("may not repeat into more than"), "{err}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn played_notes_keeps_earlier_steps_in_an_unsorted_final_repeat() {
    let p0 = Project::routed();
    let h = chan(&p0, "Hat");
    // At the last repeat (step 15), step 2 is outside the pattern but step 0 still fits.
    let mut pt = one_pattern(vec![Note::trigger(h, 2.0, None), Note::trigger(h, 0.0, None)], 4.0, 0.0);
    pt.patterns[0].channel_loops.insert(h, 3);
    let got: Vec<u32> = wave_engine::model::played_notes(&pt.patterns[0]).iter().map(|n| n.step as u32).collect();
    assert_eq!(got, vec![0, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15]);
}

#[test]
fn a_pattern_bounce_plays_at_the_base_tempo() {
    // PAT mode plays at one constant tempo, the base BPM: the song's map would apply its
    // points to pattern-local beats (a point at beat 2 would double-time beats 2..8)
    let p0 = Project::routed();
    let k = chan(&p0, "Kick");
    let mut p = one_pattern(vec![Note::trigger(k, 0.0, None), Note::trigger(k, 16.0, None)], 8.0, 0.0);
    p.bpm = 120.0;
    p.tempo_points = vec![TempoPoint { beat: 2.0, bpm: 240.0, ramp: false }];
    let e = Engine::new(p, Arc::new(NoPlugins));
    let no = std::sync::atomic::AtomicBool::new(false);
    let out = e.render_bounce(None, Some(1), 0.0, 8.0, RenderTail::Seconds(0.0), SR, &no, &mut |_| {}).unwrap();
    assert_eq!(out.len(), (8.0 * 60.0 / 120.0 * SR as f64) as usize * 2, "8 beats at the base 120 (4 s), not the map's 2.5 s");
    // both kicks heard at 0 and 2 s (one beat apart is 0.5 s, unchanged by the map)
    let s120 = 60.0 / 120.0 * SR as f64;
    let hits = peaks(&out, 1e-4, (0.75 * s120) as usize).into_iter().map(|i| i as f64).collect::<Vec<_>>();
    let want = [0.0, 4.0 * s120];
    assert_eq!(hits.len(), 2, "kicks at {:?}", hits.iter().map(|h| h / s120).collect::<Vec<_>>());
    for (g, exp) in hits.iter().zip(&want) {
        assert!((g - exp).abs() <= 0.25 * s120);
    }
}

#[test]
fn an_imports_length_follows_the_map() {
    // 4 s of audio under a mapped 90 (base 120): 6 beats, not the base tempo's 8
    let dir = tmp("impmap");
    let wav = dir.join("tone.wav");
    let tone: Vec<f32> = (0..4 * SR as usize)
        .flat_map(|i| {
            let v = (i as f32 * 220.0 * std::f32::consts::TAU / SR as f32).sin() * 0.3;
            [v, v]
        })
        .collect();
    wave_engine::sources::write_wav(&wav, &tone, SR).unwrap();
    let mut p0 = Project::routed();
    p0.bpm = 120.0;
    p0.tempo_points = vec![TempoPoint { beat: 0.0, bpm: 90.0, ramp: false }];
    let e = Engine::new(p0, Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(std::slice::from_ref(&wav), Some((0, 0.0))).unwrap();
    let c = e.project().clips.iter().find(|c| c.id == clips[0]).unwrap().clone();
    assert!((c.len - 6.0).abs() < 1e-6, "the import is {} beats, want 6 (4 s at the mapped 90)", c.len);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_split_clip_keeps_reading_where_it_did() {
    // a 16-beat clip over a point at beat 8 (120 -> 60), split at beat 12: both halves
    // share the source origin (start - offset), so the right half reads on exactly where
    // the left stopped - converting the right half's offset at its own start tempo would
    // jump the source by seconds
    let dir = tmp("split");
    let wav = dir.join("long.wav");
    let sr = 48000u32;
    let mut seed = 7u32;
    let tone: Vec<f32> = (0..(12.5 * sr as f64) as usize)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
            (i as f32 * 0.05).sin() * 0.3 + noise * 0.4
        })
        .flat_map(|v| [v, v])
        .collect();
    wave_engine::sources::write_wav(&wav, &tone, sr).unwrap();
    let mut p0 = Project::routed();
    p0.inserts[0].fx.clear();
    p0.bpm = 120.0;
    p0.tempo_points = vec![TempoPoint { beat: 8.0, bpm: 60.0, ramp: false }];
    let e = Engine::new(p0, Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(std::slice::from_ref(&wav), Some((0, 0.0))).unwrap();
    let whole = e.project().clips.iter().find(|c| c.id == clips[0]).unwrap().clone();
    let mut left = whole.clone();
    left.len = 12.0;
    let mut right = whole.clone();
    right.id = e.project().next_id;
    right.start = 12.0;
    // to where the whole clip ends: a half cut short of the file's end would fade out there
    right.len = whole.len - 12.0;
    right.offset = 12.0;
    e.apply(&[Op::PutClips { clips: vec![left, right] }], false, None).unwrap();
    let split = e.render(0.0, 16.0, 0.0, sr).unwrap();
    e.undo();
    let whole_out = e.render(0.0, 16.0, 0.0, sr).unwrap();
    let worst = split.iter().zip(&whole_out).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    assert!(worst < 1e-3, "the split clip's render differs by {worst} at the tempo point");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tempo_change_is_audible_in_the_render() {
    // kicks on beats 0, 4 and 7 (steps 0, 16, 28), double time from beat 4: they sound at
    // 0 s, 2 s (4 beats at 120) and 2.75 s (beat 7 is 3 beats at 240), and the render of 8
    // beats is 3 seconds, not 4
    let p0 = Project::routed();
    let k = chan(&p0, "Kick");
    let mut p = one_pattern(vec![Note::trigger(k, 0.0, None), Note::trigger(k, 16.0, None), Note::trigger(k, 28.0, None)], 8.0, 0.0);
    p.bpm = 120.0; // the constant base the test's timings assume
    p.tempo_points = vec![TempoPoint { beat: 4.0, bpm: 240.0, ramp: false }];
    let out = render(p, 8.0);
    assert_eq!(out.len(), 3 * SR as usize * 2, "2 s at 120 + 1 s at 240");
    let s120 = 60.0 / 120.0 * SR as f64; // a beat at 120, in (mono) frames
    let s240 = 60.0 / 240.0 * SR as f64;
    let hits = peaks(&out, 1e-4, (0.75 * s120) as usize).into_iter().map(|i| i as f64).collect::<Vec<_>>();
    let want = [0.0, 4.0 * s120, 4.0 * s120 + 3.0 * s240];
    assert_eq!(hits.len(), 3, "beats at {:?}", hits.iter().map(|h| h / s120).collect::<Vec<_>>());
    for (g, exp) in hits.iter().zip(&want) {
        assert!((g - exp).abs() <= 0.25 * s120, "onset at {} beats, expected {}", g / s120, exp / s120);
    }
}

#[test]
fn an_audio_clip_reads_on_across_a_tempo_point() {
    // two clicks in the source and a jump to double time inside the clip: the second click
    // comes from where the reading had actually got to (the map's integral) — with the
    // position mapped as beats × the current spb it would step back and replay the
    // pre-jump stretch, and the second click would never play
    let dir = tmp("clipcont");
    let wav = dir.join("clicks.wav");
    let sr = 48000u32;
    let click = |t: f64, buf: &mut Vec<f32>| {
        let at = (t * sr as f64) as usize;
        for i in 0..(0.05 * sr as f64) as usize {
            let v = (i as f32 * 440.0 * std::f32::consts::TAU / sr as f32).sin() * 0.5;
            buf[at * 2 + i * 2] = v;
            buf[at * 2 + i * 2 + 1] = v;
        }
    };
    let mut tone = vec![0f32; 2 * sr as usize * 2];
    click(0.25, &mut tone);
    click(1.25, &mut tone);
    wave_engine::sources::write_wav(&wav, &tone, sr).unwrap();
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    p.bpm = 120.0; // the timings assume it
    p.tempo_points = vec![TempoPoint { beat: 2.0, bpm: 240.0, ramp: false }];
    let e = Engine::new(p, Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(std::slice::from_ref(&wav), Some((0, 0.0))).unwrap();
    assert_eq!(clips.len(), 1);
    let out = e.render(0.0, 4.0, 0.0, sr).unwrap();
    assert_eq!(out.len(), (1.5 * SR as f64) as usize * 2, "1 s at 120 + 0.5 s at 240");
    let hits = peaks(&out, 1e-3, (0.1 * SR as f64) as usize);
    assert_eq!(hits.len(), 2, "clicks at {:?}", hits.iter().map(|h| *h as f64 / SR as f64).collect::<Vec<_>>());
    // the first at 0.25 s (before the point, 1:1), the second where the reading reached
    // src 1.25 s: 1 s of pre-point playback, then 0.25 s of source at the faster tempo
    for (got, want) in [(hits[0], 0.25), (hits[1], 1.25)] {
        assert!((got as f64 / SR as f64 - want).abs() < 0.02, "click at {} s, expected {want} s", got as f64 / SR as f64);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_offset_clip_reads_on_across_a_tempo_point() {
    // the same continuity with a clip offset: the offset's seconds are anchored at the
    // clip's own start tempo — converting them with the block's current spb would step the
    // position back at the point and replay (or drop) the source around it
    let dir = tmp("clipoff");
    let wav = dir.join("clicks2.wav");
    let sr = 48000u32;
    let mut tone = vec![0f32; (3.5 * sr as f64) as usize * 2];
    for t in [0.25f64, 2.25] {
        let at = (t * sr as f64) as usize;
        for i in 0..(0.05 * sr as f64) as usize {
            let v = (i as f32 * 440.0 * std::f32::consts::TAU / sr as f32).sin() * 0.5;
            tone[at * 2 + i * 2] = v;
            tone[at * 2 + i * 2 + 1] = v;
        }
    }
    wave_engine::sources::write_wav(&wav, &tone, sr).unwrap();
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    p.bpm = 120.0;
    p.tempo_points = vec![TempoPoint { beat: 2.0, bpm: 240.0, ramp: false }];
    let e = Engine::new(p, Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(std::slice::from_ref(&wav), Some((0, 0.0))).unwrap();
    // skip the first 2 beats (1 s at the start tempo) of the source, play 4 beats
    let with_offset = Clip { offset: 2.0, len: 4.0, ..e.project().clips.iter().find(|c| c.id == clips[0]).unwrap().clone() };
    e.apply(&[Op::PutClips { clips: vec![with_offset] }], false, None).unwrap();
    let out = e.render(0.0, 4.0, 0.0, sr).unwrap();
    let hits = peaks(&out, 1e-3, (0.1 * SR as f64) as usize);
    assert_eq!(hits.len(), 1, "clicks at {:?}", hits.iter().map(|h| *h as f64 / SR as f64).collect::<Vec<_>>());
    // the second click sits at source 2.25 s: 1 s of offset + 1 s of the first two beats,
    // then 1 more beat at the faster tempo - heard 1.25 s; the old conversion replays the
    // pre-point stretch instead and this click never sounds
    assert!((hits[0] as f64 / SR as f64 - 1.25).abs() < 0.02, "click at {} s, want 1.25 s", hits[0] as f64 / SR as f64);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_held_note_ends_where_its_beats_really_are() {
    // a 2-beat held note from beat 3 with double time at beat 4: the instrument is
    // released after the 0.75 s the two beats really take (0.5 + 0.25), not after the
    // onset tempo's 1.0 s
    let dir = tmp("held");
    let wav = dir.join("hold.wav");
    let spec = hound::WavSpec { channels: 1, sample_rate: SR, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..3 * SR {
        w.write_sample((i as f64 / SR as f64 * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.5).unwrap();
    }
    w.finalize().unwrap();
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(&[wav], None).unwrap();
    let p0 = e.project();
    let cid = p0.next_id;
    let ch = Channel {
        func: Default::default(),
        midi_out: None,
        frozen: false,
        id: cid,
        name: "Hold".into(),
        color: "#47b8a8".into(),
        src: ChannelSrc::Sample { source: srcs[0], sampler: SamplerState::default(), slices: vec![], chop: None },
        vol: VOL_UNITY,
        pan: 0.0,
        mute: false,
        solo: false,
        insert: None,
        root: SAMPLE_ROOT,
        group: None,
        harmony_of: None,
    };
    let pat = Pattern {
        id: 100,
        name: "P".into(),
        color: "#4f8ef7".into(),
        len: 8.0,
        min_len: 8.0,
        bar: 4.0,
        notes: vec![Note::new(cid, 12.0, 8.0, None)],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let mut ops: Vec<Op> = p0.inserts[0].fx.iter().map(|f| Op::RemoveFx { fx_id: f.id }).collect();
    ops.extend([
        Op::RemoveClips { ids: p0.clips.iter().map(|c| c.id).collect() },
        Op::SetBpm { bpm: 120.0 }, // the timings assume it
        Op::SetTempoPoints { points: vec![TempoPoint { beat: 4.0, bpm: 240.0, ramp: false }] },
        Op::PutChannel { channel: ch, index: None },
        Op::PutPattern { pattern: pat },
        Op::PutClips { clips: vec![clip(200, 0, 0.0, 8.0, 100)] },
    ]);
    e.apply(&ops, false, None).unwrap();
    let out = e.render(0.0, 8.0, 0.0, SR).unwrap();
    let sec = |t: f64| (t * SR as f64) as usize * 2;
    assert!(rms(&out[sec(1.6)..sec(1.8)]) > 0.1, "the note sounds (onset at 1.5 s)");
    // [2.3, 2.45]: after the true 0.75 s ending (1.5 + 0.75 = 2.25 s, release settled),
    // before the onset-tempo's 1.0 s ending (2.5 s, the render's own end)
    assert!(rms(&out[sec(2.3)..sec(2.45)]) < 1e-3, "the note ended by 2.3 s");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_loaded_map_is_bounded_like_the_op_path() {
    // a project file is data: nothing on the load path refused an over-cap `tempo_points`
    // (the op path errors at the cap and the compiled copy truncates), so a hand-edited or
    // foreign file would sit raw in the project and every consumer would pay for it — the
    // load brings the list to the same bound the op path enforces
    let p = Project::sketch();
    let mut v = serde_json::to_value(&p).unwrap();
    v["tempoPoints"] = serde_json::json!((0..5000)
        .map(|i| serde_json::json!({ "beat": i as f64 * 0.25, "bpm": 120.0, "ramp": false }))
        .collect::<Vec<_>>());
    let mut q = Project::from_json(v).unwrap();
    q.migrate();
    assert_eq!(q.tempo_points.len(), MAX_TEMPO_POINTS, "the raw list is capped on load");
    assert_eq!(
        q.tempo_points[MAX_TEMPO_POINTS - 1].beat,
        (MAX_TEMPO_POINTS - 1) as f64 * 0.25,
        "the kept points are the map's head, not a residue"
    );

    // the cap lands on the order `TempoMap::compile` plays, not the file's: an out-of-order
    // over-cap list that stores its beat-0 anchor LAST keeps it (compile sorts by the clamped
    // beat before it caps — capping the unsorted list would drop the opener and the next save
    // would write the loss)
    let mut v = serde_json::to_value(Project::sketch()).unwrap();
    let mut pts: Vec<serde_json::Value> =
        (1..=MAX_TEMPO_POINTS).map(|i| serde_json::json!({ "beat": i as f64 * 0.25, "bpm": 120.0, "ramp": false })).collect();
    pts.push(serde_json::json!({ "beat": 0.0, "bpm": 60.0, "ramp": false }));
    v["tempoPoints"] = serde_json::json!(pts);
    let mut q = Project::from_json(v).unwrap();
    q.migrate();
    assert_eq!(q.tempo_points.len(), MAX_TEMPO_POINTS);
    assert_eq!(q.tempo_points[0].beat, 0.0, "the beat-0 anchor survives the cap");
    assert_eq!(q.tempo_points[0].bpm, 60.0);
    assert_eq!(q.tempo_points[1].beat, 0.25, "the rest is sorted by beat");
    let again = q.clone();
    let mut twice = q.clone();
    twice.migrate();
    assert_eq!(twice, again, "migrate stays idempotent on the sorted list");
}

#[test]
fn a_note_deep_in_a_long_ramp_sounds() {
    // 60→300 over 64 beats: freezing the segment-start tempo per block drifts the
    // transport off the map's integral, and the late notes never reach the bounce
    let p0 = Project::routed();
    let h = chan(&p0, "Hat");
    let notes: Vec<Note> = (0..8u32).map(|i| Note::trigger(h, i as f32 * 32.0, None)).collect();
    let mut pt = one_pattern(notes, 64.0, 0.0);
    pt.bpm = 60.0;
    // a point's `ramp` is how it reaches the NEXT point: the beat-0 point glides to 300
    pt.tempo_points = vec![TempoPoint { beat: 0.0, bpm: 60.0, ramp: true }, TempoPoint { beat: 64.0, bpm: 300.0, ramp: false }];
    let out = render(pt, 64.0);
    assert_eq!(
        out.len(),
        (64.0 * 60.0 * (5.0f64).ln() / 240.0 * SR as f64).round() as usize * 2,
        "the render is the map's integral (stereo)"
    );
    // hat k (beat 8k, bpm 60+30k there) sounds at ∫60/bpm = 16·ln(1 + k/2) seconds
    let hits = peaks(&out, 1e-4, SR as usize);
    assert_eq!(hits.len(), 8, "hits at {:?}", hits.iter().map(|h| *h as f64 / SR as f64).collect::<Vec<_>>());
    for (k, got) in hits.iter().enumerate() {
        let want = 16.0 * (1.0 + 0.5 * k as f64).ln();
        assert!((*got as f64 / SR as f64 - want).abs() < 0.05, "hat {k} at {} s, expected {want:.3} s", *got as f64 / SR as f64);
    }
}

#[test]
fn dense_tempo_points_do_not_stall_the_block_walk() {
    // points closer than one block used to hit a passes-per-block cap that left frames
    // unscheduled: the events drift late and the last ones fall past the bounce
    let p0 = Project::routed();
    let h = chan(&p0, "Hat");
    let mut pt = one_pattern(
        vec![Note::trigger(h, 0.0, None), Note::trigger(h, 4.0, None), Note::trigger(h, 8.0, None), Note::trigger(h, 12.0, None)],
        4.0,
        0.0,
    );
    pt.bpm = 121.0;
    pt.tempo_points = (0..4096u32).map(|i| TempoPoint { beat: i as f64 / 1024.0, bpm: 121.0, ramp: false }).collect();
    let out = render(pt, 4.0);
    assert_eq!(out.len(), (4.0 * 60.0 / 121.0 * SR as f64) as usize * 2, "4 beats at 121");
    let hits = peaks(&out, 1e-4, (0.1 * SR as f64) as usize);
    assert_eq!(hits.len(), 4, "hits at {:?}", hits.iter().map(|h| *h as f64 / SR as f64).collect::<Vec<_>>());
    for (k, got) in hits.iter().enumerate() {
        let want = k as f64 * 60.0 / 121.0;
        assert!((*got as f64 / SR as f64 - want).abs() < 0.02, "hat {k} at {} s, expected {want} s", *got as f64 / SR as f64);
    }
}

#[test]
fn muted_notes_stay_in_the_pattern_but_never_sound() {
    // FL's Mute tool: a muted note keeps its place (the file keeps it, the pattern length
    // counts it) but the render does not play it, a looped cell does not repeat it, and the
    // export mirror leaves it out
    let p0 = Project::routed();
    let (h, k) = (chan(&p0, "Hat"), chan(&p0, "Kick"));
    let muted = |n: Note| Note { muted: true, ..n };
    let mut pt =
        one_pattern(vec![Note::trigger(h, 0.0, None), muted(Note::trigger(h, 8.0, None)), muted(Note::trigger(k, 2.0, None))], 4.0, 0.0);
    pt.patterns[0].channel_loops.insert(k, 4);
    let step_frames = 60.0 / 128.0 / 4.0 * SR as f64;
    let hits = peaks(&render(pt.clone(), 4.0), 1e-5, (step_frames * 0.75) as usize);
    assert_eq!(
        hits.len(),
        1,
        "only the unmuted hat at step 0 plays, got steps {:?}",
        hits.iter().map(|h| *h as f64 / step_frames).collect::<Vec<_>>()
    );
    let played: Vec<(Id, u32)> = wave_engine::model::played_notes(&pt.patterns[0]).iter().map(|n| (n.ch, n.step as u32)).collect();
    assert_eq!(played, vec![(h, 0)]);
    // kept in the file; a sounding note writes no key
    let json = serde_json::to_string(&pt.patterns[0].notes).unwrap();
    assert_eq!(json.matches("\"muted\":true").count(), 2);
    assert!(!json.contains("\"muted\":false"));
    let back: Vec<Note> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, pt.patterns[0].notes);
    // the same pattern unmuted plays all three channels' notes (the test hears what it claims)
    let mut open = pt.clone();
    for n in &mut open.patterns[0].notes {
        n.muted = false;
    }
    assert!(peaks(&render(open, 4.0), 1e-5, (step_frames * 0.75) as usize).len() > 1);
}

#[test]
fn a_channel_loop_sent_as_json_by_the_app_is_applied() {
    // the app sends ops as JSON: a `{channel: n}` map has string keys. Inside the tagged `Op`
    // enum serde used to refuse them ("invalid type: string, expected u64"), so turning on a
    // loop in the Channel Rack failed with an error and did nothing
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let h = chan(&e.project(), "Hat");
    let json = format!(
        r##"[{{"op":"putPattern","pattern":{{"id":40,"name":"P","color":"#fff","len":4,"minLen":4,"notes":[{{"ch":{h},"step":0,"len":1,"trig":true}}],"channelLoops":{{"{h}":3}},"channelRates":{{"{h}":6}}}}}}]"##
    );
    let ops: Vec<Op> = serde_json::from_str(&json).expect("the app's putPattern parses");
    e.apply(&ops, false, None).unwrap();
    let pt = e.project().patterns.iter().find(|p| p.id == 40).unwrap().clone();
    assert_eq!(pt.channel_loops.get(&h), Some(&3));
    assert_eq!(pt.channel_rates.get(&h), Some(&6));
    // and the same through a JSON value (Tauri's command arguments)
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let _: Vec<Op> = serde_json::from_value(v).expect("as a value too");
}

#[test]
fn an_automatic_loop_follows_the_channels_notes() {
    // FL's Bar loop point: one bar of hats in a four-bar pattern loops every bar; a hat in
    // bar 2 makes it two bars; Beat loops at the beat after the last hit
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let (h, k) = (chan(&e.project(), "Hat"), chan(&e.project(), "Kick"));
    let mut pt = Pattern {
        id: 41,
        name: "A".into(),
        color: "#fff".into(),
        len: 16.0,
        min_len: 16.0,
        bar: 4.0,
        notes: vec![Note::trigger(h, 0.0, None), Note::trigger(h, 6.0, None), Note::trigger(k, 0.0, None), Note::trigger(k, 60.0, None)],
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::from([(h, wave_engine::LoopMode::Bar)]),
        cc: Vec::new(),
        feel: Default::default(),
    };
    e.apply(&[Op::PutPattern { pattern: pt.clone() }], false, None).unwrap();
    let got = |e: &Engine| e.project().patterns.iter().find(|p| p.id == 41).unwrap().channel_loops.clone();
    assert_eq!(got(&e).get(&h), Some(&16));
    assert_eq!(got(&e).get(&k), None, "a channel without a mode does not loop");
    pt.notes.push(Note::trigger(h, 20.0, None));
    e.apply(&[Op::PutPattern { pattern: pt.clone() }], false, None).unwrap();
    assert_eq!(got(&e).get(&h), Some(&32));
    pt.channel_loop_modes.insert(h, wave_engine::LoopMode::Beat);
    e.apply(&[Op::PutPattern { pattern: pt.clone() }], false, None).unwrap();
    assert_eq!(got(&e).get(&h), Some(&24));
    // in a 1/8-triplet lane a bar is 12 of its steps
    pt.notes.retain(|n| n.ch != h || n.step < 1.0);
    pt.channel_rates.insert(h, 3);
    pt.channel_loop_modes.insert(h, wave_engine::LoopMode::Bar);
    e.apply(&[Op::PutPattern { pattern: pt }], false, None).unwrap();
    assert_eq!(got(&e).get(&h), Some(&12));
    // the app sends the modes as JSON with string channel ids
    let json = format!(
        r##"[{{"op":"putPattern","pattern":{{"id":42,"name":"P","color":"#fff","len":4,"minLen":4,"notes":[],"channelLoopModes":{{"{h}":"bar"}}}}}}]"##
    );
    let ops: Vec<Op> = serde_json::from_str(&json).unwrap();
    e.apply(&ops, false, None).unwrap();
    assert_eq!(e.project().patterns.iter().find(|p| p.id == 42).unwrap().channel_loops.get(&h), Some(&16));
}

#[test]
fn the_loop_bound_counts_a_part_step_at_the_pattern_end() {
    // a 7/8 bar of 1/8 triplets holds 10.5 lane steps: a one-step loop plays 11 times, not 10
    // (graph.rs schedules the repeat that starts in the last half step), and the bound must
    // count that one too: 6000 hits are 66 000 scheduled notes, past MAX_LOOP_NOTES
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    let h = chan(&e.project(), "Hat");
    let pt = |hits: usize| Pattern {
        id: 43,
        name: "7/8".into(),
        color: "#fff".into(),
        len: 3.5,
        min_len: 3.5,
        bar: 3.5,
        notes: (0..hits).map(|i| Note::trigger(h, i as f32 * 1e-4, None)).collect(),
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::from([(h, 1)]),
        channel_rates: std::collections::BTreeMap::from([(h, 3)]),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let err = e.apply(&[Op::PutPattern { pattern: pt(6000) }], false, None).unwrap_err().to_string();
    assert!(err.contains("may not repeat into more than"), "{err}");
    // 5957 hits x 11 = 65 527 notes still fit
    e.apply(&[Op::PutPattern { pattern: pt(5957) }], false, None).unwrap();
}
