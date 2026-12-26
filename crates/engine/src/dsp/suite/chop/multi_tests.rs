//! Multi mode and auto-sampling (design §10 `chop_multi.rs`, `chop_resample.rs`): zone pick by
//! key and velocity, velocity crossfades, each round-robin order, release samples, keyswitches;
//! the auto-sampler's loops (no click at the wrap), its velocity response and level, and a
//! map rendered through Chop matching the source it was sampled from.

use std::collections::HashMap;
use std::sync::Arc;

use super::autosample::{self as asmp, Placed, Spec};
use super::data::ChopData;
use super::multi::{self, RR_FORWARD, RR_NO_REPEAT, RR_RANDOM};
use super::params::{self as pr, COUNT};
use super::*;
use crate::dsp::suite::testkit::{note_off, note_on, rms, BPM};
use crate::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};
use crate::sources::Audio;

const SR: u32 = 48_000;

fn vals(pairs: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vec![0f32; COUNT];
    kit::defaults_into(pr::params(), &mut v);
    v[pr::MODE] = pr::MODE_MULTI as f32;
    for &(i, x) in pairs {
        v[i] = x;
    }
    v
}

fn sine(f: f32, amp: f32, secs: f32) -> Vec<f32> {
    let n = (secs * SR as f32) as usize;
    (0..n)
        .flat_map(|i| {
            let y = amp * (std::f32::consts::TAU * f * i as f32 / SR as f32).sin();
            [y, y]
        })
        .collect()
}

fn data(text: &str, audio: &HashMap<u64, Arc<Audio>>) -> ChopData {
    let (bank, info) = multi::build(text, |id| audio.get(&id).cloned()).unwrap().expect("all loaded");
    ChopData::from_multi(None, bank, info)
}

/// [`data`] for a map that plays at its recordings' level (`ChopMulti::unity`: auto-sampled).
fn data_unity(text: &str, audio: &HashMap<u64, Arc<Audio>>) -> ChopData {
    let (mut bank, info) = multi::build(text, |id| audio.get(&id).cloned()).unwrap().expect("all loaded");
    bank.set_unity(true);
    ChopData::from_multi(None, bank, info)
}

fn chop(v: &[f32], d: ChopData) -> Chop {
    let mut c = Chop::new();
    c.set_values(v);
    c.set_data(d);
    c.prepare(SR as f32, 1024);
    c
}

fn run(c: &mut Chop, events: &[(usize, InstMsg)], frames: usize, bs: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
    let mut evs = events.to_vec();
    evs.sort_by_key(|e| e.0);
    let (mut at, mut k) = (0, 0);
    let mut buf = Vec::new();
    while at < frames {
        let end = (at + bs).min(frames);
        buf.clear();
        while k < evs.len() && evs[k].0 < end {
            buf.push(InstEvent { offset: (evs[k].0 - at) as u32, msg: evs[k].1 });
            k += 1;
        }
        let ctx = ProcessCtx { sample_rate: SR as f32, bpm: BPM, beat: at as f64 / SR as f64 * BPM / 60.0, playing: true };
        c.process(&buf, &mut l[at..end], &mut r[at..end], &ctx);
        at = end;
    }
    (l, r)
}

/// Goertzel power of `f` in `x`.
fn power(x: &[f32], f: f32) -> f32 {
    let w = std::f32::consts::TAU * f / SR as f32;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0f32, 0f32);
    for &v in x {
        let s = v + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0) / (x.len() * x.len()) as f32
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-12).log10()
}

/// Two keys × two velocities, each zone its own tone: 220/330 Hz low, 440/660 Hz high.
fn grid() -> (String, HashMap<u64, Arc<Audio>>) {
    let mut a = HashMap::new();
    for (id, f) in [(1u64, 220.0f32), (2, 330.0), (3, 440.0), (4, 660.0)] {
        a.insert(id, Arc::new(Audio::from_stereo(sine(f, 0.5, 1.0), SR, 2)));
    }
    let t = "<group> amp_veltrack=0\n\
             <region> sample=src1 lokey=0 hikey=59 pitch_keycenter=57 lovel=1 hivel=63\n\
             <region> sample=src2 lokey=0 hikey=59 pitch_keycenter=57 lovel=64 hivel=127\n\
             <region> sample=src3 lokey=60 hikey=127 pitch_keycenter=69 lovel=1 hivel=63\n\
             <region> sample=src4 lokey=60 hikey=127 pitch_keycenter=69 lovel=64 hivel=127\n";
    (t.to_string(), a)
}

#[test]
fn zones_pick_by_key_and_velocity() {
    let (t, a) = grid();
    for (key, vel, f) in
        [(57u8, 0.3f32, 220.0f32), (57, 0.9, 330.0), (69, 0.3, 440.0), (69, 0.9, 660.0), (59, 0.3, 220.0 * 2f32.powf(2.0 / 12.0))]
    {
        let mut c = chop(&vals(&[]), data(&t, &a));
        let (l, _) = run(&mut c, &[(0, note_on(key, vel, 1))], 9600, 256);
        let s = &l[2400..9600];
        let want = power(s, f);
        for other in [220.0, 330.0, 440.0, 660.0] {
            if (other - f).abs() > 30.0 {
                assert!(want > 100.0 * power(s, other), "key {key} vel {vel}: {f} Hz wins over {other}");
            }
        }
    }
}

#[test]
fn velocity_layers_crossfade_smoothly() {
    // the same tone at two levels, crossfading at equal gain from velocity 40 to 120
    let mut a = HashMap::new();
    a.insert(1, Arc::new(Audio::from_stereo(sine(440.0, 0.2, 1.0), SR, 2)));
    a.insert(2, Arc::new(Audio::from_stereo(sine(440.0, 0.8, 1.0), SR, 2)));
    let t = "<group> amp_veltrack=0 xf_velcurve=gain pitch_keycenter=69\n\
             <region> sample=src1 lovel=1 hivel=120 xfout_lovel=40 xfout_hivel=120\n\
             <region> sample=src2 lovel=40 hivel=127 xfin_lovel=40 xfin_hivel=120\n";
    let level = |vel: u8| {
        let mut c = chop(&vals(&[]), data(t, &a));
        let (l, _) = run(&mut c, &[(0, note_on(69, f32::from(vel) / 127.0, 1))], 9600, 128);
        rms(&l[2400..9600])
    };
    let (lo, hi) = (level(40), level(120));
    assert!((db(hi / lo) - 12.04).abs() < 0.3, "layers 12 dB apart: {}", db(hi / lo));
    let mut prev = lo;
    for v in (44..=120).step_by(4) {
        let x = level(v);
        let t = f32::from(v - 40) / 80.0;
        let want = lo * (1.0 - t) + hi * t;
        assert!((db(x / want)).abs() < 0.5, "velocity {v}: {} dB off the crossfade", db(x / want));
        assert!(x >= prev * 0.999, "level rises with velocity");
        prev = x;
    }
}

fn rr_map(len: u8) -> (String, HashMap<u64, Arc<Audio>>) {
    let mut a = HashMap::new();
    let mut t = String::from("<group> amp_veltrack=0 pitch_keycenter=60\n");
    for i in 0..len {
        let id = u64::from(i) + 1;
        a.insert(id, Arc::new(Audio::from_stereo(sine(200.0 + 100.0 * f32::from(i), 0.5, 0.3), SR, 2)));
        t.push_str(&format!("<region> sample=src{id} seq_length={len} seq_position={}\n", i + 1));
    }
    (t, a)
}

/// Which round robin each of `n` notes on key 60 played.
fn rr_sequence(mode: usize, seed: f32, n: usize) -> Vec<usize> {
    let (t, a) = rr_map(4);
    let mut c = chop(&vals(&[(pr::RR_ROW, mode as f32), (pr::SEED, seed)]), data(&t, &a));
    let step = 4800;
    let evs: Vec<(usize, InstMsg)> =
        (0..n).flat_map(|i| [(i * step, note_on(60, 0.8, i as i32 + 1)), (i * step + 2400, note_off(60, i as i32 + 1))]).collect();
    let (l, _) = run(&mut c, &evs, n * step, 512);
    (0..n)
        .map(|i| {
            let s = &l[i * step + 400..i * step + 2000];
            (0..4).max_by(|&x, &y| power(s, 200.0 + 100.0 * x as f32).total_cmp(&power(s, 200.0 + 100.0 * y as f32))).unwrap()
        })
        .collect()
}

#[test]
fn round_robin_orders() {
    let fwd = rr_sequence(RR_FORWARD, 1.0, 12);
    assert_eq!(fwd, (0..12).map(|i| i % 4).collect::<Vec<_>>(), "Forward plays the map's order");
    let nr = rr_sequence(RR_NO_REPEAT, 7.0, 100);
    assert!(nr.windows(2).all(|w| w[0] != w[1]), "No repeat never plays the same one twice in a row");
    assert!((0..4).all(|k| nr.iter().filter(|&&x| x == k).count() > 10), "every round robin comes up");
    let r1 = rr_sequence(RR_RANDOM, 3.0, 40);
    assert_eq!(r1, rr_sequence(RR_RANDOM, 3.0, 40), "seeded: a bounce repeats exactly");
    assert_ne!(r1, rr_sequence(RR_RANDOM, 4.0, 40), "another seed, another order");
    assert!((0..4).all(|k| r1.contains(&k)));
}

#[test]
fn release_samples_and_keyswitches() {
    let mut a = HashMap::new();
    a.insert(1, Arc::new(Audio::from_stereo(sine(300.0, 0.5, 2.0), SR, 2)));
    a.insert(2, Arc::new(Audio::from_stereo(sine(900.0, 0.5, 0.5), SR, 2)));
    a.insert(3, Arc::new(Audio::from_stereo(sine(500.0, 0.5, 2.0), SR, 2)));
    let t = "<global> amp_veltrack=0 pitch_keycenter=60 sw_lokey=24 sw_hikey=25 sw_default=24\n\
             <region> sample=src1 sw_last=24 ampeg_release=0.01\n\
             <region> sample=src3 sw_last=25 ampeg_release=0.01\n\
             <region> sample=src2 trigger=release\n";
    let mut c = chop(&vals(&[]), data(t, &a));
    let (l, _) = run(&mut c, &[(0, note_on(60, 0.8, 1)), (9600, note_off(60, 1))], 24000, 256);
    let held = &l[2400..9000];
    let after = &l[12000..18000];
    assert!(power(held, 300.0) > 100.0 * power(held, 900.0), "held: the attack zone");
    assert!(power(after, 900.0) > 100.0 * power(after, 300.0), "after the note-off: the release sample");
    // keyswitch 25 picks the other articulation; the switch itself is silent
    let mut c = chop(&vals(&[]), data(t, &a));
    let (l, _) = run(&mut c, &[(0, note_on(25, 0.8, 1)), (100, note_off(25, 1)), (4800, note_on(60, 0.8, 2))], 14400, 256);
    assert!(rms(&l[..4700]) < 1e-6, "a keyswitch does not sound");
    let s = &l[7200..14400];
    assert!(power(s, 500.0) > 100.0 * power(s, 300.0), "the switched articulation plays");
}

#[test]
fn face_pitch_and_level_follow_and_blocks_do_not_matter() {
    let (t, a) = grid();
    let mut c = chop(&vals(&[(pr::PITCH, 12.0)]), data(&t, &a));
    let (l, _) = run(&mut c, &[(0, note_on(57, 0.3, 1))], 9600, 256);
    let s = &l[2400..];
    assert!(power(s, 440.0) > 100.0 * power(s, 220.0), "Pitch moves the multisample voice");
    let evs = [(0, note_on(57, 0.3, 1)), (3000, note_on(69, 0.9, 2)), (7000, note_off(57, 1)), (9000, note_off(69, 2))];
    let base = run(&mut chop(&vals(&[]), data(&t, &a)), &evs, 16000, 512).0;
    for bs in [16, 64, 333, 1024] {
        let x = run(&mut chop(&vals(&[]), data(&t, &a)), &evs, 16000, bs).0;
        assert_eq!(x, base, "block size {bs}");
    }
}

#[test]
fn bad_maps_are_refused() {
    assert!(multi::parse("<region> sample=piano.wav").is_err(), "zones must name project sources");
    assert!(multi::parse("").is_err());
    assert!(multi::parse("<region> sample=src1 lokey=70 hikey=60").is_err());
    let mut a = HashMap::new();
    a.insert(1, Arc::new(Audio::from_stereo(vec![f32::NAN; 200], SR, 2)));
    assert!(multi::build("<region> sample=src1", |id| a.get(&id).cloned()).is_err());
    assert!(multi::build("<region> sample=src2", |id| a.get(&id).cloned()).unwrap().is_none(), "not loaded yet");
}

// ------------------------------------------------------------------ auto-sampling

/// A synth pad the auto-sampler "renders": two detuned partials with a slow tremolo, level
/// `(vel/127)^1.5`, 30 ms attack, exponential release (−60 dB in 0.4 s), held `hold` seconds.
fn pad_hit(key: u8, vel: u8, hold: f32, slot: f32, phase: f32) -> Vec<f32> {
    let f = crate::synth::mtof(f32::from(key));
    let amp = 0.5 * (f32::from(vel) / 127.0).powf(1.5);
    let n = (slot * SR as f32) as usize;
    let h = (hold * SR as f32) as usize;
    let mut out = Vec::with_capacity(2 * n);
    for i in 0..n {
        let t = i as f32 / SR as f32;
        let env = (t / 0.03).min(1.0) * if i < h { 1.0 } else { 10f32.powf(-3.0 * (i - h) as f32 / (0.4 * SR as f32)) };
        let trem = 1.0 + 0.1 * (std::f32::consts::TAU * 0.7 * t).sin();
        let w = std::f32::consts::TAU * f * t + phase;
        let l = (w.sin() + 0.5 * (w * 1.003 * 2.0).sin()) * env * amp * trem;
        let r = (w.sin() + 0.5 * (w * 0.997 * 2.0).sin()) * env * amp * trem;
        out.push(l);
        out.push(r);
    }
    out
}

/// Auto-samples the pad (no engine: the renders are [`pad_hit`]) into a map and its recordings.
fn sample_pad(spec: &Spec) -> (String, HashMap<u64, Arc<Audio>>, usize) {
    let mut keys = vec![];
    for root in spec.roots() {
        let hits: Vec<(u8, u8, Vec<f32>)> =
            spec.hits(root).into_iter().map(|(v, r)| (v, r, pad_hit(root, v, spec.hold, spec.slot() as f32, 0.0))).collect();
        keys.push((root, asmp::process_key(hits, SR, spec.hold)));
    }
    let (pk, _) = spec.probe();
    let v0 = spec.velocities()[0];
    let (_, pt) = keys.iter().find(|(r, _)| *r == pk).unwrap();
    let k = asmp::velocity_law(pt.iter().find(|t| t.vel == v0 && t.rr == 0).unwrap(), pt.iter().find(|t| t.rr == u8::MAX).unwrap());
    assert!((k - 1.5).abs() < 0.05, "the velocity law is measured: {k}");
    let norm = asmp::norm_factor(keys.iter().flat_map(|(_, t)| t.iter()));
    let mut audio = HashMap::new();
    let mut placed = vec![];
    let mut id = 0u64;
    let mut looped = 0;
    for (root, takes) in &keys {
        for t in takes.iter().filter(|t| t.rr != u8::MAX) {
            id += 1;
            let d: Vec<f32> = t.data.iter().map(|x| x * norm).collect();
            audio.insert(id, Arc::new(Audio::from_stereo(d, SR, 2)));
            looped += usize::from(t.looped.is_some());
            placed.push((*root, id, t));
        }
    }
    let p: Vec<Placed> = placed.iter().map(|&(root, source, take)| Placed { root, source, take }).collect();
    (asmp::map_text(spec, &p, k, norm, SR), audio, looped)
}

/// Peak of the second difference in 2 ms windows (a click stands out as a spike).
fn hf_windows(x: &[f32]) -> Vec<f32> {
    let w = (0.002 * SR as f32) as usize;
    x.windows(3)
        .map(|s| (s[0] - 2.0 * s[1] + s[2]).abs())
        .collect::<Vec<_>>()
        .chunks(w)
        .map(|c| c.iter().fold(0f32, |m, v| m.max(*v)))
        .collect()
}

#[test]
fn auto_sampled_pad_loops_without_clicks() {
    let spec = Spec { lo: 48, hi: 72, step: 12, layers: 2, rr: 1, hold: 1.5, tail: 0.6 };
    let (t, a, looped) = sample_pad(&spec);
    assert_eq!(looped, spec.takes(), "every sustained take loops");
    // held for 6 s: the 1.5 s recording wraps its loop several times
    let mut c = chop(&vals(&[]), data_unity(&t, &a));
    let n = 6 * SR as usize;
    let (l, r) = run(&mut c, &[(0, note_on(60, 1.0, 1)), (n - 4800, note_off(60, 1))], n, 512);
    assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    // the steady part (after the first wrap) has no window much sharper than its usual
    let hf = hf_windows(&l[SR as usize..n - 9600]);
    let mut sorted = hf.clone();
    sorted.sort_by(f32::total_cmp);
    let median = sorted[sorted.len() / 2];
    let worst = *sorted.last().unwrap();
    assert!(worst < 2.0 * median, "no click at the loop wraps: worst {worst} vs median {median}");
    // and the level holds (the tremolo aside): no dip at the crossfade
    let w = SR as usize / 10;
    let lv: Vec<f32> = l[SR as usize..n - 9600].chunks(w).map(rms).collect();
    let (mn, mx) = lv.iter().fold((f32::MAX, 0f32), |(a, b), &x| (a.min(x), b.max(x)));
    assert!(db(mx / mn) < 2.5, "level steady while looping: {} dB", db(mx / mn));
}

#[test]
fn auto_sampled_velocity_response_and_level_match_the_source() {
    let spec = Spec { lo: 60, hi: 60, step: 1, layers: 3, rr: 1, hold: 1.0, tail: 0.6 };
    let (t, a, _) = sample_pad(&spec);
    let src_rms = |v: u8| {
        let h = pad_hit(60, v, 1.0, 1.6, 0.0);
        let l: Vec<f32> = h.chunks(2).map(|f| f[0]).collect();
        rms(&l[4800..40000])
    };
    let mut prev = 0.0;
    for v in [10u8, 25, 42, 60, 85, 100, 115, 127] {
        let mut c = chop(&vals(&[]), data_unity(&t, &a));
        let (l, _) = run(&mut c, &[(0, note_on(60, f32::from(v) / 127.0, 1))], 40000, 256);
        let got = rms(&l[4800..40000]);
        let want = src_rms(v);
        assert!(db(got / want).abs() < 1.0, "velocity {v}: {} dB from the source", db(got / want));
        assert!(got > prev, "velocity {v}: louder than the one before");
        prev = got;
    }
}

#[test]
fn plan_and_spec_limits() {
    let s = Spec::default();
    s.check().unwrap();
    assert_eq!(s.roots().first(), Some(&36));
    assert_eq!(s.velocities(), vec![42, 85, 127]);
    let (pk, pv) = s.probe();
    assert!(s.roots().contains(&pk) && pv < 42);
    assert_eq!(s.hits(pk).len(), 4, "three layers and the probe");
    assert!(Spec { step: 0, ..s }.check().is_err());
    assert!(Spec { lo: 80, hi: 40, ..s }.check().is_err());
    assert!(Spec { layers: 8, rr: 4, step: 1, lo: 0, hi: 127, ..s }.check().is_err(), "too many takes");
    // a take that dies before its note-off plays once, cut after its sound
    let pluck: Vec<f32> = (0..48000)
        .flat_map(|i| {
            let y = (std::f32::consts::TAU * 440.0 * i as f32 / SR as f32).sin() * (-(i as f32) / 2400.0).exp();
            [y, y]
        })
        .collect();
    let t = asmp::process_key(vec![(127, 0, pluck)], SR, 0.9);
    assert!(t[0].looped.is_none());
    assert!(t[0].data.len() / 2 < 24000, "trimmed after its decay");
    assert!(asmp::process_key(vec![(127, 0, vec![0.0; 2000])], SR, 0.01).is_empty(), "silence makes no take");
}
