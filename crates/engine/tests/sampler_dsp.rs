//! The sampler's sound-shaping settings: loop, polarity, stereo swap, filter, modulation
//! envelopes, tempo-synced LFOs and fit to tempo — measured on deterministic test signals.

use std::path::PathBuf;
use std::sync::Arc;

use wave_engine::*;

const SR: u32 = 48000;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("wave-smpdsp-{}-{}", std::process::id(), name));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Writes a WAV of `frames` frames whose frame `i` is `f(i)` (left, right); mono when the two
/// channels are always equal is not detected here: `channels` says what the file holds.
fn wav(name: &str, channels: u16, frames: usize, f: impl Fn(usize) -> (f32, f32)) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let path = tmp(name).join(format!("sig-{}.wav", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let spec = hound::WavSpec { channels, sample_rate: SR, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..frames {
        let (l, r) = f(i);
        w.write_sample(l).unwrap();
        if channels == 2 {
            w.write_sample(r).unwrap();
        }
    }
    w.finalize().unwrap();
    path
}

fn sine(hz: f64, amp: f32) -> impl Fn(usize) -> (f32, f32) {
    move |i| {
        let x = amp * (std::f64::consts::TAU * hz * i as f64 / SR as f64).sin() as f32;
        (x, x)
    }
}

/// An engine at `bpm` whose only channel plays `file` with `set` applied; `notes` are
/// (step, length in steps, key) in an eight-bar pattern on track 0. No master limiter.
fn engine_with(file: PathBuf, bpm: f64, set: impl Fn(&mut SamplerState), notes: &[Note]) -> (Arc<Engine>, Id) {
    let mut p = Project::empty();
    p.bpm = bpm;
    p.inserts[0].fx.clear();
    let e = Engine::new(p, Arc::new(NoPlugins));
    let (srcs, ..) = e.import_audio(&[file], None).unwrap();
    let mut q = e.project();
    let ch = q.alloc_id();
    let mut sampler = SamplerState::default();
    set(&mut sampler);
    let channel = Channel::new(ch, "Test", "#e0a3da", ChannelSrc::Sample { source: srcs[0], sampler, slices: vec![], chop: None });
    let pattern = Pattern {
        id: 1,
        name: "P".into(),
        color: "#e0a3da".into(),
        len: 32.0,
        min_len: 32.0,
        bar: 4.0,
        notes: notes.iter().map(|n| Note { ch, ..n.clone() }).collect(),
        swing: 0.0,
        channel_loops: std::collections::BTreeMap::new(),
        channel_rates: std::collections::BTreeMap::new(),
        channel_loop_modes: std::collections::BTreeMap::new(),
        cc: Vec::new(),
        feel: Default::default(),
    };
    let clip = Clip {
        warp: Vec::new(),
        polarity: false,
        swap_stereo: false,
        id: 2,
        track: 0,
        start: 0.0,
        len: 32.0,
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
    };
    e.apply(&[Op::PutChannel { channel, index: None }, Op::PutPattern { pattern }, Op::PutClips { clips: vec![clip] }], false, None)
        .unwrap();
    (e, ch)
}

/// Interleaved stereo of the first `beats` beats.
fn render_lr(e: &Engine, beats: f64) -> (Vec<f32>, Vec<f32>) {
    let x = e.render(0.0, beats, 0.0, SR).unwrap();
    x.as_chunks::<2>().0.iter().map(|f| (f[0], f[1])).unzip()
}

fn held(step: f32, len: f32) -> Note {
    Note::new(0, step, len, None)
}

/// A busy default-settings scene: trimmed, reversed, enveloped, faded, transposed and panned
/// notes — what every new setting must leave untouched while it is off.
fn default_scene() -> Vec<f32> {
    let file = wav("scene", 2, SR as usize, |i| {
        let t = i as f64 / SR as f64;
        let l = (0.6 * (std::f64::consts::TAU * 330.0 * t).sin() * (1.0 - t)) as f32;
        let r = (0.5 * (std::f64::consts::TAU * 523.0 * t).sin()) as f32;
        (l, r)
    });
    let mut notes = vec![held(0.0, 6.0), Note::trigger(0, 4.0, Some(67)), held(8.0, 3.0), Note { pan: -0.5, ..held(12.0, 9.0) }];
    notes.push(Note { trig: None, ..Note::new(0, 20.0, 2.0, Some(55)) });
    let mut out = vec![];
    for (k, set) in [
        (|_: &mut SamplerState| {}) as fn(&mut SamplerState),
        |s| {
            s.start = 0.1;
            s.end = 0.8;
            s.reverse = true;
            s.fade_in_ms = 30.0;
            s.fade_out_ms = 60.0;
        },
        |s| {
            s.env = true;
            s.attack = 20.0;
            s.hold = 10.0;
            s.decay = 200.0;
            s.sustain = 0.4;
            s.release = 120.0;
            s.decay_tension = 0.4;
            s.semi = 3;
            s.fine = -20.0;
            s.cut = 1;
        },
    ]
    .into_iter()
    .enumerate()
    {
        let (e, _) = engine_with(file.clone(), 128.0 + k as f64, set, &notes);
        let (l, r) = render_lr(&e, 8.0);
        out.extend(l.iter().zip(&r).flat_map(|(a, b)| [*a, *b]));
    }
    out
}

#[test]
fn default_settings_sound_as_before() {
    // captured from the sampler before the loop, filter, modulation and fit-to-tempo settings
    // existed (bit-identical on the machine it was taken on; the tolerance only absorbs libm
    // differences between platforms, far below any audible change)
    let out = default_scene();
    assert_eq!(out.len(), 1_071_668);
    let sum: f64 = out.iter().map(|&x| x as f64).sum();
    let energy: f64 = out.iter().map(|&x| x as f64 * x as f64).sum();
    let abs: f64 = out.iter().map(|&x| x.abs() as f64).sum();
    // StinStudio: re-recorded after notes that fall exactly on a sample (steps 4, 8, 12 and 20
    // at 128 BPM) stopped landing one sample early through float rounding; see
    // tests/stin_sample_edges.rs. Upstream values: sum 84.2517877550313, energy
    // 65222.69605520889, abs 190061.0948657228, sample 123457 0.4931371212005615.
    assert!((sum - 84.25178613276904).abs() < 1e-3, "sum {sum}");
    assert!((energy - 65223.18240633913).abs() < 1e-3, "energy {energy}");
    assert!((abs - 190059.1863345904).abs() < 1e-3, "abs {abs}");
    for (i, want) in
        [(1000, 0.22721733152866364), (123457, 0.4976286292076111), (400001, 0.0522640161216259), (777777, 0.09436818212270737)]
    {
        assert!((out[i] as f64 - want).abs() < 1e-6, "sample {i}: {} vs {want}", out[i]);
    }
}

fn last_sound(x: &[f32]) -> usize {
    x.iter().rposition(|v| v.abs() > 1e-6).map_or(0, |i| i + 1)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |m, v| m.max(v.abs()))
}

fn secs(x: &[f32], a: f64, b: f64) -> &[f32] {
    &x[(a * SR as f64) as usize..((b * SR as f64) as usize).min(x.len())]
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| v as f64 * v as f64).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn hz(x: &[f32]) -> f64 {
    let up = x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    up as f64 * SR as f64 / x.len() as f64
}

/// A quarter-second 440 Hz tone, looped over its middle.
fn looped(set: impl Fn(&mut SamplerState), notes: &[Note]) -> Vec<f32> {
    let file = wav("loop", 1, SR as usize / 4, sine(440.0, 0.5));
    let (e, _) = engine_with(
        file,
        120.0,
        |s| {
            s.loop_mode = 1;
            s.loop_start = 0.4;
            s.loop_end = 0.8;
            set(s);
        },
        notes,
    );
    render_lr(&e, 8.0).0
}

#[test]
fn a_loop_sounds_while_the_note_is_held_and_stops_after_its_release() {
    // a two-second note of a quarter-second file: it loops to the note's end, then stops
    let out = looped(|_| {}, &[held(0.0, 16.0)]);
    assert!(peak(secs(&out, 1.0, 1.95)) > 0.45, "still looping a second in");
    assert!(last_sound(&out) < (2.01 * SR as f64) as usize, "stops (declicked) at the note-off: {}", last_sound(&out));
    assert!(last_sound(&out) > (1.99 * SR as f64) as usize);
    // with the volume envelope, it keeps looping through the release
    let out = looped(
        |s| {
            s.env = true;
            s.release = 200.0;
        },
        &[held(0.0, 16.0)],
    );
    let rel = peak(secs(&out, 2.05, 2.1));
    assert!(rel > 0.2 && rel < 0.45, "half way down the release, still looping: {rel}");
    assert!(last_sound(&out) <= (2.2 * SR as f64) as usize + 2);
    // a step has no note-off: it plays the file once instead of looping for ever
    let out = looped(|_| {}, &[Note::trigger(0, 0.0, None)]);
    assert!(last_sound(&out) <= SR as usize / 4 + 1, "{}", last_sound(&out));
    // so does one-shot mode
    let out = looped(|s| s.loop_mode = 0, &[held(0.0, 16.0)]);
    assert!(last_sound(&out) <= SR as usize / 4 + 1);
}

/// A one-second ramp from −0.5 to 0.5: the value says where in the file the sampler reads.
fn ramp(name: &str) -> PathBuf {
    wav(name, 1, SR as usize, |i| {
        let x = i as f32 / SR as f32 - 0.5;
        (x, x)
    })
}

#[test]
fn ping_pong_turns_round_at_the_loop_ends() {
    let (e, _) = engine_with(
        ramp("pingpong"),
        120.0,
        |s| {
            s.loop_mode = 2;
            s.loop_start = 0.25;
            s.loop_end = 0.75;
        },
        &[held(0.0, 24.0)],
    );
    let out = render_lr(&e, 8.0).0;
    let lap = secs(&out, 0.3, 2.9);
    let (lo, hi) = lap.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    assert!((lo + 0.25).abs() < 0.002 && (hi - 0.25).abs() < 0.002, "stays between the loop ends: {lo}..{hi}");
    // forwards to the loop end at 0.75 s, back to its start at 1.25 s, forwards again
    let at = |t: f64| out[(t * SR as f64) as usize];
    assert!(at(0.70) < at(0.74));
    assert!(at(0.80) < at(0.76), "turned round at the loop end");
    assert!(at(1.0).abs() < 0.01, "half way back: {}", at(1.0));
    assert!(at(1.30) > at(1.26), "turned round at the loop start");
    // and it is continuous at the turns: no jump bigger than the ramp's own step
    let jump = lap.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(jump < 3.0 / SR as f32, "jump {jump}");
}

#[test]
fn a_reversed_loop_runs_backwards() {
    let (e, _) = engine_with(
        ramp("revloop"),
        120.0,
        |s| {
            s.reverse = true;
            s.loop_mode = 1;
            s.loop_start = 0.25;
            s.loop_end = 0.75;
        },
        &[held(0.0, 24.0)],
    );
    let out = render_lr(&e, 8.0).0;
    let lap = secs(&out, 0.3, 2.9);
    let (lo, hi) = lap.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    assert!(lo > -0.252 && hi < 0.252, "{lo}..{hi}");
    // backwards: falling everywhere except at the wraps from the loop start up to its end
    let falls = lap.windows(2).filter(|w| w[1] < w[0]).count();
    assert!(falls as f64 > lap.len() as f64 * 0.99);
}

#[test]
fn the_loop_crossfade_removes_the_seam() {
    // the loop ends mid-cycle: without a crossfade the wrap jumps
    let file = wav("xfade", 1, SR as usize, sine(440.0, 0.8));
    let jump = |ms: f32| {
        let (e, _) = engine_with(
            file.clone(),
            120.0,
            |s| {
                s.loop_mode = 1;
                s.loop_start = 0.3013;
                s.loop_end = 0.6;
                s.loop_xfade_ms = ms;
            },
            &[held(0.0, 24.0)],
        );
        let out = render_lr(&e, 8.0).0;
        secs(&out, 0.05, 2.9).windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
    };
    // a 440 Hz sine at 0.8 moves at most 2π·440/48000·0.8 ≈ 0.046 per sample
    let (hard, soft) = (jump(0.0), jump(30.0));
    assert!(hard > 0.3, "the seam of a plain loop: {hard}");
    assert!(soft < 0.05, "the crossfaded seam: {soft}");
}

#[test]
fn polarity_inverts_and_swap_exchanges_the_sides() {
    let file = wav("sides", 2, SR as usize / 2, |i| {
        let t = i as f64 / SR as f64;
        ((0.5 * (std::f64::consts::TAU * 330.0 * t).sin()) as f32, (0.25 * (std::f64::consts::TAU * 550.0 * t).sin()) as f32)
    });
    let play = |set: fn(&mut SamplerState)| render_lr(&engine_with(file.clone(), 120.0, set, &[held(0.0, 8.0)]).0, 4.0);
    let (l, r) = play(|_| {});
    assert!(peak(&l) > 0.4 && peak(&r) > 0.2);
    let (il, ir) = play(|s| s.polarity = true);
    assert!(il.iter().zip(&l).all(|(a, b)| *a == -*b) && ir.iter().zip(&r).all(|(a, b)| *a == -*b));
    let (sl, sr) = play(|s| s.swap_stereo = true);
    assert_eq!(sl, r);
    assert_eq!(sr, l);
}

/// Level in dB of a 0.5 sine of `hz_in` after the sampler, in the steady part.
fn tone_through(hz_in: f64, set: impl Fn(&mut SamplerState)) -> f64 {
    let file = wav("filter", 1, SR as usize, sine(hz_in, 0.5));
    let (e, _) = engine_with(file, 120.0, set, &[held(0.0, 8.0)]);
    let out = render_lr(&e, 4.0).0;
    20.0 * (rms(secs(&out, 0.3, 0.9)) / (0.5 / 2f64.sqrt())).log10()
}

#[test]
fn the_filter_low_passes_band_passes_and_high_passes() {
    let lp = |s: &mut SamplerState| {
        s.filter_type = 1;
        s.cutoff = 1000.0;
    };
    // a 2-pole Butterworth (resonance 0) three octaves above its cutoff: about −37 dB
    let high = tone_through(8000.0, lp);
    assert!((-40.0..-34.0).contains(&high), "8 kHz through a 1 kHz low pass: {high} dB");
    let low = tone_through(100.0, lp);
    assert!(low.abs() < 0.3, "100 Hz passes: {low} dB");
    let hp = |s: &mut SamplerState| {
        s.filter_type = 3;
        s.cutoff = 8000.0;
    };
    let low = tone_through(1000.0, hp);
    assert!((-40.0..-34.0).contains(&low), "1 kHz through an 8 kHz high pass: {low} dB");
    assert!(tone_through(16000.0, hp).abs() < 1.0);
    // the band pass peaks at its cutoff at 0 dB and falls off on both sides
    let bp = |s: &mut SamplerState| {
        s.filter_type = 2;
        s.cutoff = 1000.0;
        s.res = 0.5;
    };
    assert!(tone_through(1000.0, bp).abs() < 0.5);
    assert!(tone_through(100.0, bp) < -12.0 && tone_through(10000.0, bp) < -12.0);
    // resonance lifts the cutoff
    let res = tone_through(1000.0, |s| {
        lp(s);
        s.res = 0.8;
    });
    assert!(res > 6.0, "resonant peak {res} dB");
    // the filter envelope opens it: +60 semitones at amount 1 (200 Hz → 6.4 kHz)
    let shut = |s: &mut SamplerState| {
        s.filter_type = 1;
        s.cutoff = 200.0;
    };
    assert!(tone_through(2000.0, shut) < -30.0);
    let opened = tone_through(2000.0, |s| {
        shut(s);
        s.filter_env = ModEnv { on: true, attack: 0.0, hold: 0.0, decay: 0.0, sustain: 1.0, release: 100.0, amount: 1.0 };
    });
    assert!(opened > -1.0, "opened by its envelope: {opened} dB");
}

#[test]
fn the_pitch_envelope_and_lfo_change_the_rate() {
    let file = wav("pitch", 1, SR as usize * 2, sine(440.0, 0.5));
    let play = |set: &dyn Fn(&mut SamplerState)| {
        let (e, _) = engine_with(file.clone(), 120.0, set, &[held(0.0, 16.0)]);
        render_lr(&e, 4.0).0
    };
    let flat = play(&|_| {});
    assert!((hz(secs(&flat, 0.1, 0.4)) - 440.0).abs() < 5.0);
    // amount 0.5 = +12 semitones, held at the sustain level: an octave up
    let up = play(&|s| s.pitch_env = ModEnv { on: true, attack: 0.0, hold: 0.0, decay: 0.0, sustain: 1.0, release: 100.0, amount: 0.5 });
    assert!((hz(secs(&up, 0.1, 0.4)) - 880.0).abs() < 8.0, "{}", hz(secs(&up, 0.1, 0.4)));
    // a decay to sustain 0 brings it back to the note's pitch
    let fall =
        play(&|s| s.pitch_env = ModEnv { on: true, attack: 0.0, hold: 0.0, decay: 100.0, sustain: 0.0, release: 100.0, amount: -0.5 });
    assert!((hz(secs(&fall, 0.2, 0.5)) - 440.0).abs() < 5.0);
    assert!(hz(secs(&fall, 0.0, 0.05)) < 330.0, "starts an octave down: {}", hz(secs(&fall, 0.0, 0.05)));
    // a square pitch LFO at amount 1 trills an octave up and down each beat (two per second at 120)
    let trill = play(&|s| s.pitch_lfo = Lfo { on: true, shape: 3, rate: 4, amount: 1.0, delay_ms: 0.0 });
    assert!((hz(secs(&trill, 0.02, 0.23)) - 880.0).abs() < 10.0, "{}", hz(secs(&trill, 0.02, 0.23)));
    assert!((hz(secs(&trill, 0.27, 0.48)) - 220.0).abs() < 6.0, "{}", hz(secs(&trill, 0.27, 0.48)));
}

#[test]
fn the_pan_envelope_moves_the_note() {
    let file = wav("pan", 1, SR as usize, sine(440.0, 0.5));
    let (e, _) = engine_with(
        file,
        120.0,
        |s| s.pan_env = ModEnv { on: true, attack: 0.0, hold: 0.0, decay: 0.0, sustain: 1.0, release: 100.0, amount: 1.0 },
        &[held(0.0, 8.0)],
    );
    let (l, r) = render_lr(&e, 4.0);
    assert!(peak(secs(&l, 0.1, 0.9)) < 1e-6, "hard right");
    assert!(peak(secs(&r, 0.1, 0.9)) > 0.45);
}

#[test]
fn the_tremolo_follows_the_tempo() {
    // a constant level: what comes out is the tremolo itself
    let file = wav("trem", 1, SR as usize * 4, |_| (0.5, 0.5));
    for bpm in [120.0, 140.0] {
        let (e, _) = engine_with(
            file.clone(),
            bpm,
            |s| s.vol_lfo = Lfo { on: true, shape: 0, rate: 4, amount: -1.0, delay_ms: 0.0 },
            &[held(0.0, 32.0)],
        );
        let out = render_lr(&e, 8.0).0;
        let end = (8.0 * 60.0 / bpm * 0.95 * SR as f64) as usize;
        // the troughs (silence at depth 1), one per beat, three quarters into each
        let troughs: Vec<usize> = (1..end - 1).filter(|&i| out[i] < out[i - 1] && out[i] <= out[i + 1] && out[i] < 0.01).collect();
        let beat = 60.0 / bpm * SR as f64;
        assert!(troughs.len() >= 3, "{troughs:?}");
        assert!((troughs[0] as f64 - 0.75 * beat).abs() < 3.0, "first trough {} vs {}", troughs[0], 0.75 * beat);
        for w in troughs.windows(2) {
            assert!(((w[1] - w[0]) as f64 - beat).abs() < 3.0, "period {} vs {beat}", w[1] - w[0]);
        }
        assert!(peak(&out[..end]) > 0.49);
    }
    // a delayed LFO leaves the start alone (after the file's own first samples)
    let (e, _) =
        engine_with(file, 120.0, |s| s.vol_lfo = Lfo { on: true, shape: 0, rate: 4, amount: 1.0, delay_ms: 500.0 }, &[held(0.0, 32.0)]);
    let out = render_lr(&e, 8.0).0;
    let bad = secs(&out, 0.01, 0.5).iter().position(|&v| (v - 0.5).abs() >= 1e-4);
    assert!(bad.is_none(), "{bad:?} {:?}", bad.map(|i| out[i]));
    assert!(secs(&out, 1.0, 2.0).iter().any(|&v| v < 0.05));
}

#[test]
fn fit_to_tempo_resamples_the_part_to_its_length_in_beats() {
    let file = wav("fit", 1, SR as usize, sine(440.0, 0.5));
    for bpm in [120.0, 100.0] {
        let (e, _) = engine_with(
            file.clone(),
            bpm,
            |s| {
                s.length = 4.0;
                s.start = 0.25;
            },
            &[held(0.0, 120.0)],
        );
        let out = render_lr(&e, 16.0).0;
        // three quarters of a second become four beats: slower, so lower
        let want = 4.0 * 60.0 / bpm * SR as f64;
        assert!((last_sound(&out) as f64 - want).abs() <= 2.0, "{} vs {want}", last_sound(&out));
        let ratio = 0.75 / (4.0 * 60.0 / bpm);
        assert!((hz(secs(&out, 0.1, 1.0)) - 440.0 * ratio).abs() < 4.0, "{}", hz(secs(&out, 0.1, 1.0)));
    }
}

#[test]
fn fit_to_tempo_keeping_the_pitch_time_stretches_the_part() {
    let file = wav("fitkeep", 1, SR as usize, sine(440.0, 0.5));
    for bpm in [120.0, 90.0] {
        let want = 4.0 * 60.0 / bpm * SR as f64;
        for (semi, pitch) in [(0, 440.0), (12, 880.0)] {
            let (e, _) = engine_with(
                file.clone(),
                bpm,
                |s| {
                    s.length = 4.0;
                    s.keep_pitch = true;
                    s.semi = semi;
                },
                &[held(0.0, 120.0)],
            );
            let out = render_lr(&e, 16.0).0;
            // the same length whatever the transpose, at the part's own pitch (plus the transpose)
            assert!((last_sound(&out) as f64 - want).abs() <= 2.0, "{} vs {want}", last_sound(&out));
            let got = hz(secs(&out, 0.2, 1.5));
            assert!((got - pitch).abs() < pitch * 0.01, "{got} vs {pitch}");
        }
    }
}

#[test]
fn live_play_switches_from_resampled_to_the_stretch_once_it_is_rendered() {
    // the stretch renders in the background: the sounding note plays resampled (an octave
    // down: six seconds over twenty-four beats at 120) until it is ready, then at the file's pitch
    // (six seconds of file, so that even a fast computer is not done within the first blocks)
    let file = wav("fitlive", 1, 6 * SR as usize, sine(440.0, 0.5));
    let (e, _) = engine_with(
        file,
        120.0,
        |s| {
            s.length = 24.0;
            s.keep_pitch = true;
        },
        &[held(0.0, 120.0)],
    );
    let block = 480;
    let mut rt = e.create_rt(SR as f32, block);
    e.pattern_play(Some(1), 0.0, None).unwrap();
    let (mut left, mut right) = (vec![0.0; block], vec![0.0; block]);
    let mut out = vec![];
    // under two seconds of audio (the note's length), rendered slowly enough for the stretch
    for _ in 0..180 {
        rt.process(&mut left, &mut right, None);
        out.extend_from_slice(&left);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!((hz(&out[..2400]) - 220.0).abs() < 25.0, "resampled first: {}", hz(&out[..2400]));
    let tail = &out[out.len() - 9600..];
    assert!((hz(tail) - 440.0).abs() < 6.0, "the stretch at the file's pitch: {}", hz(tail));
}
