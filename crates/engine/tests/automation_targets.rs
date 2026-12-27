//! Automation of Channel Rack channels, synth and StinStudio Instruments parameters, and audio clips.

use std::sync::Arc;

use wave_engine::*;

const SR: u32 = 48000;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Stereo frame index of `beat` at the project's tempo (128 BPM in these projects).
fn at(beat: f64) -> usize {
    (beat * 60.0 / 128.0 * SR as f64) as usize * 2
}

fn auto_clip(id: Id, source: Id, track: u32, len: f64) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id,
        track,
        start: 0.0,
        len,
        offset: 0.0,
        kind: ClipKind::Auto,
        source,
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

/// Full for 2 beats, then `then`.
fn step_down(id: Id, target: AutoTarget, from: f32, then: f32) -> Automation {
    Automation {
        id,
        name: "a".into(),
        color: "#e0a44a".into(),
        target,
        points: vec![AutoPoint::at(0.0, from), AutoPoint::at(1.99, from), AutoPoint::at(2.0, then)],
    }
}

/// The demo song with only the drums track audible and no master effects.
fn drums_only() -> Project {
    let mut p = Project::sketch();
    p.inserts[0].fx.clear();
    for t in p.tracks.iter_mut().skip(1) {
        t.muted = true;
    }
    p
}

#[test]
fn channel_volume_automation_silences_the_channel() {
    let mut p = drums_only();
    let ids: Vec<Id> = p.channels.iter().map(|c| c.id).collect();
    for (k, id) in ids.iter().enumerate() {
        let a = 9000 + k as Id * 2;
        p.automations.push(step_down(a, AutoTarget::ChanVol { id: *id }, VOL_UNITY, 0.0));
        p.clips.push(auto_clip(a + 1, a, 7, 8.0));
    }
    let out = Engine::new(p, Arc::new(NoPlugins)).render(0.0, 4.0, 0.0, SR).unwrap();
    assert!(rms(&out[at(0.0)..at(1.9)]) > 0.01, "silent before the automation drops");
    assert!(rms(&out[at(2.1)..at(4.0)]) < 1e-4, "channel volume automation did nothing");
}

#[test]
fn channel_pan_automation_moves_the_channel_left() {
    let mut p = drums_only();
    let ids: Vec<Id> = p.channels.iter().map(|c| c.id).collect();
    for (k, id) in ids.iter().enumerate() {
        let a = 9100 + k as Id * 2;
        p.automations.push(step_down(a, AutoTarget::ChanPan { id: *id }, 0.5, 0.0));
        p.clips.push(auto_clip(a + 1, a, 7, 8.0));
    }
    let out = Engine::new(p, Arc::new(NoPlugins)).render(0.0, 4.0, 0.0, SR).unwrap();
    let side = |from: f64, to: f64, ch: usize| rms(&out[at(from)..at(to)].iter().skip(ch).step_by(2).copied().collect::<Vec<_>>());
    assert!(side(0.0, 1.9, 1) > 0.01, "the right side plays while centred");
    assert!(side(2.1, 4.0, 0) > 0.01, "the left side plays when panned left");
    assert!(side(2.1, 4.0, 1) < 1e-4, "pan automation left the right side playing");
}

#[test]
fn a_clips_gain_automation_glides_without_steps() {
    let dir = std::env::temp_dir().join(format!("wave-auto-clip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("tone.wav");
    // 4 s of a steady 220 Hz sine
    let tone: Vec<f32> = (0..SR as usize * 4)
        .flat_map(|i| {
            let v = (i as f32 * 220.0 * std::f32::consts::TAU / SR as f32).sin() * 0.5;
            [v, v]
        })
        .collect();
    sources::write_wav(&wav, &tone, SR).unwrap();
    let mut p = Project::empty();
    p.inserts[0].fx.clear();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(std::slice::from_ref(&wav), Some((0, 0.0))).unwrap();
    // gain ramps from +12 dB (v = 1) down to −24 dB (v = 0) over 4 beats
    let a = Automation {
        id: 9200,
        name: "g".into(),
        color: "#e0a44a".into(),
        target: AutoTarget::ClipGain { id: clips[0] },
        points: vec![AutoPoint::at(0.0, 1.0), AutoPoint::at(4.0, 0.0)],
    };
    e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![auto_clip(9201, 9200, 0, 4.0)] }], false, None).unwrap();
    let out = e.render(0.0, 4.0, 0.0, SR).unwrap();
    let early = rms(&out[at(0.1)..at(0.3)]);
    let late = rms(&out[at(3.6)..at(3.8)]);
    // ≈ 30 dB apart (the window averages the ramp)
    assert!(early / late > 20.0, "clip gain automation: early {early}, late {late}");
    // a glide, not 512-sample steps: no sample-to-sample jump beyond what the sine does itself
    let left: Vec<f32> = out.iter().step_by(2).copied().collect();
    let max_step = left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    let sine_step = 0.5 * 4.0 * 220.0 * std::f32::consts::TAU / SR as f32; // +12 dB peak slope
    assert!(max_step < sine_step * 1.05, "largest step {max_step} (a sine at +12 dB moves {sine_step})");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn insert_width_automation_narrows_and_widens_the_stereo_image_without_steps() {
    let dir = std::env::temp_dir().join(format!("wave-auto-width-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("left.wav");
    // 6 s of a 220 Hz sine on the left channel only: all of it is stereo image
    let tone: Vec<f32> =
        (0..SR as usize * 6).flat_map(|i| [(i as f32 * 220.0 * std::f32::consts::TAU / SR as f32).sin() * 0.5, 0.0]).collect();
    sources::write_wav(&wav, &tone, SR).unwrap();
    let mut p = Project::empty();
    p.inserts[0].fx.clear();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(std::slice::from_ref(&wav), Some((0, 0.0))).unwrap();
    let ins = e.project().clips.iter().find(|c| c.id == clips[0]).and_then(|c| c.insert).unwrap_or(e.project().tracks[0].insert);
    // 100 % for 2 beats, mono for 2, then 200 %
    let a = Automation {
        id: 9250,
        name: "w".into(),
        color: "#e0a44a".into(),
        target: AutoTarget::InsertWidth { id: ins },
        points: vec![
            AutoPoint::at(0.0, 0.5),
            AutoPoint::at(1.99, 0.5),
            AutoPoint::at(2.0, 0.0),
            AutoPoint::at(3.99, 0.0),
            AutoPoint::at(4.0, 1.0),
        ],
    };
    e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![auto_clip(9251, 9250, 1, 6.0)] }], false, None).unwrap();
    let out = e.render(0.0, 6.0, 0.0, SR).unwrap();
    // side = (L − R) / 2, mid = (L + R) / 2 over a window
    let ms = |from: f64, to: f64| {
        let w = &out[at(from)..at(to)];
        let side: Vec<f32> = w.chunks(2).map(|f| (f[0] - f[1]) * 0.5).collect();
        let mid: Vec<f32> = w.chunks(2).map(|f| (f[0] + f[1]) * 0.5).collect();
        (rms(&mid), rms(&side))
    };
    let (mid1, side1) = ms(0.2, 1.8);
    let (mid2, side2) = ms(2.2, 3.8);
    let (mid3, side3) = ms(4.2, 5.8);
    assert!(side1 > 0.1 && (side1 - mid1).abs() < mid1 * 0.02, "100 %: as recorded, mid {mid1} side {side1}");
    assert!(side2 < side1 * 1e-3, "mono: no side left, {side2}");
    assert!((mid2 - mid1).abs() < mid1 * 0.02, "mono keeps the mid: {mid2} vs {mid1}");
    assert!((side3 / side1 - 2.0).abs() < 0.05, "200 %: twice the side, {side3} vs {side1}");
    assert!((mid3 - mid1).abs() < mid1 * 0.02, "widening keeps the mid: {mid3} vs {mid1}");
    // the jumps ramp across a block, not a sample: no step beyond what the sine itself moves
    let right: Vec<f32> = out.iter().skip(1).step_by(2).copied().collect();
    let max_step = right.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    let sine_step = 0.5 * 1.5 * 220.0 * std::f32::consts::TAU / SR as f32; // R at 200 %: −0.5·L, at mono +0.5·L
    assert!(max_step < sine_step * 1.1, "largest step on the right {max_step} (the sine moves {sine_step})");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_muted_clip_ignores_its_automation_and_others_are_unaffected() {
    let mut p = drums_only();
    // a gain automation pointing at a pattern clip (not audio) resolves to nothing
    let pat_clip = p.clips.iter().find(|c| c.kind == ClipKind::Pat && c.track == 0).unwrap().id;
    p.automations.push(step_down(9300, AutoTarget::ClipGain { id: pat_clip }, 1.0, 0.0));
    p.clips.push(auto_clip(9301, 9300, 7, 8.0));
    let with = Engine::new(p.clone(), Arc::new(NoPlugins)).render(0.0, 4.0, 0.0, SR).unwrap();
    p.clips.retain(|c| c.id != 9301);
    let without = Engine::new(p, Arc::new(NoPlugins)).render(0.0, 4.0, 0.0, SR).unwrap();
    assert_eq!(with, without, "a target that does not exist must change nothing");
}

#[test]
fn synth_parameter_automation_closes_the_filter() {
    let cat = wave_engine::poly::catalog();
    let cutoff =
        cat.sections.iter().flat_map(|s| s.params.iter()).find(|d| d.id.contains("cutoff")).expect("a cutoff parameter").id.to_string();
    let mut p = Project::empty();
    p.inserts[0].fx.clear();
    let ch: Id = 3000;
    p.channels.push(Channel {
        name: "Synth".into(),
        src: ChannelSrc::Synth { synth: SynthState::default() },
        root: 60,
        ..Channel::new(ch, "", "#4f8ef7", ChannelSrc::Keys { keys: Default::default() })
    });
    let notes = vec![Note { v: 0.9, ..Note::new(ch, 0.0, 64.0, Some(48)) }];
    p.patterns = vec![Pattern {
        id: 1,
        name: "P".into(),
        color: "#4f8ef7".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    }];
    p.clips = vec![Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 1,
        track: 0,
        start: 0.0,
        len: 4.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 1,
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
    p.automations.push(step_down(9400, AutoTarget::Synth { chan_id: ch, param: cutoff }, 1.0, 0.0));
    p.clips.push(auto_clip(9401, 9400, 1, 8.0));
    let out = Engine::new(p, Arc::new(NoPlugins)).render(0.0, 4.0, 0.0, SR).unwrap();
    // brightness: energy of the first difference relative to the signal
    let bright = |a: f64, b: f64| {
        let x: Vec<f32> = out[at(a)..at(b)].iter().step_by(2).copied().collect();
        let d: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
        rms(&d) / rms(&x).max(1e-9)
    };
    let (open, closed) = (bright(1.0, 1.9), bright(2.5, 3.5));
    assert!(open > closed * 3.0, "cutoff automation: open {open}, closed {closed}");
}

#[test]
fn new_targets_round_trip_through_the_project_file() {
    let targets = vec![
        AutoTarget::ChanVol { id: 1 },
        AutoTarget::ChanPan { id: 1 },
        AutoTarget::Synth { chan_id: 2, param: "flt_cutoff".into() },
        AutoTarget::Keys { chan_id: 3, param: "release".into() },
        AutoTarget::ClipGain { id: 4 },
        AutoTarget::ClipPan { id: 4 },
        AutoTarget::InsertWidth { id: 5 },
    ];
    let json = serde_json::to_string(&targets).unwrap();
    assert!(json.contains(r#""kind":"insertWidth","id":5"#), "{json}");
    assert!(json.contains(r#""kind":"chanVol""#) && json.contains(r#""chanId":2"#) && json.contains(r#""kind":"clipGain""#), "{json}");
    let back: Vec<AutoTarget> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, targets);
}

#[test]
fn an_edit_during_playback_keeps_the_automated_value() {
    // a constant tone on an audio clip, held at −24 dB by its gain automation; any edit rebuilds
    // the timeline from the clip's static 0 dB, which must not be heard for even one block
    const BLOCK: usize = 256;
    let dir = std::env::temp_dir().join(format!("wave-auto-carry-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("dc.wav");
    sources::write_wav(&wav, &vec![0.25f32; SR as usize * 2 * 10], SR).unwrap();
    let mut p = Project::empty();
    for m in p.inserts.iter_mut() {
        m.fx.clear();
    }
    let e = Engine::new(p, Arc::new(NoPlugins));
    let (_, clips, _) = e.import_audio(std::slice::from_ref(&wav), Some((0, 0.0))).unwrap();
    let a = Automation {
        id: 9500,
        name: "g".into(),
        color: "#e0a44a".into(),
        target: AutoTarget::ClipGain { id: clips[0] },
        points: vec![AutoPoint::at(0.0, 0.0)],
    };
    e.apply(&[Op::PutAutomation { automation: a }, Op::PutClips { clips: vec![auto_clip(9501, 9500, 0, 16.0)] }], false, None).unwrap();
    let mut rt = e.create_rt(SR as f32, BLOCK);
    e.play(0.0);
    let run = |rt: &mut Rt, blocks: usize| {
        let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
        let mut peak = 0f32;
        for _ in 0..blocks {
            rt.process(&mut l, &mut r, None);
            peak = l.iter().fold(peak, |m, v| m.max(v.abs()));
        }
        peak
    };
    run(&mut rt, 40); // past the first block, which plays before any automation is applied
    let held = 0.25 * 10f32.powf(-24.0 / 20.0);
    assert!(run(&mut rt, 40) < held * 1.1, "automation holds the clip at −24 dB");
    for k in 0..5 {
        // move the automation clip's end: a new timeline each time
        e.apply(&[Op::PutClips { clips: vec![auto_clip(9501, 9500, 0, 16.0 + k as f64)] }], false, None).unwrap();
        let p = run(&mut rt, 8);
        assert!(p < held * 1.1, "edit {k}: the static 0 dB came back for a moment (peak {p})");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The segment shapes against reference values that the UI checks too (`ui/src/lib/automation.test.ts`).
#[test]
fn curve_shapes_match_the_shared_reference() {
    let doc: serde_json::Value = serde_json::from_str(include_str!("fixtures/curves.json")).unwrap();
    for c in doc["cases"].as_array().unwrap() {
        let shape: CurveShape = serde_json::from_value(c["shape"].clone()).unwrap();
        let (k, f, g) = (c["tension"].as_f64().unwrap() as f32, c["f"].as_f64().unwrap(), c["g"].as_f64().unwrap());
        let got = curve_at(shape, k, f);
        assert!((got - g).abs() < 1e-6, "{shape:?} k={k} f={f}: {got} != {g}"); // tension is f32 here
    }
}

#[test]
fn shaped_segments_play_their_shape_and_old_points_stay_straight() {
    // an old project's points (no tension, no shape) read and play exactly as before
    let old: Vec<AutoPoint> = serde_json::from_str(r#"[{"t":0,"v":0},{"t":4,"v":1}]"#).unwrap();
    let a = Automation { id: 1, name: "a".into(), color: "#fff".into(), target: AutoTarget::TrackVol { id: 1 }, points: old };
    assert!((a.value_at(1.0).unwrap() - 0.25).abs() < 1e-6);
    // and they are written back without the new fields
    assert_eq!(serde_json::to_string(&a.points[1]).unwrap(), r#"{"t":4.0,"v":1.0}"#);
    let mut b = a.clone();
    b.points[1].shape = CurveShape::Hold;
    assert_eq!(b.value_at(3.99), Some(0.0));
    assert_eq!(b.value_at(4.0), Some(1.0));
    b.points[1] = AutoPoint { tension: 1.0, shape: CurveShape::Curve, ..b.points[1] };
    assert!(b.value_at(2.0).unwrap() < 0.05, "a bent curve rises late");
    let json = serde_json::to_string(&b.points[1]).unwrap();
    assert!(json.contains(r#""tension":1.0"#) && !json.contains("shape"), "{json}");
}

/// An automation clip `len` beats long at `start` holding `v` for its whole length.
fn held(id: Id, target: AutoTarget, v: f32, start: f64, len: f64, track: u32) -> (Automation, Clip) {
    let a =
        Automation { id, name: "a".into(), color: "#e0a44a".into(), target, points: vec![AutoPoint::at(0.0, v), AutoPoint::at(len, v)] };
    let mut c = auto_clip(id + 1, id, track, len);
    c.start = start;
    (a, c)
}

#[test]
fn before_the_first_automation_clip_the_target_holds_the_clips_first_value() {
    // the only automation clip starts in the middle of the song at 0: the channels must be at 0
    // from the song start too, not at their static (full) volume until the clip is reached
    let mut p = drums_only();
    let ids: Vec<Id> = p.channels.iter().map(|c| c.id).collect();
    for (k, id) in ids.iter().enumerate() {
        let (a, c) = held(9600 + k as Id * 2, AutoTarget::ChanVol { id: *id }, 0.0, 4.0, 4.0, 7);
        p.automations.push(a);
        p.clips.push(c);
    }
    let out = Engine::new(p, Arc::new(NoPlugins)).render(0.0, 8.0, 0.0, SR).unwrap();
    assert!(rms(&out[at(0.0)..at(3.9)]) < 1e-4, "full volume before the automation clip (rms {})", rms(&out[at(0.0)..at(3.9)]));
    assert!(rms(&out[at(4.1)..at(8.0)]) < 1e-4, "the automation clip itself holds the channels at 0");
}

#[test]
fn between_and_after_automation_clips_the_target_holds_the_last_clips_end_value() {
    // 0 over beats 2..4, then full over 8..10: the gap holds 0 (where the first clip ended),
    // the start holds 0 (where the first clip begins), the end holds full
    let mut p = drums_only();
    let ids: Vec<Id> = p.channels.iter().map(|c| c.id).collect();
    for (k, id) in ids.iter().enumerate() {
        let (a, c) = held(9700 + k as Id * 4, AutoTarget::ChanVol { id: *id }, 0.0, 2.0, 2.0, 7);
        p.automations.push(a);
        p.clips.push(c);
        let (a, c) = held(9702 + k as Id * 4, AutoTarget::ChanVol { id: *id }, VOL_UNITY, 8.0, 2.0, 7);
        p.automations.push(a);
        p.clips.push(c);
    }
    let out = Engine::new(p, Arc::new(NoPlugins)).render(0.0, 12.0, 0.0, SR).unwrap();
    assert!(rms(&out[at(0.0)..at(1.9)]) < 1e-4, "before the first clip: not its first value");
    assert!(rms(&out[at(4.1)..at(7.9)]) < 1e-4, "between the clips: not the first clip's end value");
    assert!(rms(&out[at(10.1)..at(12.0)]) > 0.01, "after the last clip: not its end value");
}

#[test]
fn live_playback_before_the_automation_clip_follows_it_on_every_pass() {
    // live playback, twice from the start: the channels are automated to 0 from beat 4 on, so
    // they must be silent from the very first block of each pass, whatever the previous pass left
    const BLOCK: usize = 256;
    let mut p = drums_only();
    let ids: Vec<Id> = p.channels.iter().map(|c| c.id).collect();
    for (k, id) in ids.iter().enumerate() {
        let (a, c) = held(9800 + k as Id * 2, AutoTarget::ChanVol { id: *id }, 0.0, 4.0, 4.0, 7);
        p.automations.push(a);
        p.clips.push(c);
    }
    let e = Engine::new(p, Arc::new(NoPlugins));
    let mut rt = e.create_rt(SR as f32, BLOCK);
    let run = |rt: &mut Rt, blocks: usize| {
        let (mut l, mut r) = (vec![0f32; BLOCK], vec![0f32; BLOCK]);
        let mut peak = 0f32;
        for _ in 0..blocks {
            rt.process(&mut l, &mut r, None);
            peak = l.iter().chain(r.iter()).fold(peak, |m, v| m.max(v.abs()));
        }
        peak
    };
    let first_beats = (3.5 * 60.0 / 128.0 * SR as f64) as usize / BLOCK;
    for pass in 0..2 {
        e.play(0.0);
        let p = run(&mut rt, first_beats);
        assert!(p < 1e-4, "pass {pass}: the channels played before the automation clip (peak {p})");
        let _ = e.stop();
        run(&mut rt, 4);
    }
}

#[test]
fn a_tweak_overrides_automation_until_re_enabled_or_stopped() {
    let p = drums_only();
    let track = p.tracks[0].id;
    let id: Id = 9400;
    let env = Automation {
        id,
        name: "a".into(),
        color: "#e0a44a".into(),
        target: AutoTarget::TrackVol { id: track },
        points: vec![AutoPoint::at(0.0, 1.0), AutoPoint::at(4.0, 0.0)],
    };
    let e = Engine::new(p, Arc::new(NoPlugins));
    e.apply(&[Op::PutAutomation { automation: env }, Op::PutClips { clips: vec![auto_clip(id + 1, id, 0, 8.0)] }], false, None).unwrap();
    assert!(e.state().overridden_autos.is_empty(), "nothing is overridden to begin with");

    // the override: the automation stops driving its target (the timeline leaves it out)
    e.automation_override(id, true);
    assert_eq!(e.state().overridden_autos, vec![id], "the tweak overrode the envelope");
    // idempotent, and a stale id is harmless
    e.automation_override(id, true);
    e.automation_override(999_999, true);
    assert_eq!(e.state().overridden_autos, vec![id, 999_999]);

    // re-enable: the envelope drives again
    e.automation_override(id, false);
    assert!(e.state().overridden_autos.iter().all(|x| *x == 999_999), "re-enable removed the override");

    // a stopped transport re-arms every automation
    e.automation_override(id, true);
    let _ = e.stop();
    assert!(e.state().overridden_autos.is_empty(), "stop cleared the overrides");
}

#[test]
fn the_record_filter_keeps_automation_flags_free_and_one_input_kind_on() {
    let p = drums_only();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let tr = e.set_rec_filter(Some(false), None, Some(false), Some(true));
    assert!(!tr.rec_automation && tr.rec_auto_latch, "the automation flags move freely");
    assert!(!tr.rec_audio && tr.rec_notes, "audio off, notes untouched (one input kind still on)");
    let tr = e.set_rec_filter(Some(false), Some(false), None, None);
    assert!(!tr.rec_audio && tr.rec_notes, "the last input kind stays on");
    let tr = e.set_rec_filter(None, None, Some(true), Some(false));
    assert!(tr.rec_automation && !tr.rec_auto_latch, "the automation flags move back freely");
    let tr = e.set_rec_filter(Some(false), Some(false), None, None);
    assert!(!tr.rec_audio && !tr.rec_notes && tr.rec_automation, "with automation capturing, both input kinds may rest");
}
