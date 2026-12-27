//! Pulse through the engine: a recording loaded on a lane plays as that lane's sample layer (live
//! and in a render, gone with its source), and Perform's Record writes the pads played into a new
//! pattern.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use wave_engine::dsp::suite::pstudio;
use wave_engine::dsp::suite::pulse::params::{g, GLOBAL};
use wave_engine::midi::MidiMsg;
use wave_engine::*;

const CH: Id = 5000;

fn song() -> Arc<Engine> {
    let mut p = Project::routed();
    p.inserts[0].fx.clear();
    let mut v = PulseState::default();
    assert!(pstudio::load_preset(&mut v, 0));
    // the sequencer off: only the notes below play
    v.params.insert(pstudio::table()[GLOBAL + g::SEQ].id.to_string(), 0.0);
    let synth = SynthState { pulse: Some(v), ..SynthState::default() };
    p.channels.push(Channel::new(CH, "Pulse", "#f08a4b", ChannelSrc::Synth { synth }));
    Engine::new(p, Arc::new(NoPlugins))
}

fn put_pulse(e: &Engine, f: impl FnOnce(&mut PulseState)) {
    let mut c = e.project().channel(CH).unwrap().clone();
    if let ChannelSrc::Synth { synth } = &mut c.src {
        f(synth.pulse.as_mut().unwrap());
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
}

fn pulse_of(e: &Engine) -> PulseState {
    pstudio::full(e.project().channel(CH).unwrap()).cloned().unwrap()
}

/// A free lane (Off in the first kit) hit by a note on its trigger key at beat 0.
fn hit_lane(e: &Engine, lane: usize) {
    let key = pstudio::values(&pulse_of(e), None)
        [wave_engine::dsp::suite::pulse::params::lane(lane, wave_engine::dsp::suite::pulse::params::l::KEY)];
    let pat = Pattern {
        id: 9000,
        name: "Hit".into(),
        color: "#f08a4b".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes: vec![Note::new(CH, 0.0, 1.0, Some(key.round() as u8))],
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
        id: 9001,
        track: 0,
        start: 0.0,
        len: 4.0,
        offset: 0.0,
        kind: ClipKind::Pat,
        source: 9000,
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
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

#[test]
fn a_recording_on_a_lane_plays_with_its_sample_rows_and_goes_with_its_source() {
    let e = song();
    let lane = 20; // Off in the first kit: only the sample sounds
    hit_lane(&e, lane);
    let quiet = e.render(0.0, 2.0, 0.5, 48_000).unwrap();
    assert!(rms(&quiet) < 1e-4, "an Off lane without a sample is silent");

    let path = std::env::temp_dir().join(format!("stin-pulse-lane-{}.wav", std::process::id()));
    let tone: Vec<f32> = (0..24_000)
        .flat_map(|i| {
            let y = (std::f32::consts::TAU * 220.0 * i as f32 / 48_000.0).sin() * 0.5;
            [y, y]
        })
        .collect();
    wave_engine::sources::write_wav(&path, &tone, 48_000).unwrap();
    let (ids, _, errs) = e.import_audio(std::slice::from_ref(&path), None).unwrap();
    assert!(errs.is_empty());
    put_pulse(&e, |v| {
        v.samples.insert(lane as u32, ids[0]);
    });
    let played = e.render(0.0, 2.0, 0.5, 48_000).unwrap();
    assert!(rms(&played) > 1e-3, "the lane plays its recording");
    put_pulse(&e, |v| {
        v.params.insert(format!("l{}.s_level", lane + 1), 30.0);
    });
    let softer = e.render(0.0, 2.0, 0.5, 48_000).unwrap();
    assert!(rms(&softer) < rms(&played) * 0.6, "the lane's sample level turns it down");

    // a new kit keeps the user's recordings
    e.apply(&[Op::PulseKit { chan_id: CH, preset: Some(1), style: None, kit_seed: 0, groove_seed: 0 }], false, None).unwrap();
    assert_eq!(pulse_of(&e).samples.get(&(lane as u32)), Some(&ids[0]));
    // a lane may only name a project source
    let mut bad = e.project().channel(CH).unwrap().clone();
    if let ChannelSrc::Synth { synth } = &mut bad.src {
        synth.pulse.as_mut().unwrap().samples.insert(3, 777_777);
    }
    assert!(e.apply(&[Op::PutChannel { channel: bad, index: None }], false, None).is_err());
    // removing the source takes it off the lane
    e.apply(&[Op::RemoveSource { id: ids[0] }], false, None).unwrap();
    assert!(pulse_of(&e).samples.is_empty());
    let _ = std::fs::remove_file(path);
}

#[test]
fn perform_record_writes_the_pads_played_into_a_new_pattern() {
    let e = song();
    put_pulse(&e, |v| {
        let t = pstudio::table();
        v.params.insert(t[GLOBAL + g::MODE].id.to_string(), 2.0); // Perform
        v.params.insert(t[GLOBAL + g::PERF_REC].id.to_string(), 1.0);
    });
    assert!(e.pulse_take(CH).is_err(), "no audio running: nothing to take");

    let mut rt = e.create_rt(48000.0, 256);
    e.play(0.0);
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let audio = std::thread::spawn(move || {
        let (mut l, mut r) = (vec![0f32; 256], vec![0f32; 256]);
        while !s2.load(Ordering::Relaxed) {
            rt.process(&mut l, &mut r, None);
            std::thread::sleep(std::time::Duration::from_micros(500));
        }
    });
    e.midi_configure(Some(CH), true);
    std::thread::sleep(std::time::Duration::from_millis(200));
    for (pad, wait) in [(0u8, 120u64), (2, 120), (1, 120)] {
        e.midi_event(MidiMsg::NoteOn { ch: 0, key: 36 + pad, vel: 100 });
        std::thread::sleep(std::time::Duration::from_millis(30));
        e.midi_event(MidiMsg::NoteOff { ch: 0, key: 36 + pad });
        std::thread::sleep(std::time::Duration::from_millis(wait));
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    let id = e.pulse_take(CH).expect("the take is written").expect("three hits were recorded");
    let pat = e.project().patterns.iter().find(|p| p.id == id).cloned().expect("a new pattern");
    assert_eq!(pat.notes.len(), 3, "one note per pad hit");
    assert!(pat.notes.iter().all(|n| n.ch == CH));
    // each hit where it fell in the song (from the bar of the earliest), inside the pattern
    assert!(pat.notes.iter().all(|n| n.step >= 0.0 && f64::from(n.step) < pat.len * 4.0), "{:?}", pat.notes);
    let keys: std::collections::BTreeSet<u8> = pat.notes.iter().filter_map(|n| n.p).collect();
    assert_eq!(keys.len(), 3, "three pads, three lanes' keys");
    // the next take starts empty
    assert_eq!(e.pulse_take(CH).unwrap(), None);
    stop.store(true, Ordering::Relaxed);
    audio.join().unwrap();
}

#[test]
fn chop_scatter_places_the_vocal_slices_as_a_new_pattern_and_rerolls() {
    use wave_engine::dsp::suite::chop::params as cp;
    let e = song();
    // six sung syllables with gaps (Transient slicing finds each)
    let path = std::env::temp_dir().join(format!("stin-chop-scatter-{}.wav", std::process::id()));
    let mut data = vec![];
    for (i, m) in [57.0f32, 60.0, 64.0, 67.0, 62.0, 69.0].iter().enumerate() {
        let f = 440.0 * 2f32.powf((m - 69.0) / 12.0);
        let n = 9600 + 2400 * (i % 3);
        for k in 0..n {
            let g = (k.min(n - 1 - k) as f32 / 240.0).min(1.0) * (0.3 + 0.1 * i as f32);
            let y = (std::f32::consts::TAU * f * k as f32 / 48_000.0).sin() * g;
            data.extend([y, y]);
        }
        data.extend(std::iter::repeat_n(0.0, 2 * 4800));
    }
    wave_engine::sources::write_wav(&path, &data, 48_000).unwrap();
    let (ids, _, errs) = e.import_audio(std::slice::from_ref(&path), None).unwrap();
    assert!(errs.is_empty());
    let mut c = Channel::sampler(6000, "Vox", "#f2c14e", ids[0]);
    if let ChannelSrc::Sample { chop, .. } = &mut c.src {
        *chop = Some(ChopState {
            params: [(cp::params()[cp::MODE].id.to_string(), cp::MODE_VOCAL as f64), ("density".to_string(), 80.0)].into_iter().collect(),
            ..Default::default()
        });
    }
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    assert!(e.chop_scatter(CH, 4, 1).is_err(), "a Pulse channel has nothing to scatter");
    let id = e.chop_scatter(6000, 4, 1).unwrap().expect("hits land");
    let pat = e.project().patterns.iter().find(|p| p.id == id).cloned().unwrap();
    assert_eq!(pat.len, 16.0);
    assert!(pat.notes.len() >= 4, "{} hits", pat.notes.len());
    assert!(pat.notes.iter().all(|n| n.ch == 6000 && n.p.is_some_and(|k| k >= 36)), "each hit plays a slice");
    let again = e.chop_scatter(6000, 4, 2).unwrap().unwrap();
    let other = e.project().patterns.iter().find(|p| p.id == again).cloned().unwrap();
    let at = |p: &Pattern| p.notes.iter().map(|n| (n.step, n.p)).collect::<Vec<_>>();
    assert_ne!(at(&pat), at(&other), "a new seed re-rolls");
    let _ = std::fs::remove_file(path);
}

#[test]
fn extract_groove_takes_a_patterns_feel_as_the_user_template() {
    let e = song();
    assert!(e.pulse_extract_groove(CH, None, None).is_err(), "nothing picked: nothing to take");
    // a swung pattern: every off-beat 16th played a third of a 16th late and softer
    let notes: Vec<Note> = (0..16)
        .map(|i| {
            let mut n = Note::new(CH, i as f32 + if i % 2 == 1 { 0.33 } else { 0.0 }, 0.5, Some(36));
            n.v = if i % 2 == 1 { 0.5 } else { 1.0 };
            n
        })
        .collect();
    let pat = Pattern {
        id: 9100,
        name: "Swung".into(),
        color: "#f08a4b".into(),
        len: 4.0,
        min_len: 4.0,
        bar: 4.0,
        notes,
        swing: 0.0,
        channel_loops: Default::default(),
        channel_rates: Default::default(),
        channel_loop_modes: Default::default(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    e.apply(&[Op::PutPattern { pattern: pat }], false, None).unwrap();
    assert_eq!(e.pulse_extract_groove(CH, Some(9100), None).unwrap(), 16);
    let v = pulse_of(&e);
    let g = v.user_groove.as_ref().expect("the groove is kept");
    assert!((g[1] - 0.33).abs() < 1e-3 && g[0].abs() < 1e-3, "late off-beats, straight down-beats: {:?}", &g[..4]);
    assert!((g[33] - 0.5).abs() < 1e-3 && (g[32] - 1.0).abs() < 1e-3, "softer off-beats");
    let tpl = pstudio::values(&v, None)[GLOBAL + g::GROOVE];
    assert_eq!(tpl as usize, wave_engine::dsp::suite::pulse::groove::USER, "User plays it");
    // the sequencer playing the User groove sounds different from it straight
    put_pulse(&e, |v| {
        v.params.insert(pstudio::table()[GLOBAL + g::SEQ].id.to_string(), 1.0);
        v.params.insert(pstudio::table()[GLOBAL + g::GROOVE_AMT].id.to_string(), 100.0);
    });
    let grooved = e.render(0.0, 2.0, 0.5, 48_000).unwrap();
    put_pulse(&e, |v| v.user_groove = None);
    let straight = e.render(0.0, 2.0, 0.5, 48_000).unwrap();
    let d: f32 = grooved.iter().zip(&straight).map(|(a, b)| (a - b).abs()).sum();
    assert!(d > 1.0, "the User groove moves the hits ({d})");
    assert!(e.undo());
    assert!(pulse_of(&e).user_groove.is_some(), "undo brings it back");
}
