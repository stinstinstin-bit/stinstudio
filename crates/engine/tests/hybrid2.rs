//! Hybrid 2.0: the sample layer's own path (filter, envelope, pan), granular playback, the
//! sculpt knobs (balance, tone, space, envelope), textures and the user's own recording as
//! layer sources. The recordings are synthetic tones, as in `hybrid.rs`.

use std::sync::Arc;

use wave_engine::keys::{KeysBank, DEFAULT_INSTRUMENT};
use wave_engine::sources::Audio;
use wave_engine::*;

const SR: u32 = 48000;
const CH: Id = 2000;

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

/// Dominant frequency of `x` by zero crossings.
fn freq(x: &[f32]) -> f64 {
    let n = x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    n as f64 * SR as f64 / x.len() as f64
}

fn tone(hz: f64, amp: f32, secs: f64) -> Audio {
    let n = (SR as f64 * secs) as usize;
    let mut d = Vec::with_capacity(n * 2);
    for i in 0..n {
        let v = (i as f64 * hz * std::f64::consts::TAU / SR as f64).sin() as f32 * amp;
        d.extend([v, v]);
    }
    Audio::from_stereo(d, SR, 2)
}

/// One recording of `hz` across the keyboard, its own pitch at C4.
fn bank(hz: f64) -> Arc<KeysBank> {
    Arc::new(KeysBank::single(&tone(hz, 0.5, 4.0), false))
}

fn state(params: &[(&str, f64)]) -> HybridState {
    let mut h = HybridState::default();
    h.synth.params = params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    h
}

fn project(notes: Vec<Note>, h: HybridState) -> Project {
    let mut p = Project::empty();
    p.inserts[0].fx.clear();
    p.channels.push(Channel { name: "Hybrid".into(), root: 60, ..Channel::new(CH, "", "#5fb8a8", ChannelSrc::Hybrid { hybrid: h }) });
    p.patterns = vec![Pattern {
        id: 1,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 8.0,
        min_len: 8.0,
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
        len: 8.0,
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
    p
}

/// A held C4 (1 s), velocity 0.9.
fn held() -> Vec<Note> {
    vec![Note { v: 0.9, ..Note::new(CH, 0.0, 8.0, Some(60)) }]
}

/// Left channel of the first 4 s (two bars at 120 bpm).
fn render_with(p: Project, b: Option<Arc<KeysBank>>) -> Vec<f32> {
    let e = Engine::new(p, Arc::new(NoPlugins));
    if let Some(b) = b {
        e.set_keys_bank(DEFAULT_INSTRUMENT, Some(b));
    }
    e.render(0.0, 8.0, 0.0, SR).unwrap().as_chunks::<2>().0.iter().map(|f| f[0]).collect()
}

fn render(params: &[(&str, f64)], hz: f64) -> Vec<f32> {
    render_with(project(held(), state(params)), Some(bank(hz)))
}

const MS: usize = SR as usize / 1000;

#[test]
fn the_own_path_skips_the_synth_filter() {
    // a 2 kHz recording under a 150 Hz synth low pass: muffled through the synth's filter,
    // untouched on its own path
    let through = render(&[("flt_cutoff", 150.0)], 2000.0);
    let own = render(&[("flt_cutoff", 150.0), ("smp_route", 1.0)], 2000.0);
    let (a, b) = (rms(&through[100 * MS..800 * MS]), rms(&own[100 * MS..800 * MS]));
    assert!(db(b) - db(a) > 20.0, "own path {:.1} dB vs through the filter {:.1} dB", db(b), db(a));
    assert!((freq(&own[100 * MS..800 * MS]) - 2000.0).abs() < 20.0);
}

#[test]
fn the_layer_filter_and_envelope_shape_the_own_path() {
    let open = render(&[("smp_route", 1.0)], 2000.0);
    let lp = render(&[("smp_route", 1.0), ("lf_type", 1.0), ("lf_cutoff", 200.0)], 2000.0);
    let (a, b) = (rms(&open[100 * MS..800 * MS]), rms(&lp[100 * MS..800 * MS]));
    assert!(db(a) - db(b) > 15.0, "layer low pass at 200 Hz: {:.1} dB down", db(a) - db(b));
    // a slow layer attack: quiet at the start, full later; the synth's envelope does not matter
    let slow = render(&[("smp_route", 1.0), ("la_a", 600.0), ("amp_a", 0.5)], 2000.0);
    assert!(db(rms(&slow[10 * MS..60 * MS])) < db(rms(&slow[700 * MS..900 * MS])) - 15.0);
}

#[test]
fn the_layer_rings_on_after_the_synth_envelope() {
    // the synth's release is short, the layer's long: the voice lives until the layer ends
    let p = [("smp_route", 1.0), ("amp_r", 20.0), ("la_r", 1500.0)];
    let x = render(&p, 1000.0);
    // the note ends just before 1 s; 300 ms later the layer is still releasing
    let tail = rms(&x[1200 * MS..1300 * MS]);
    assert!(tail > 0.005, "layer release cut short ({tail})");
    // through the synth's filter (Hybrid 1's routing) the synth's release ends it
    let old = render(&[("amp_r", 20.0), ("la_r", 1500.0)], 1000.0);
    assert!(rms(&old[1200 * MS..1300 * MS]) < 1e-4);
}

#[test]
fn crystal_bells_has_a_struck_attack_and_a_separate_grain_tail() {
    let solo = |balance: f64| {
        let mut h = poly::hybrid::preset_state("Crystal Bells").unwrap();
        h.synth.params.insert("hy_balance".into(), balance);
        h.synth.params.insert("hy_space".into(), 0.0);
        let e = Engine::new(project(held(), h), Arc::new(NoPlugins));
        e.load_layer_banks().unwrap();
        e.render(0.0, 2.0, 0.0, SR).unwrap().as_chunks::<2>().0.iter().map(|f| f[0]).collect::<Vec<_>>()
    };
    let attack = solo(-100.0);
    let grains = solo(100.0);
    assert!(db(rms(&attack[..100 * MS])) > -55.0);
    assert!(db(rms(&grains[150 * MS..350 * MS])) > -60.0);
    assert!(rms(&attack[500 * MS..700 * MS]) < 0.01 * rms(&attack[..100 * MS]));
}

#[test]
fn balance_moves_between_the_synth_and_the_layer() {
    // osc 1 sine at 0 st (C4), the recording at 2 kHz
    let both = [("o1_wave", 0.0), ("o1_level", 80.0), ("smp_route", 1.0)];
    let with = |b: f64| {
        let mut v = both.to_vec();
        v.push(("hy_balance", b));
        render(&v, 2000.0)
    };
    let syn_only = with(-100.0);
    assert!((freq(&syn_only[100 * MS..800 * MS]) - 261.6).abs() < 4.0, "only the oscillator at −100 %");
    let layer_only = with(100.0);
    assert!((freq(&layer_only[100 * MS..800 * MS]) - 2000.0).abs() < 20.0, "only the recording at +100 %");
    // the centre plays both in full: louder than either alone
    let mid = rms(&with(0.0)[100 * MS..800 * MS]);
    assert!(mid > rms(&syn_only[100 * MS..800 * MS]) && mid > rms(&layer_only[100 * MS..800 * MS]));
}

#[test]
fn granular_plays_the_recording_at_the_note_and_holds_its_level() {
    let base = [("smp_route", 1.0), ("smp_play", 1.0), ("gr_spray", 0.0), ("gr_jitter", 0.0), ("gr_spread", 0.0)];
    let x = render(&base, 440.0);
    let body = &x[200 * MS..900 * MS];
    assert!((freq(body) - 440.0).abs() < 8.0, "grains at the recording's pitch on C4: {:.1}", freq(body));
    // a key an octave up plays the grains an octave up
    let up = render_with(project(vec![Note { v: 0.9, ..Note::new(CH, 0.0, 8.0, Some(72)) }], state(&base)), Some(bank(440.0)));
    assert!((freq(&up[200 * MS..900 * MS]) - 880.0).abs() < 16.0);
    // the cloud keeps the level of the plain recording (window energy normalization)
    let plain = render(&[("smp_route", 1.0)], 440.0);
    let d = db(rms(body)) - db(rms(&plain[200 * MS..900 * MS]));
    assert!(d.abs() < 4.0, "granular vs sample level: {d:.1} dB");
    // and is steady from 50 ms window to window (no pumping at the grain rate)
    let w: Vec<f64> = (0..12).map(|k| db(rms(&x[(250 + k * 50) * MS..(300 + k * 50) * MS]))).collect();
    let spread = w.iter().cloned().fold(f64::MIN, f64::max) - w.iter().cloned().fold(f64::MAX, f64::min);
    assert!(spread < 3.0, "level wanders {spread:.1} dB across the cloud");
}

#[test]
fn density_and_size_keep_the_level_close() {
    let at = |dens: f64, size: f64| {
        let x = render(
            &[("smp_route", 1.0), ("smp_play", 1.0), ("gr_density", dens), ("gr_size", size), ("gr_freeze", 1.0), ("gr_spray", 20.0)],
            440.0,
        );
        db(rms(&x[300 * MS..900 * MS]))
    };
    let (sparse, dense) = (at(8.0, 60.0), at(60.0, 200.0));
    assert!((dense - sparse).abs() < 6.0, "sparse {sparse:.1} dB, dense {dense:.1} dB");
}

#[test]
fn granular_output_has_no_steps() {
    // pitch scatter, reverse grains and a punchy window: still no jump between samples bigger
    // than the source's own steepest step plus a margin (a click would be one)
    let x = render(
        &[("smp_route", 1.0), ("smp_play", 1.0), ("gr_pitch", 12.0), ("gr_steps", 1.0), ("gr_reverse", 50.0), ("gr_shape", 100.0)],
        440.0,
    );
    let step = x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!(peak > 0.02, "silent");
    // a 1.76 kHz sine (two octaves up) steps at most 2π·1760/48000 of its amplitude per sample
    assert!(step < peak * 0.35, "largest step {step} vs peak {peak}");
    assert!(x.iter().all(|v| v.is_finite()));
}

#[test]
fn tone_tilts_and_space_scales_the_sends() {
    let mk = |t: f64, hz: f64| db(rms(&render(&[("smp_route", 1.0), ("hy_tone", t)], hz)[200 * MS..800 * MS]));
    assert!(mk(100.0, 6000.0) - mk(0.0, 6000.0) > 3.5, "bright end lifts the highs");
    assert!(mk(100.0, 100.0) - mk(0.0, 100.0) < -3.5, "bright end lowers the lows");
    assert!(mk(-100.0, 6000.0) - mk(0.0, 6000.0) < -3.5, "dark end lowers the highs");
    // a reverb tail is there at Space 100 % and gone at 0 %
    let tail = |space: f64| {
        let x = render(&[("smp_route", 1.0), ("fx_reverb", 60.0), ("fx_rsize", 3.0), ("la_r", 5.0), ("hy_space", space)], 1000.0);
        rms(&x[1600 * MS..2400 * MS])
    };
    assert!(tail(100.0) > 1e-3);
    assert!(tail(0.0) < 1e-5, "no reverb at Space 0: {}", tail(0.0));
}

#[test]
fn the_envelope_knob_stretches_releases() {
    let tail = |e: f64| {
        let x = render(&[("smp_route", 1.0), ("la_r", 300.0), ("hy_env", e)], 1000.0);
        rms(&x[1000 * MS..1100 * MS])
    };
    assert!(tail(100.0) > tail(0.0) * 3.0, "slower releases at +100 %");
    assert!(tail(-100.0) < tail(0.0) * 0.5, "tighter releases at −100 %");
}

#[test]
fn a_synth_channel_ignores_the_hybrid_sculpt_knobs_and_sounds_as_before() {
    // a synth patch on a Hybrid with the layer down renders the same as on a synth channel,
    // also with the Hybrid's sculpt knobs at their defaults (they leave the sound alone)
    let params = [("o1_level", 80.0), ("smp_level", 0.0), ("fx_reverb", 30.0)];
    let h = render(&params, 440.0);
    let mut p = project(held(), state(&[]));
    p.channels.iter_mut().find(|c| c.id == CH).unwrap().src = ChannelSrc::Synth {
        synth: SynthState {
            preset: None,
            vertex: None,
            pulse: None,
            grove: None,
            params: [("o1_level".to_string(), 80.0), ("fx_reverb".to_string(), 30.0)].into(),
        },
    };
    let s = render_with(p, None);
    let diff = h.iter().zip(s.iter()).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    assert!(diff < 1e-5, "differs by {diff}");
}

#[test]
fn ops_take_textures_samples_and_macro_names() {
    let mut p = project(held(), HybridState::default());
    let ok = |p: &mut Project, h: HybridState| {
        let mut c = p.channels.iter().find(|c| c.id == CH).unwrap().clone();
        c.src = ChannelSrc::Hybrid { hybrid: h };
        wave_engine::ops::apply(p, &Op::PutChannel { channel: c, index: None })
    };
    let mut h = HybridState { instrument: "tex:choir-oo".into(), ..Default::default() };
    assert!(ok(&mut p, h.clone()).is_ok());
    h.instrument = "tex:no-such".into();
    assert!(ok(&mut p, h.clone()).is_err());
    h.instrument = "tex:glass-rim".into();
    h.macros = vec!["Tone".into(), "Air".into(), "Motion".into(), "Space".into()];
    assert!(ok(&mut p, h.clone()).is_ok());
    h.macros.push("Fifth".into());
    assert!(ok(&mut p, h.clone()).is_err(), "at most four macro names");
    h.macros.pop();
    h.sample = Some(77);
    assert!(ok(&mut p, h.clone()).is_err(), "the sample must be a source of the project");
    // granular and sculpt parameters belong to a Hybrid, not to a synth
    let mut c = p.channels.iter().find(|c| c.id == CH).unwrap().clone();
    c.src = ChannelSrc::Synth {
        synth: SynthState { preset: None, vertex: None, pulse: None, grove: None, params: [("gr_size".to_string(), 50.0)].into() },
    };
    assert!(wave_engine::ops::apply(&mut p, &Op::PutChannel { channel: c, index: None }).is_err());
}

#[test]
fn a_texture_layer_is_built_by_the_engine() {
    let h = HybridState { instrument: "tex:glass-rim".into(), ..state(&[("smp_route", 1.0)]) };
    let e = Engine::new(project(held(), h), Arc::new(NoPlugins));
    assert_eq!(e.keys_instruments(), ["tex:glass-rim"]);
    assert!(!e.has_keys_bank("tex:glass-rim"));
    e.load_layer_banks().unwrap();
    assert!(e.has_keys_bank("tex:glass-rim"));
    let x: Vec<f32> = e.render(0.0, 8.0, 0.0, SR).unwrap().as_chunks::<2>().0.iter().map(|f| f[0]).collect();
    assert!(rms(&x[100 * MS..900 * MS]) > 0.01, "the texture sounds");
    // a pitched texture near C4 (its partials pull the zero-crossing count up)
    let f = freq(&x[200 * MS..900 * MS]);
    assert!(f > 200.0 && f < 1400.0, "a pitched texture near C4 (partials allowed): {f:.0} Hz");
}

#[test]
fn the_users_own_recording_plays_and_goes_when_its_source_goes() {
    let dir = std::env::temp_dir().join(format!("synkopa-hybrid2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tone = |name: &str, hz: f64| {
        let wav = dir.join(name);
        let spec = hound::WavSpec { channels: 1, sample_rate: SR, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(&wav, spec).unwrap();
        for i in 0..SR {
            let v = (i as f64 * hz * std::f64::consts::TAU / SR as f64).sin() * 0.4;
            w.write_sample((v * 32767.0) as i16).unwrap();
        }
        w.finalize().unwrap();
        wav
    };
    let wav = tone("mine.wav", 660.0);
    let e = Engine::new(project(held(), state(&[("smp_route", 1.0)])), Arc::new(NoPlugins));
    let imported = e.import_audio(std::slice::from_ref(&wav), None).unwrap();
    let src = imported.0[0];
    let mut c = e.project().channels.iter().find(|c| c.id == CH).unwrap().clone();
    let ChannelSrc::Hybrid { hybrid } = &mut c.src else { panic!("a Hybrid") };
    hybrid.sample = Some(src);
    e.apply(&[Op::PutChannel { channel: c, index: None }], false, None).unwrap();
    assert_eq!(e.keys_instruments(), [format!("smp:{src}")]);
    e.load_layer_banks().unwrap();
    let x: Vec<f32> = e.render(0.0, 8.0, 0.0, SR).unwrap().as_chunks::<2>().0.iter().map(|f| f[0]).collect();
    assert!((freq(&x[100 * MS..900 * MS]) - 660.0).abs() < 10.0, "the user's recording at its own pitch on C4");
    // relinked to other audio: the layer is rebuilt from it, not left on the old recording
    let other = tone("other.wav", 440.0);
    e.relink_sources(&[wave_engine::Relink { source_id: src, path: other.to_string_lossy().into() }]).unwrap();
    assert!(!e.has_keys_bank(&format!("smp:{src}")), "the app must see a missing bank to schedule the reload");
    e.load_layer_banks().unwrap();
    let x: Vec<f32> = e.render(0.0, 8.0, 0.0, SR).unwrap().as_chunks::<2>().0.iter().map(|f| f[0]).collect();
    assert!((freq(&x[100 * MS..900 * MS]) - 440.0).abs() < 10.0, "the relinked recording plays");
    e.apply(&[Op::RemoveSource { id: src }], false, None).unwrap();
    let after = e.project();
    let ChannelSrc::Hybrid { hybrid } = &after.channels.iter().find(|c| c.id == CH).unwrap().src else { panic!("the Hybrid stays") };
    assert_eq!(hybrid.sample, None, "the layer goes back to its instrument");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_synth_matrix_cannot_target_the_layer() {
    let mut p = project(held(), HybridState::default());
    let mut c = p.channels.iter().find(|c| c.id == CH).unwrap().clone();
    c.src = ChannelSrc::Synth {
        synth: SynthState { preset: None, vertex: None, pulse: None, grove: None, params: [("m1_dst".to_string(), 17.0)].into() },
    };
    assert!(wave_engine::ops::apply(&mut p, &Op::PutChannel { channel: c.clone(), index: None }).is_err());
    c.src = ChannelSrc::Hybrid { hybrid: state(&[("m1_dst", 17.0)]) };
    assert!(wave_engine::ops::apply(&mut p, &Op::PutChannel { channel: c, index: None }).is_ok());
}

#[test]
fn reversed_grains_read_the_same_stretch_backwards() {
    // a struck recording that dies away: grains frozen at its start, played backwards, swell into
    // the strike rather than reading the silent end of the recording
    let n = SR as usize * 4;
    let mut d = Vec::with_capacity(n * 2);
    for i in 0..n {
        let t = i as f64 / SR as f64;
        let v = ((t * 440.0 * std::f64::consts::TAU).sin() * 0.5 * (-t * 4.0).exp()) as f32;
        d.extend([v, v]);
    }
    let b = Arc::new(KeysBank::single(&Audio::from_stereo(d, SR, 2), false));
    let at = |rev: f64| {
        let p = [
            ("smp_route", 1.0),
            ("smp_play", 1.0),
            ("gr_pos", 0.0),
            ("gr_freeze", 1.0),
            ("gr_size", 300.0),
            ("gr_spray", 3.0),
            ("gr_reverse", rev),
        ];
        let x = render_with(project(held(), state(&p)), Some(b.clone()));
        db(rms(&x[200 * MS..900 * MS]))
    };
    let (fwd, back) = (at(0.0), at(100.0));
    assert!(fwd > -40.0, "forward grains sound ({fwd:.1} dB)");
    assert!((fwd - back).abs() < 6.0, "forward {fwd:.1} dB, reversed {back:.1} dB");
}

#[test]
fn moving_position_moves_the_grains_of_a_held_note() {
    // a recording of 440 Hz then 880 Hz; the frozen playhead starts in the first half and
    // Position's automation moves it to the second half halfway through the (1 s) note
    let (a, b) = (tone(440.0, 0.5, 2.0), tone(880.0, 0.5, 2.0));
    let rec = Audio::from_stereo([a.content(), b.content()].concat(), SR, 2);
    let mut p = project(
        held(),
        state(&[
            ("smp_route", 1.0),
            ("smp_play", 1.0),
            ("gr_freeze", 1.0),
            ("gr_pos", 10.0),
            ("gr_spray", 0.0),
            ("gr_jitter", 0.0),
            ("gr_spread", 0.0),
        ]),
    );
    p.automations.push(Automation {
        id: 700,
        name: "Position".into(),
        color: "#38bdf8".into(),
        target: AutoTarget::Synth { chan_id: CH, param: "gr_pos".into() },
        points: vec![AutoPoint::at(0.0, 0.1), AutoPoint::at(0.99, 0.1), AutoPoint::at(1.0, 0.8), AutoPoint::at(8.0, 0.8)],
    });
    p.clips.push(Clip { id: 701, track: 1, kind: ClipKind::Auto, source: 700, ..p.clips[0].clone() });
    let x = render_with(p, Some(Arc::new(KeysBank::single(&rec, false))));
    let (early, late) = (freq(&x[100 * MS..450 * MS]), freq(&x[650 * MS..950 * MS]));
    assert!((early - 440.0).abs() < 25.0, "before the move: {early:.0} Hz");
    assert!((late - 880.0).abs() < 40.0, "after the move: {late:.0} Hz");
}
