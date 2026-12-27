//! Vertex's loaded files through the engine: the Loaded sample (Sample mode), a User wavetable,
//! the Loaded table tuning and the Input mode's insert, each heard in a render, and each gone
//! with its source.

use std::sync::Arc;

use wave_engine::dsp::suite::vertex::params::TABLES as FACTORY_NAMES;
use wave_engine::*;

const CH: Id = 5300;

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

fn song() -> Arc<Engine> {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    let synth = SynthState { vertex: Some(VertexState::default()), ..SynthState::default() };
    p.channels.push(Channel::new(CH, "Vertex", "#7bd1ff", ChannelSrc::Synth { synth }));
    let e = Engine::new(p, Arc::new(NoPlugins));
    // one held note over the first two bars
    let pat = Pattern {
        id: 9100,
        name: "Hold".into(),
        color: "#7bd1ff".into(),
        len: 8.0,
        min_len: 8.0,
        bar: 4.0,
        notes: vec![Note::new(CH, 0.0, 28.0, Some(57))],
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let clip = Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 9101,
        track: 0,
        start: 0.0,
        len: 8.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 9100,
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
    };
    e.apply(&[Op::PutPattern { pattern: pat }, Op::PutClips { clips: vec![clip] }], false, None).unwrap();
    e
}

fn put(e: &Engine, f: impl FnOnce(&mut VertexState)) {
    let mut c = e.project().channel(CH).unwrap().clone();
    if let ChannelSrc::Synth { synth } = &mut c.src {
        f(synth.vertex.as_mut().unwrap());
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
}

fn render(e: &Engine) -> Vec<f32> {
    e.render(0.0, 4.0, 0.5, 48_000).unwrap()
}

/// A recording: a rich tone (saw-ish, 3 harmonics) at 110 Hz with an amplitude wobble.
fn recording(e: &Engine, tag: &str) -> Id {
    let path = std::env::temp_dir().join(format!("stin-vertex-{tag}-{}.wav", std::process::id()));
    let data: Vec<f32> = (0..48_000)
        .flat_map(|i| {
            let t = i as f32 / 48_000.0;
            let w = std::f32::consts::TAU * 110.0 * t;
            let y = (w.sin() + 0.5 * (2.0 * w).sin() + 0.33 * (3.0 * w).sin()) * 0.3 * (1.0 + 0.3 * (6.0 * t).sin());
            [y, y]
        })
        .collect();
    wave_engine::sources::write_wav(&path, &data, 48_000).unwrap();
    let (ids, _, errs) = e.import_audio(std::slice::from_ref(&path), None).unwrap();
    assert!(errs.is_empty());
    let _ = std::fs::remove_file(path);
    ids[0]
}

#[test]
fn the_loaded_sample_plays_in_sample_mode_and_goes_with_its_source() {
    let e = song();
    put(&e, |v| {
        v.params.insert("osca_mode".into(), 3.0); // Sample
        v.params.insert("osca_source".into(), 1.0); // Loaded sample
    });
    let factory = render(&e);
    assert!(rms(&factory) < 1e-4, "nothing loaded: Loaded sample is silent");
    let id = recording(&e, "sample");
    put(&e, |v| v.sample = Some(id));
    let loaded = render(&e);
    assert!(rms(&loaded) > 1e-3, "the loaded sample sounds");

    e.apply(&[Op::RemoveSource { id }], false, None).unwrap();
    let v = wave_engine::dsp::suite::vstudio::full(e.project().channel(CH).unwrap()).cloned().unwrap();
    assert_eq!(v.sample, None);
}

#[test]
fn a_user_wavetable_plays_its_recordings_cycles() {
    let e = song();
    let user1 = FACTORY_NAMES.len() as f64;
    put(&e, |v| {
        v.params.insert("osca_table".into(), user1);
    });
    let empty = render(&e);
    let id = recording(&e, "table");
    put(&e, |v| {
        v.tables.insert(0, id);
    });
    let loaded = render(&e);
    assert!(rms(&loaded) > 1e-3);
    assert!(diff(&empty, &loaded) > 1e-3, "User 1 plays the loaded cycles, not the empty slot's sine");
    assert!(e.apply(&[], false, None).is_ok());
    let mut bad = e.project().channel(CH).unwrap().clone();
    if let ChannelSrc::Synth { synth } = &mut bad.src {
        synth.vertex.as_mut().unwrap().tables.insert(9, id);
    }
    assert!(e.apply(&[Op::PutChannel { channel: bad, index: None }], false, None).is_err(), "only User 1 to 8");
}

#[test]
fn a_loaded_tuning_retunes_the_keys() {
    let e = song();
    put(&e, |v| {
        v.params.insert("tuning".into(), 1.0); // Loaded table
    });
    let equal = render(&e);
    let dir = std::env::temp_dir().join(format!("stin-vertex-tuning-{}.scl", std::process::id()));
    // a 7-note scale, far from equal temperament
    std::fs::write(&dir, "! test\nStretched\n7\n!\n180.0\n370.0\n510.0\n700.0\n890.0\n1060.0\n1230.0\n").unwrap();
    assert_eq!(e.vertex_tuning(CH, Some(&dir)).unwrap().as_deref(), dir.file_name().and_then(|n| n.to_str()));
    let tuned = render(&e);
    assert!(diff(&equal, &tuned) > 1e-3, "the scale moves the held note");
    assert_eq!(e.vertex_tuning(CH, None).unwrap(), None);
    let back = render(&e);
    assert!(diff(&equal, &back) < 1e-4, "cleared: equal temperament again");
    let _ = std::fs::remove_file(dir);
}

#[test]
fn input_mode_plays_the_insert_the_channel_listens_to() {
    let e = song();
    let ins = e.project().inserts.iter().find(|m| m.id != 0).map(|m| m.id).expect("a mixer insert");
    put(&e, |v| {
        v.params.insert("osca_mode".into(), 10.0); // Input
    });
    let silent = render(&e);
    // an audio clip on a track whose insert the channel listens to
    let id = recording(&e, "input");
    let mut clip = e.project().clips[0].clone();
    clip.id = 9102;
    clip.kind = ClipKind::Audio;
    clip.source = id;
    clip.track = 1;
    clip.insert = Some(ins);
    e.apply(&[Op::PutClips { clips: vec![clip] }], false, None).unwrap();
    let with_clip = render(&e);
    put(&e, |v| v.input = Some(ins));
    let heard = render(&e);
    assert!(rms(&silent) < rms(&heard));
    assert!(diff(&with_clip, &heard) > 1e-3, "the Input oscillator plays the insert's audio");
}
