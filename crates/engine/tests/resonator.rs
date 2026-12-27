//! Resonator: end-to-end engine tests covering DSP physics, pitch accuracy (including high
//! octaves with the Karplus-Strong waveguide), decay ordering, pitch-normalized decay,
//! click-free Position changes while ringing, note-end & voice-steal smoothness, chord headroom,
//! determinism, NaN/denormal safety, ops/serde/undo/automation, and 16-voice CPU timing.

use std::sync::Arc;
use std::time::Instant;

use wave_engine::resonator::{self, Params, ResVoice, PRESETS};
use wave_engine::*;

const SR: u32 = 48_000;
const CH: Id = 4000;

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |a, &b| a.max(b.abs()))
}

fn project(notes: Vec<Note>, resonator: ResonatorState) -> Project {
    let mut p = Project::empty();
    // the windows below are measured at 120 BPM (a beat is 0.5 s); the empty project has another tempo
    p.bpm = 120.0;
    p.inserts[0].fx.clear();
    p.channels.push(Channel {
        name: "Resonator".into(),
        src: ChannelSrc::Resonator { resonator },
        root: 60,
        ..Channel::new(CH, "", "#4ea8c9", ChannelSrc::Resonator { resonator: Default::default() })
    });
    p.patterns = vec![Pattern {
        id: 1,
        name: "P".into(),
        color: "#4ea8c9".into(),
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
    p
}

fn render_stereo(p: Project, to_beat: f64) -> (Vec<f32>, Vec<f32>) {
    let e = Engine::new(p, Arc::new(NoPlugins));
    let interleaved = e.render(0.0, to_beat, 0.0, SR).unwrap();
    let mut l = Vec::with_capacity(interleaved.len() / 2);
    let mut r = Vec::with_capacity(interleaved.len() / 2);
    for pair in interleaved.as_chunks::<2>().0 {
        l.push(pair[0]);
        r.push(pair[1]);
    }
    (l, r)
}

fn note(step: f32, len: f32, key: u8, v: f32) -> Note {
    Note { v, ..Note::new(CH, step, len, Some(key)) }
}

/// Estimates fundamental frequency by scanning DFT magnitude around expected `f_expected`.
fn measure_peak_freq(x: &[f32], f_expected: f64, sr: f64) -> f64 {
    // Coarse-to-fine DFT search within ±15% of expected frequency (avoids octave/overtone ambiguity)
    let lo = f_expected * 0.85;
    let hi = f_expected * 1.15;
    let mut best_f = f_expected;
    let mut best_m = -1.0f64;
    let n = x.len();
    let probe = |f: f64| -> f64 {
        let w = std::f64::consts::TAU * f / sr;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &s) in x.iter().enumerate() {
            // Hann window to suppress spectral leakage
            let win = 0.5 * (1.0 - (std::f64::consts::TAU * i as f64 / n as f64).cos());
            let v = s as f64 * win;
            re += v * (w * i as f64).cos();
            im -= v * (w * i as f64).sin();
        }
        re * re + im * im
    };
    let steps = 120;
    for k in 0..=steps {
        let f = lo + (hi - lo) * (k as f64 / steps as f64);
        let m = probe(f);
        if m > best_m {
            best_m = m;
            best_f = f;
        }
    }
    // Fine refinement ±1% around best_f
    let flo = best_f * 0.99;
    let fhi = best_f * 1.01;
    for k in 0..=80 {
        let f = flo + (fhi - flo) * (k as f64 / 80.0);
        let m = probe(f);
        if m > best_m {
            best_m = m;
            best_f = f;
        }
    }
    best_f
}

/// Cascaded 3-stage highpass (18 dB/oct) so fundamental bleed does not mask upper-mode decay.
fn highpass(x: &[f32], hz: f64) -> Vec<f32> {
    let a = (-std::f64::consts::TAU * hz / SR as f64).exp();
    let mut buf = x.to_vec();
    for _ in 0..3 {
        let (mut pi, mut po) = (0.0f64, 0.0f64);
        for s in buf.iter_mut() {
            let v = *s as f64;
            let y = a * (po + v - pi);
            pi = v;
            po = y;
            *s = y as f32;
        }
    }
    buf
}

#[test]
fn pitch_accuracy_across_keyboard_including_high_octave_waveguide() {
    // Test both String (waveguide active at material = 0%) and Wood (modal at material = 25%)
    for (label, mat) in [("string_waveguide", 0.0f32), ("wood_modal", 25.0f32)] {
        for key in [36u8, 48, 60, 72, 84, 96] {
            let expected = 440.0 * 2.0_f64.powf((key as f64 - 69.0) / 12.0);
            let st = ResonatorState {
                exciter: 1, // Pluck
                material: mat,
                structure: 10.0,
                life: 0.0, // zero random detune for exact tuning test
                motion: 0.0,
                ensemble: 0.0,
                space: 0.0,
                decay: 2.5,
                ..Default::default()
            };
            let (l, _) = render_stereo(project(vec![note(0.0, 12.0, key, 0.9)], st), 4.0);
            // Analyze steady ring window after initial transient
            let win = &l[4000..20000];
            let got = measure_peak_freq(win, expected, SR as f64);
            let cents = 1200.0 * (got / expected).log2();
            assert!(cents.abs() < 8.0, "{label} MIDI {key}: expected {expected:.2} Hz, got {got:.2} Hz ({cents:+.1} cents)");
        }
    }
}

#[test]
fn higher_modes_decay_before_the_fundamental() {
    let st = ResonatorState {
        exciter: 0,
        hardness: 75.0,
        material: 50.0, // Glass bell
        brightness: 55.0,
        decay: 3.0,
        ensemble: 0.0,
        space: 0.0,
        ..Default::default()
    };
    let structure = st.structure;
    let mut p = project(vec![note(0.0, 32.0, 60, 0.9)], st);
    p.patterns[0].len = 12.0;
    p.patterns[0].min_len = 12.0;
    p.clips[0].len = 12.0;
    let (l, _) = render_stereo(p, 12.0);
    // Measure exact Hann-windowed DFT magnitude at fundamental (mode 0 = 261.63 Hz) vs
    // an upper Glass mode (mode 8: 4.07 * 261.63 = 1064.8 Hz) early vs 0.8 s later.
    let dft_amp = |slice: &[f32], freq_hz: f64| -> f64 {
        let n = slice.len() as f64;
        let w = std::f64::consts::TAU * freq_hz / SR as f64;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &s) in slice.iter().enumerate() {
            let win = 0.5 * (1.0 - (std::f64::consts::TAU * i as f64 / n).cos());
            let v = s as f64 * win;
            re += v * (w * i as f64).cos();
            im -= v * (w * i as f64).sin();
        }
        (re * re + im * im).sqrt() / n
    };
    let f0 = 261.6256;
    let (r_hi, _) = resonator::mode_ratio_weight(8, 0.5, structure / 100.0);
    let f_hi = f0 * r_hi as f64;
    let lo_early = dft_amp(&l[1_000..9_000], f0);
    let lo_mid = dft_amp(&l[38_000..46_000], f0);
    let hi_early = dft_amp(&l[1_000..9_000], f_hi);
    let hi_mid = dft_amp(&l[38_000..46_000], f_hi);
    let hi_ratio = hi_mid / hi_early.max(1e-12);
    let lo_ratio = lo_mid / lo_early.max(1e-12);
    assert!(lo_early > 1e-4 && hi_early > 1e-5, "modes must speak early: lo={lo_early:e}, hi={hi_early:e}");
    assert!(
        hi_ratio < lo_ratio * 0.25,
        "high mode ({f_hi:.1} Hz) must decay far faster than fundamental: hi_ratio={hi_ratio:.5} vs lo_ratio={lo_ratio:.5}"
    );
}

#[test]
fn decay_is_normalized_across_low_and_high_notes() {
    let st =
        ResonatorState { exciter: 0, material: 25.0, decay: 1.5, life: 0.0, motion: 0.0, ensemble: 0.0, space: 0.0, ..Default::default() };

    let decay_tail_ratio = |key: u8| {
        let mut p = project(vec![note(0.0, 24.0, key, 0.9)], st.clone());
        p.patterns[0].len = 8.0;
        p.patterns[0].min_len = 8.0;
        p.clips[0].len = 8.0;
        let (l, _) = render_stereo(p, 8.0);
        let early = rms(&l[1000..10_000]);
        let late = rms(&l[48_000..72_000]); // 1.0..1.5 s
        late / early.max(1e-9)
    };

    let bass = decay_tail_ratio(36); // C2
    let treb = decay_tail_ratio(72); // C5
                                     // Both should still be audible yet within a balanced ratio (bass doesn't ring 10x longer)
    assert!(bass > 0.005 && treb > 0.002, "bass={bass:.5}, treb={treb:.5}");
    let spread = (bass / treb.max(1e-9)).max(treb / bass.max(1e-9));
    assert!(spread < 6.0, "low vs high decay ratio too unbalanced: bass={bass:.5}, treb={treb:.5} (ratio {spread:.2})");
}

#[test]
fn moving_position_while_ringing_has_no_level_jump() {
    // Direct voice test: strike at t=0, let exciter finish, then slam Position 0 -> 100% mid-ring
    let sr = SR as f32;
    let mut v = ResVoice::new(sr);
    let mut p = Params {
        exciter: 0, // Strike
        hardness: 65.0 / 100.0,
        sustain: 0.0,
        material: 0.5, // Glass
        position: 0.0,
        decay: 3.0,
        life: 0.0,
        motion: 0.0,
        ..Default::default()
    };
    v.note_on(60, 0.9, &p, 42);

    // Let exciter complete and note ring steadily for 100 ms
    let mut prev = 0.0f32;
    let mut max_step_before = 0.0f32;
    for i in 0..4800 {
        let y = v.sample(&p, 1.0);
        if i > 2000 {
            max_step_before = max_step_before.max((y - prev).abs());
        }
        prev = y;
    }

    // Slam Position from 0.0 (center) to 1.0 (edge) instantly while ringing
    p.position = 1.0;
    let mut max_step_during = 0.0f32;
    for _ in 0..2400 {
        let y = v.sample(&p, 1.0);
        max_step_during = max_step_during.max((y - prev).abs());
        prev = y;
    }

    assert!(
        max_step_during <= max_step_before * 1.15 + 1e-4,
        "Position change while ringing jumped: before={max_step_before:.5}, during={max_step_during:.5}"
    );
}

#[test]
fn no_clicks_at_note_end_retrigger_or_voice_steal() {
    // 1. Bow note-off should release smoothly into natural decay with no discontinuity
    let st = ResonatorState {
        exciter: 2, // Bow
        material: 50.0,
        sustain: 30.0,
        decay: 2.0,
        ensemble: 0.0,
        space: 0.0,
        ..Default::default()
    };
    let (l, _) = render_stereo(project(vec![note(0.0, 4.0, 60, 0.9)], st.clone()), 4.0);
    // Note ends at step 4 = 1.0 beat = 0.5 s at 120 BPM = 24_000 samples
    let max_diff_at_end = l[23_500..24_500].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let sig_peak = peak(&l[10_000..23_500]);
    assert!(sig_peak > 0.02, "bow note must sound (peak={sig_peak})");
    assert!(max_diff_at_end < sig_peak * 0.35 + 0.01, "click at bow note end: diff={max_diff_at_end:.5} vs peak={sig_peak:.5}");

    // 2. Heavy polyphony: 48 distinct keys, all still ringing when the next starts, so more than
    //    32 voices overlap and the steal branch runs (a repeated key would only cut its own voice)
    let mut notes = Vec::new();
    for i in 0..48 {
        notes.push(note(i as f32 * 0.25, 16.0, 36 + i as u8, 0.75));
    }
    let st2 = ResonatorState { decay: 5.0, ..Default::default() };
    let (l2, r2) = render_stereo(project(notes, st2), 4.0);
    for &s in l2.iter().chain(&r2) {
        assert!(s.is_finite(), "non-finite sample during voice steal");
    }
    let max_diff_steal = l2.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(max_diff_steal < 0.85, "excessive transient/click during 48-voice steal: {max_diff_steal:.4}");
}

#[test]
fn six_note_chord_headroom_does_not_clip() {
    let chord = [48u8, 55, 60, 64, 67, 72];
    let notes: Vec<Note> = chord.iter().map(|&k| note(0.0, 8.0, k, 1.0)).collect();
    for p in PRESETS {
        let (l, r) = render_stereo(project(notes.clone(), p.to_state()), 2.0);
        let pk = peak(&l).max(peak(&r));
        assert!(pk > 0.005, "preset '{}' was silent on 6-note chord (peak={pk})", p.name);
        assert!(pk <= 1.0, "preset '{}' clipped on 6-note chord (peak={pk:.3})", p.name);
    }
}

#[test]
fn rendering_is_deterministic_and_free_of_nans_and_denormals() {
    for idx in [0, 1, 10, 18, 19] {
        let st = PRESETS[idx].to_state();
        let notes = vec![note(0.0, 4.0, 60, 0.85), note(2.0, 4.0, 64, 0.7), note(4.0, 4.0, 67, 0.9)];
        let (l1, r1) = render_stereo(project(notes.clone(), st.clone()), 4.0);
        let (l2, r2) = render_stereo(project(notes, st), 4.0);
        assert_eq!(l1, l2, "preset '{}' left channel non-deterministic", PRESETS[idx].name);
        assert_eq!(r1, r2, "preset '{}' right channel non-deterministic", PRESETS[idx].name);
        for &s in l1.iter().chain(&r1) {
            assert!(s.is_finite(), "NaN/Inf in preset '{}'", PRESETS[idx].name);
            assert!(s == 0.0 || s.abs() >= 1e-30, "subnormal sample {s:e} in preset '{}'", PRESETS[idx].name);
        }
    }
}

#[test]
fn velocity_dynamics_scales_level_and_brightness() {
    let st = ResonatorState { dynamics: 100.0, hardness: 40.0, brightness: 45.0, ensemble: 0.0, space: 0.0, ..Default::default() };
    let (soft, _) = render_stereo(project(vec![note(0.0, 4.0, 60, 0.2)], st.clone()), 2.0);
    let (hard, _) = render_stereo(project(vec![note(0.0, 4.0, 60, 1.0)], st), 2.0);
    let soft_hp = highpass(&soft, 1500.0);
    let hard_hp = highpass(&hard, 1500.0);
    let soft_rms = rms(&soft[200..24_000]);
    let hard_rms = rms(&hard[200..24_000]);
    let soft_hi = rms(&soft_hp[200..12_000]) / soft_rms.max(1e-9);
    let hard_hi = rms(&hard_hp[200..12_000]) / hard_rms.max(1e-9);
    assert!(hard_rms > soft_rms * 2.0, "hard={hard_rms:.4} vs soft={soft_rms:.4}");
    assert!(hard_hi > soft_hi * 1.15, "hard note must be brighter: hard_hi={hard_hi:.4} vs soft_hi={soft_hi:.4}");
}

#[test]
fn ops_serde_defaults_undo_and_automation_work_end_to_end() {
    // Bare {"kind":"resonator"} deserializes with all defaults so old/minimal JSON loads cleanly
    let bare: ChannelSrc = serde_json::from_str(r#"{"kind":"resonator"}"#).unwrap();
    let ChannelSrc::Resonator { resonator: r } = bare else { panic!("expected Resonator") };
    assert_eq!(r, ResonatorState::default());

    let mut p = Project::empty();
    let ch = Channel::new(CH, "Resonator", "#4ea8c9", ChannelSrc::Resonator { resonator: Default::default() });
    let d = ops::apply(&mut p, &Op::PutChannel { channel: ch.clone(), index: None }).unwrap();
    assert!(d.timeline);

    // Fast path: tweaking Resonator params sets d.params, NOT d.timeline
    let mut ch2 = ch.clone();
    if let ChannelSrc::Resonator { resonator } = &mut ch2.src {
        resonator.material = 75.0;
        resonator.decay = 4.5;
    }
    let d2 = ops::apply(&mut p, &Op::PutChannel { channel: ch2, index: None }).unwrap();
    assert!(d2.params && !d2.timeline, "Resonator parameter tweak must take fast path");

    // Out-of-range values rejected
    let mut bad = ch.clone();
    if let ChannelSrc::Resonator { resonator } = &mut bad.src {
        resonator.decay = 99.0;
    }
    assert!(ops::apply(&mut p, &Op::PutChannel { channel: bad, index: None }).is_err());

    // Automation target resolves and renders smoothly
    let mut p2 = project(vec![note(0.0, 12.0, 60, 0.9)], PRESETS[10].to_state());
    p2.automations.push(Automation {
        id: 700,
        name: "Material sweep".into(),
        color: "#38bdf8".into(),
        target: AutoTarget::Resonator { chan_id: CH, param: "material".into() },
        points: vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(4.0, 1.0)],
    });
    p2.clips.push(Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 701,
        track: 0,
        start: 0.0,
        len: 4.0,
        offset: 0.0,
        kind: ClipKind::Auto,
        source: 700,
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
    });
    let (l, _) = render_stereo(p2, 4.0);
    assert!(peak(&l) > 0.01);
}

#[test]
fn cpu_bench_16_voices_1_second() {
    let sr = SR as f32;
    let params = resonator::PRESETS[10].to_params(); // Bowed Glass Pad (full 24 modes + 3 beat + continuous exciter)
    let mut voices: Vec<ResVoice> = (0..16).map(|_| ResVoice::new(sr)).collect();
    for (i, v) in voices.iter_mut().enumerate() {
        v.note_on(48 + (i as u8 * 2), 0.85, &params, 100 + i as u32);
    }
    let mut fx = resonator::ChannelFx::new(sr, 512);
    let total_samples = SR as usize;
    let block = 512usize;
    let t0 = Instant::now();
    let mut sink = 0.0f32;
    let mut done = 0;
    while done < total_samples {
        let n = block.min(total_samples - done);
        fx.buf_l[..n].fill(0.0);
        fx.buf_r[..n].fill(0.0);
        fx.dirty = true;
        for v in &mut voices {
            for i in 0..n {
                let y = v.sample(&params, 1.0) * resonator::HEADROOM;
                fx.buf_l[i] += y;
                fx.buf_r[i] += y;
            }
        }
        fx.process(n, &params, 120.0);
        sink += fx.buf_l[n - 1] + fx.buf_r[n - 1];
        done += n;
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!("Resonator CPU bench: 16 voices + Ensemble + Space x 1.0 s @ 48 kHz = {elapsed_ms:.2} ms (sink={sink:.4})");
    assert!(sink.is_finite());
}

#[test]
fn shared_resonator_keeps_each_playlist_track_audible_on_its_own() {
    let st = ResonatorState { space: 80.0, ensemble: 70.0, ..Default::default() };
    let mut p = project(vec![note(0.0, 8.0, 60, 0.9)], st);
    p.channels.retain(|c| c.id == CH);
    p.channels[0].insert = None;

    let mut second = p.patterns[0].clone();
    second.id = 2;
    second.notes = vec![note(0.0, 8.0, 67, 0.9)];
    p.patterns.push(second);

    let mut clip = p.clips[0].clone();
    clip.id = 2;
    clip.track = 1;
    clip.source = 2;
    p.clips.push(clip);

    for audible in 0..2 {
        let mut song = p.clone();
        song.tracks[1 - audible].muted = true;
        let (l, r) = render_stereo(song, 2.0);
        assert!(rms(&l).max(rms(&r)) > 0.001, "track {audible} lost its Resonator notes");
    }
}

#[test]
fn a_resonator_past_the_thirty_second_channel_still_has_space() {
    let st = ResonatorState { space: 100.0, ensemble: 0.0, ..Default::default() };
    let mut song = project(vec![note(0.0, 1.0, 60, 0.9)], st);
    song.channels.retain(|c| c.id == CH);
    let source = song.channels[0].src.clone();
    for i in 0..32 {
        song.channels.insert(i, Channel::new(CH + 1 + i as Id, "Unused", "#4ea8c9", source.clone()));
    }

    let (wet, _) = render_stereo(song.clone(), 3.0);
    let ChannelSrc::Resonator { resonator } = &mut song.channels[32].src else { unreachable!() };
    resonator.space = 0.0;
    let (dry, _) = render_stereo(song, 3.0);
    let difference: Vec<_> = wet.iter().zip(&dry).map(|(wet, dry)| wet - dry).collect();
    assert!(rms(&difference) > 0.0001, "the additional channel lost its Space effect");
}

#[test]
fn long_modal_decay_keeps_its_duration_at_double_sample_rate() {
    let p = Params { material: 0.75, decay: 10.0, life: 0.0, motion: 0.0, ..Params::default() };
    let measure = |sr: usize| {
        let mut voice = ResVoice::new(sr as f32);
        voice.note_on(60, 0.8, &p, 42);
        let y: Vec<_> = (0..5 * sr).map(|_| voice.sample(&p, 1.0)).collect();
        20.0 * (rms(&y[4 * sr..4 * sr + sr / 4]) / rms(&y[sr..sr + sr / 4])).log10()
    };
    let low = measure(48_000);
    let high = measure(96_000);
    assert!((-30.0..-12.0).contains(&low), "48 kHz decay over 3 s was {low:.2} dB");
    assert!((low - high).abs() < 1.5, "48 kHz: {low:.2} dB, 96 kHz: {high:.2} dB");
}

fn auto_clip(id: Id, source: Id, len: f64) -> Clip {
    Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id,
        track: 0,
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

/// An Exciter switch automated onto the very beat a note starts: the note plays the new exciter
/// (the block's automation is applied after its notes are scheduled, so the note must read its
/// own beat's value), the same as a note on a channel set to it from the start.
#[test]
fn a_note_on_an_exciter_switch_plays_the_new_exciter() {
    let st = ResonatorState { exciter: 0, life: 0.0, motion: 0.0, ensemble: 0.0, space: 0.0, ..Default::default() };
    // beat 1.0 (step 4): 24_000 samples at 120 BPM, inside a render block
    let notes = vec![note(4.0, 4.0, 60, 0.9)];
    let mut switched = project(notes.clone(), st.clone());
    switched.automations.push(Automation {
        id: 800,
        name: "Exciter".into(),
        color: "#38bdf8".into(),
        target: AutoTarget::Resonator { chan_id: CH, param: "exciter".into() },
        // Strike until beat 1, Pluck from it on
        points: vec![AutoPoint::at(0.0, 0.0), AutoPoint::at(0.999, 0.0), AutoPoint::at(1.0, 1.0 / 3.0), AutoPoint::at(4.0, 1.0 / 3.0)],
    });
    switched.clips.push(auto_clip(801, 800, 4.0));
    let pluck = project(notes.clone(), ResonatorState { exciter: 1, ..st.clone() });
    let strike = project(notes, st);

    let (a, _) = render_stereo(switched, 2.0);
    let (b, _) = render_stereo(pluck, 2.0);
    let (c, _) = render_stereo(strike, 2.0);
    let w = 24_000..40_000;
    let diff = |x: &[f32], y: &[f32]| rms(&x[w.clone()].iter().zip(&y[w.clone()]).map(|(p, q)| p - q).collect::<Vec<_>>());
    assert!(rms(&b[w.clone()]) > 1e-3, "the note sounds");
    assert!(diff(&b, &c) > 1e-3, "Pluck and Strike must differ for this test to mean anything");
    assert!(diff(&a, &b) < diff(&b, &c) * 0.05, "the note kept the old exciter: {} vs {}", diff(&a, &b), diff(&b, &c));
}

/// A note panned hard left on a channel panned hard right is centred (`Note::pan` adds to the
/// channel's pan), also through the Resonator's shared Ensemble + Space.
#[test]
fn note_pan_adds_to_the_channel_pan() {
    let st = ResonatorState { life: 0.0, motion: 0.0, ensemble: 0.0, space: 0.0, ..Default::default() };
    let mut opposed = project(vec![Note { pan: -1.0, ..note(0.0, 4.0, 60, 0.9) }], st.clone());
    opposed.channels.iter_mut().find(|c| c.id == CH).unwrap().pan = 1.0;
    let centred = project(vec![note(0.0, 4.0, 60, 0.9)], st);
    let (l, r) = render_stereo(opposed, 2.0);
    let (cl, cr) = render_stereo(centred, 2.0);
    assert!(rms(&l) > rms(&cl) * 0.9 && rms(&r) > rms(&cr) * 0.9, "the note went silent or one-sided: L {} R {}", rms(&l), rms(&r));
    assert!((rms(&l) - rms(&r)).abs() < rms(&l) * 0.05, "not centred: L {} R {}", rms(&l), rms(&r));
}

/// A stored project with a Resonator out of range opens with the values brought into range, so the
/// next edit (which sends every setting) is accepted; values in range are left exactly as stored.
#[test]
fn migrate_brings_stored_resonator_settings_into_range() {
    let stored = ResonatorState { decay: 99.0, brightness: f32::NAN, space: -5.0, exciter: 9, hardness: 37.5, ..Default::default() };
    let mut p = project(vec![], stored);
    p.migrate();
    let ch = p.channels.iter().find(|c| c.id == CH).unwrap();
    let ChannelSrc::Resonator { resonator: r } = &ch.src else { panic!("expected Resonator") };
    assert_eq!(r.decay, resonator::DECAY_S.1);
    assert_eq!(r.brightness, resonator::BRIGHTNESS.2);
    assert_eq!(r.space, 0.0);
    assert_eq!(r.exciter, 3);
    assert_eq!(r.hardness, 37.5);
    // the edit the panel sends next is valid now
    assert!(resonator::check(
        r.exciter,
        r.hardness,
        r.grit,
        r.sustain,
        r.material,
        r.structure,
        r.position,
        r.brightness,
        r.decay,
        r.dynamics,
        r.motion,
        r.motion_target,
        r.life,
        r.ensemble,
        r.space,
    )
    .is_ok());
}
