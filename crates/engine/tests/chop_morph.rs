//! Chop Multi's Velocity Morph and the multisample voice's SFZ sound opcodes (design §5, §10
//! `chop_multi.rs`): old maps and Keys channels render bit-identical to the build before them
//! (stored hashes); Morph blends velocity layers smoothly; live CCs move a playing note's level,
//! pan, pitch and cutoff without steps; `fil_type`/`cutoff`/`resonance`/`fil_keytrack`/
//! `fil_veltrack`/`fileg_*` and `pitcheg_*` measured on synthetic recordings; no allocation in
//! the audio callback with any of it on.

use std::collections::HashMap;
use std::sync::Arc;

use wave_engine::dsp::suite::chop::multi;
use wave_engine::dsp::suite::chop::params::{self as cp, COUNT};
use wave_engine::dsp::suite::chop::{Chop, ChopData};
use wave_engine::keys::{bank_from, KeysBank, DEFAULT_INSTRUMENT};
use wave_engine::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};
use wave_engine::sources::Audio;
use wave_engine::*;

const SR: u32 = 48_000;

fn sine_mix(parts: &[(f32, f32)], secs: f32, decay: f32) -> Vec<f32> {
    let n = (secs * SR as f32) as usize;
    (0..n)
        .flat_map(|i| {
            let t = i as f32 / SR as f32;
            let e = (-t * decay).exp();
            let y: f32 = parts.iter().map(|&(f, a)| a * (std::f32::consts::TAU * f * t).sin()).sum::<f32>() * e;
            [y, y * 0.9]
        })
        .collect()
}

fn audio(parts: &[(f32, f32)], secs: f32, decay: f32) -> Arc<Audio> {
    Arc::new(Audio::from_stereo(sine_mix(parts, secs, decay), SR, 2))
}

fn fnv(l: &[f32], r: &[f32]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for x in l.iter().chain(r) {
        for b in x.to_bits().to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    h
}

fn vals(pairs: &[(usize, f32)]) -> Vec<f32> {
    let mut v: Vec<f32> = cp::params().iter().map(|d| d.def as f32).collect();
    v[cp::MODE] = cp::MODE_MULTI as f32;
    for &(i, x) in pairs {
        v[i] = x;
    }
    v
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
        let ctx = ProcessCtx { sample_rate: SR as f32, bpm: 120.0, beat: at as f64 / SR as f64 * 2.0, playing: true };
        c.process(&buf, &mut l[at..end], &mut r[at..end], &ctx);
        at = end;
    }
    (l, r)
}

fn on(key: u8, vel: f32, id: i32) -> InstMsg {
    InstMsg::NoteOn { key, vel, id, tuning: 0.0 }
}

fn off(key: u8, id: i32) -> InstMsg {
    InstMsg::NoteOff { key, id }
}

// ------------------------------------------------------------------ old maps: bit-identical

/// A map with everything the voice played before this work: velocity layers with curves and a
/// crossfade, round robins, a release sample, a loop, keyswitches, `off_by`, the amplitude
/// envelope with a CC-driven release, and CC-driven amplitude and pan at their defaults.
const OLD_MAP: &str = "<control> set_cc7=100 set_hdcc10=0.5 set_hdcc72=0.25
<global> ampeg_release=0.2 ampeg_release_oncc72=0.8 amplitude_oncc7=100 pan_oncc10=40 pan_curvecc10=1
<group> lovel=1 hivel=70 amp_velcurve_1=0.05 amp_velcurve_70=0.6 xfout_lovel=50 xfout_hivel=70
<region> sample=src1 lokey=0 hikey=63 pitch_keycenter=60 seq_length=2 seq_position=1
<region> sample=src2 lokey=0 hikey=63 pitch_keycenter=60 seq_length=2 seq_position=2 ampeg_attack=0.01 ampeg_decay=0.3 ampeg_sustain=60
<group> lovel=50 hivel=127 xfin_lovel=50 xfin_hivel=70
<region> sample=src3 lokey=0 hikey=63 pitch_keycenter=60 tune=-7 volume=-2
<group> group=5 off_by=6
<region> sample=src4 lokey=64 hikey=90 pitch_keycenter=72 loop_mode=loop_continuous loop_start=100 loop_end=4899
<group> group=6 trigger=release rt_decay=3 volume=-12 amp_veltrack=0
<region> sample=src5 lokey=0 hikey=90
";

fn old_data(id: u64) -> Vec<f32> {
    match id {
        1 => sine_mix(&[(261.6, 0.2), (523.2, 0.05)], 1.0, 2.0),
        2 => sine_mix(&[(261.6, 0.2), (784.0, 0.04)], 1.0, 2.5),
        3 => sine_mix(&[(261.6, 0.5), (523.2, 0.3), (1046.5, 0.2)], 1.0, 1.5),
        4 => sine_mix(&[(523.2, 0.4)], 0.2, 0.0),
        _ => sine_mix(&[(1800.0, 0.3)], 0.08, 30.0),
    }
}

fn old_sources() -> HashMap<u64, Arc<Audio>> {
    (1u64..=5).map(|id| (id, Arc::new(Audio::from_stereo(old_data(id), SR, 2)))).collect()
}

fn old_events() -> Vec<(usize, InstMsg)> {
    vec![
        (10, on(60, 0.3, 1)),
        (300, InstMsg::Control { cc: 20, value: 0.7 }),
        (2000, on(62, 0.5, 2)),
        (4100, on(60, 0.62, 3)),
        (6000, off(60, 1)),
        (7000, on(70, 0.9, 4)),
        (8000, InstMsg::Control { cc: 64, value: 1.0 }),
        (9000, off(62, 2)),
        (9500, InstMsg::Bend(0.7)),
        (12000, on(60, 1.0, 5)),
        (14000, InstMsg::Control { cc: 64, value: 0.0 }),
        (15000, off(70, 4)),
        (17000, off(60, 3)),
        (19000, off(60, 5)),
        (20000, on(48, 0.45, 6)),
        (26000, off(48, 6)),
    ]
}

fn old_multi_hash(face: &[(usize, f32)], bs: usize) -> u64 {
    let src = old_sources();
    let (bank, info) = multi::build(OLD_MAP, |id| src.get(&id).cloned()).unwrap().unwrap();
    let mut c = chop(&vals(face), ChopData::from_multi(None, bank, info));
    let (l, r) = run(&mut c, &old_events(), 36_000, bs);
    assert!(l.iter().fold(0f32, |m, x| m.max(x.abs())) > 0.01, "the map plays");
    fnv(&l, &r)
}

const CH: Id = 2000;

fn keys_project(notes: Vec<Note>) -> Project {
    let mut p = Project::empty();
    p.inserts[0].fx.clear();
    p.channels.push(Channel {
        name: "Synkopa Instruments".into(),
        src: ChannelSrc::Keys { keys: Default::default() },
        root: 60,
        ..Channel::new(CH, "", "#e0a3da", ChannelSrc::Keys { keys: Default::default() })
    });
    p.patterns = vec![Pattern {
        id: 1,
        name: "P".into(),
        color: "#e0a3da".into(),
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

fn keys_bank(map: &str) -> Arc<KeysBank> {
    let text = map.replace("sample=src", "sample=s");
    let names = ["s1", "s2", "s3", "s4", "s5"];
    let samples = names.iter().enumerate().map(|(i, n)| (*n, Audio::from_stereo(old_data(i as u64 + 1), SR, 2))).collect();
    Arc::new(bank_from(&text, samples).unwrap())
}

fn keys_hash(map: &str) -> u64 {
    let notes = vec![
        Note { v: 0.3, ..Note::new(CH, 0.0, 1.5, Some(60)) },
        Note { v: 0.62, ..Note::new(CH, 0.5, 1.0, Some(60)) },
        Note { v: 0.9, ..Note::new(CH, 1.0, 0.75, Some(70)) },
        Note { v: 1.0, ..Note::new(CH, 2.0, 1.0, Some(62)) },
        Note { v: 0.45, ..Note::new(CH, 2.5, 1.0, Some(48)) },
    ];
    let e = Engine::new(keys_project(notes), Arc::new(NoPlugins));
    e.set_keys_bank(DEFAULT_INSTRUMENT, Some(keys_bank(map)));
    let out = e.render(0.0, 4.0, 0.0, SR).unwrap();
    let (l, r): (Vec<f32>, Vec<f32>) = out.as_chunks::<2>().0.iter().map(|f| (f[0], f[1])).unzip();
    assert!(l.iter().fold(0f32, |m, x| m.max(x.abs())) > 0.01, "the channel plays");
    fnv(&l, &r)
}

/// Hashes of the renders made by the build before Velocity Morph and the sound opcodes (Linux
/// x86-64; other platforms' maths libraries round differently, so only the same-platform check
/// is exact).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const BEFORE: [(&str, u64); 4] = [
    ("multi plain", 14694624215313710698),
    ("multi face", 7297391322368182408),
    ("multi blocks", 7297391322368182408),
    ("keys", 11741407361479102263),
];

fn now() -> [(&'static str, u64); 4] {
    let face = [(cp::SNAP, 30.0), (cp::PITCH, 2.0), (cp::TUNE, -13.0), (cp::RR_ROW, 1.0), (cp::VEL_AMT, 80.0), (cp::SEED, 7.0)];
    [
        ("multi plain", old_multi_hash(&[], 128)),
        ("multi face", old_multi_hash(&face, 128)),
        ("multi blocks", old_multi_hash(&face, 37)),
        ("keys", keys_hash(OLD_MAP)),
    ]
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn old_maps_and_keys_channels_render_bit_identical() {
    let got = now();
    assert_eq!(got, BEFORE, "renders changed: {got:?}");
}

#[test]
fn hashes_are_stable_within_a_build() {
    assert_eq!(now(), now());
    let _ = COUNT;
}

// ------------------------------------------------------------------ measuring

fn rms_db(x: &[f32]) -> f32 {
    let p = x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64;
    (10.0 * p.max(1e-24).log10()) as f32
}

/// Goertzel power of `f` in `x`, dB.
fn tone_db(x: &[f32], f: f32) -> f32 {
    let w = std::f32::consts::TAU * f / SR as f32;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0f64, 0f64);
    for &v in x {
        let s = v as f64 + c as f64 * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    let p = (s1 * s1 + s2 * s2 - c as f64 * s1 * s2).max(0.0) / (x.len() * x.len()) as f64;
    (10.0 * p.max(1e-30).log10()) as f32
}

/// The spectral centroid of `x` over the harmonics of `f0` (Hz).
fn centroid(x: &[f32], f0: f32) -> f32 {
    let (mut num, mut den) = (0f64, 0f64);
    let mut h = 1;
    while f0 * h as f32 <= 16_000.0 {
        let f = f0 * h as f32;
        let p = 10f64.powf(tone_db(x, f) as f64 / 10.0);
        num += p * f as f64;
        den += p;
        h += 1;
    }
    (num / den.max(1e-30)) as f32
}

/// Frequency from rising zero crossings.
fn freq(x: &[f32]) -> f32 {
    let mut first = None;
    let mut last = 0;
    let mut n = 0;
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            if first.is_none() {
                first = Some(i);
            } else {
                n += 1;
            }
            last = i;
        }
    }
    match first {
        Some(f) if n > 0 => n as f32 * SR as f32 / (last - f) as f32,
        _ => 0.0,
    }
}

fn one(
    map: &str,
    sources: Vec<(u64, Arc<Audio>)>,
    face: &[(usize, f32)],
    events: &[(usize, InstMsg)],
    frames: usize,
) -> (Vec<f32>, Vec<f32>) {
    let src: HashMap<u64, Arc<Audio>> = sources.into_iter().collect();
    let (bank, info) = multi::build(map, |id| src.get(&id).cloned()).unwrap().unwrap();
    let mut c = chop(&vals(face), ChopData::from_multi(None, bank, info));
    run(&mut c, events, frames, 128)
}

/// A harmonic tone on `f0` whose harmonics fall `tilt` dB per octave, `secs` long, as loud as
/// a sine of peak `level`.
fn harmonic(f0: f32, tilt: f32, level: f32, secs: f32) -> Arc<Audio> {
    let mut parts = vec![];
    let mut h = 1;
    while f0 * h as f32 <= 16_000.0 {
        parts.push((f0 * h as f32, 10f32.powf(tilt * (h as f32).log2() / 20.0)));
        h += 1;
    }
    // `level` is the RMS of a sine of that peak; Schroeder phases keep the peaks low
    let norm: f32 = parts.iter().map(|p| p.1 * p.1).sum::<f32>().sqrt();
    let k = parts.len() as f32;
    let n = (secs * SR as f32) as usize;
    let d = (0..n)
        .flat_map(|i| {
            let t = i as f32 / SR as f32;
            let y: f32 = parts
                .iter()
                .enumerate()
                .map(|(m, &(f, a))| a * (std::f32::consts::TAU * f * t + std::f32::consts::PI * (m * m) as f32 / k).sin())
                .sum::<f32>()
                * level
                / norm;
            [y, y * 0.9]
        })
        .collect();
    let a = Audio::from_stereo(d, SR, 2);
    assert!(a.content().iter().all(|x| x.abs() < 1.0), "no clipping in the 16-bit copy");
    Arc::new(a)
}

// ------------------------------------------------------------------ Velocity Morph

/// Three velocity layers of one note: soft (dark, quiet), medium, hard (bright, loud).
const LAYERED: &str = "<global> amp_veltrack=0 lokey=40 hikey=80 pitch_keycenter=57
<region> sample=src1 lovel=1 hivel=42
<region> sample=src2 lovel=43 hivel=84
<region> sample=src3 lovel=85 hivel=127
";

fn layered() -> Vec<(u64, Arc<Audio>)> {
    vec![(1, harmonic(220.0, -14.0, 0.04, 1.0)), (2, harmonic(220.0, -9.0, 0.13, 1.0)), (3, harmonic(220.0, -4.0, 0.4, 1.0))]
}

/// An auto-sampled map's layout: takes recorded at velocities 42, 85 and 127, each layer
/// crossfading into the next.
const CROSSFADED: &str = "<global> amp_veltrack=0
<group> lokey=40 hikey=80 pitch_keycenter=57
<region> sample=src1 lovel=1 hivel=85 xfout_lovel=42 xfout_hivel=85
<region> sample=src2 lovel=42 hivel=127 xfin_lovel=42 xfin_hivel=85 xfout_lovel=85 xfout_hivel=127
<region> sample=src3 lovel=85 hivel=127 xfin_lovel=85 xfin_hivel=127
";

/// Level (dB) and centroid (Hz) of key 57 at every velocity.
fn sweep(morph: f32) -> Vec<(f32, f32)> {
    sweep_map(LAYERED, morph)
}

fn sweep_map(map: &str, morph: f32) -> Vec<(f32, f32)> {
    let src: HashMap<u64, Arc<Audio>> = layered().into_iter().collect();
    let (bank, info) = multi::build(map, |id| src.get(&id).cloned()).unwrap().unwrap();
    let d = ChopData::from_multi(None, bank, info);
    let mut c = chop(&vals(&[(cp::MORPH, morph)]), d);
    let mut out = vec![];
    for v in 1..=127u8 {
        let (l, _) = run(&mut c, &[(0, on(57, v as f32 / 127.0, v as i32)), (4000, off(57, v as i32))], 12_000, 128);
        let s = &l[1200..3600];
        out.push((rms_db(s), centroid(s, 220.0)));
    }
    out
}

#[test]
fn velocity_morph_blends_the_layers_smoothly() {
    let plain = sweep(0.0);
    let morph = sweep(100.0);
    // without Morph each layer is flat and the layers jump
    for b in [42usize, 84] {
        let jump = plain[b].0 - plain[b - 1].0;
        assert!(jump > 4.0, "a layer boundary jumps without Morph: {jump} dB at {b}");
    }
    // with it, level and brightness rise across all 127 velocities: no step over 1 dB, the
    // centroid never jumps back and moves at the boundaries no more than a fifth of before
    for v in 1..127usize {
        let (a, b) = (morph[v - 1], morph[v]);
        assert!((b.0 - a.0).abs() < 1.0, "level step {} dB at velocity {}", b.0 - a.0, v + 1);
        assert!(b.0 > a.0 - 0.05, "level falls at velocity {}: {} → {}", v + 1, a.0, b.0);
        assert!(b.1 > a.1 * 0.98, "centroid falls at velocity {}: {} → {}", v + 1, a.1, b.1);
    }
    for b in [42usize, 84] {
        let before = (plain[b].1 - plain[b - 1].1).abs();
        let after = (morph[b].1 - morph[b - 1].1).abs();
        assert!(after < before * 0.2, "centroid jump at {b}: {after} Hz with Morph, {before} Hz without");
    }
    // the top layer and each layer's softest note play as recorded
    for v in [1usize, 43, 85, 127] {
        assert!((morph[v - 1].0 - plain[v - 1].0).abs() < 0.01, "velocity {v}");
    }
    // half Morph goes half way
    let half = sweep(50.0);
    let (lo, hi) = (plain[41].0, morph[41].0);
    assert!(half[41].0 > lo + 0.3 * (hi - lo) && half[41].0 < lo + 0.7 * (hi - lo), "{lo} {} {hi}", half[41].0);
}

#[test]
fn velocity_morph_plays_an_auto_sampled_maps_crossfades_as_one_layer_blending_up() {
    let morph = sweep_map(CROSSFADED, 100.0);
    let plain = sweep_map(CROSSFADED, 0.0);
    for v in 1..127usize {
        let (a, b) = (morph[v - 1], morph[v]);
        assert!((b.0 - a.0).abs() < 1.0, "level step {} dB at velocity {}", b.0 - a.0, v + 1);
        assert!(b.0 > a.0 - 0.05, "level falls at velocity {}", v + 1);
        assert!(b.1 > a.1 * 0.98, "centroid falls at velocity {}: {} → {}", v + 1, a.1, b.1);
    }
    // the recorded velocities play their takes as recorded, Morph or not
    for v in [42usize, 85, 127] {
        assert!((morph[v - 1].0 - plain[v - 1].0).abs() < 0.05, "velocity {v}: {} vs {}", morph[v - 1].0, plain[v - 1].0);
        assert!((morph[v - 1].1 / plain[v - 1].1 - 1.0).abs() < 0.01, "velocity {v}");
    }
    // half way through a crossfade the morphed note is near the louder take's level
    assert!(morph[83].0 > plain[84].0 - 1.0, "{} vs {}", morph[83].0, plain[84].0);
}

#[test]
fn morph_without_measured_layers_or_at_zero_changes_nothing() {
    // the same map as a bank never analysed (as a Keys channel builds it) plays exactly the same
    // at Morph 0 and at 100, and the analysed one at Morph 0 does too
    let src: HashMap<u64, Arc<Audio>> = layered().into_iter().collect();
    let render = |analysed: bool, morph: f32| {
        let (bank, info) = multi::build(LAYERED, |id| src.get(&id).cloned()).unwrap().unwrap();
        let bank = if analysed {
            bank
        } else {
            let text = LAYERED.replace("sample=src", "sample=s");
            let samples =
                (1..=3).map(|i| (["s1", "s2", "s3"][i - 1], Audio::from_stereo(src[&(i as u64)].content().to_vec(), SR, 2))).collect();
            bank_from(&text, samples).unwrap()
        };
        assert_eq!(bank.has_morph(), analysed);
        let mut c = chop(&vals(&[(cp::MORPH, morph)]), ChopData::from_multi(None, bank, info));
        let ev: Vec<(usize, InstMsg)> = (0..12)
            .flat_map(|i| [(i * 3000, on(50 + i as u8, 0.1 + 0.07 * i as f32, i as i32)), (i * 3000 + 2500, off(50 + i as u8, i as i32))])
            .collect();
        let (l, r) = run(&mut c, &ev, 40_000, 128);
        fnv(&l, &r)
    };
    let base = render(true, 0.0);
    assert_eq!(render(false, 0.0), base);
    assert_eq!(render(false, 100.0), base);
    assert_ne!(render(true, 100.0), base, "Morph does something on a measured map");
}

#[test]
fn morph_pairs_each_zone_with_the_next_louder_layer_on_its_keys() {
    let src: HashMap<u64, Arc<Audio>> = [
        (1u64, harmonic(220.0, -12.0, 0.1, 0.5)),
        (2, harmonic(220.0, -12.0, 0.1, 0.5)),
        (3, harmonic(220.0, -6.0, 0.3, 0.5)),
        (4, harmonic(220.0, -6.0, 0.3, 0.5)),
        (5, harmonic(440.0, -3.0, 0.3, 0.5)),
        (6, harmonic(220.0, -6.0, 0.3, 0.5)),
    ]
    .into_iter()
    .collect();
    // soft layer: two round robins over keys 40..80; loud: two round robins over 40..59, one
    // zone over 60..80; a keyswitched articulation's loud zone that the soft one must not take;
    // a soft zone that crossfades out by velocity (the map blends it, Morph leaves it alone)
    let map = "<global> sw_lokey=c1 sw_hikey=d1 sw_default=c1
<group> sw_last=c1 seq_length=2 lovel=1 hivel=63
<region> sample=src1 lokey=40 hikey=80 seq_position=1
<region> sample=src2 lokey=40 hikey=80 seq_position=2
<group> sw_last=c1 seq_length=2 lovel=64
<region> sample=src3 lokey=40 hikey=59 seq_position=1
<region> sample=src4 lokey=40 hikey=59 seq_position=2
<region> sample=src5 lokey=60 hikey=80 seq_length=1
<group> sw_last=d1 lovel=30
<region> sample=src6 lokey=40 hikey=80
<group> sw_last=d1 lovel=1 hivel=29 xfout_lovel=20 xfout_hivel=29
<region> sample=src1 lokey=40 hikey=80
";
    let (bank, _) = multi::build(map, |id| src.get(&id).cloned()).unwrap().unwrap();
    let p = |z: u16, k: u8| bank.morph(z, k).map(|r| r.partner);
    assert_eq!((p(0, 45), p(1, 45)), (Some(2), Some(3)), "the same round-robin slot");
    assert_eq!((p(0, 70), p(1, 70)), (Some(4), Some(4)), "one louder zone for both slots");
    assert_eq!(p(0, 90), None);
    assert_eq!((p(2, 45), p(4, 70), p(5, 50)), (None, None, None), "nothing louder");
    assert_eq!(p(6, 50), Some(5), "a velocity crossfade morphs into the layer it fades to");
    let r = bank.morph(0, 70).unwrap();
    let opening = |id: u64| rms_db(&src[&id].content()[..(0.2 * SR as f32) as usize * 2]);
    assert!((r.level_db - (opening(5) - opening(1))).abs() < 0.3, "{} vs {}", r.level_db, opening(5) - opening(1));
    // the brighter layer: the top band comes up
    assert!(r.eq[5] > 3.0, "{:?}", r.eq);
}

// ------------------------------------------------------------------ live CCs

fn steady(f: f32, amp: f32) -> Arc<Audio> {
    audio(&[(f, amp)], 2.0, 0.0)
}

/// The largest change in dB between one sample's period-long RMS and the next, where the
/// signal is above −70 dB.
fn max_step_db(x: &[f32], period: usize) -> f32 {
    let mut sum: f64 = x[..period].iter().map(|v| (*v as f64).powi(2)).sum();
    let mut prev = (10.0 * (sum / period as f64).max(1e-24).log10()) as f32;
    let mut worst = 0f32;
    for i in period..x.len() {
        sum += (x[i] as f64).powi(2) - (x[i - period] as f64).powi(2);
        let now = (10.0 * (sum.max(0.0) / period as f64).max(1e-24).log10()) as f32;
        if now > -70.0 && prev > -70.0 {
            worst = worst.max((now - prev).abs());
        }
        prev = now;
    }
    worst
}

#[test]
fn a_live_cc_moves_the_cutoff_of_a_sounding_note_without_steps() {
    let map = "<region> sample=src1 key=69 amp_veltrack=0 fil_type=lpf_2p cutoff=200 cutoff_oncc74=4800 loop_mode=loop_continuous loop_start=0 loop_end=95999";
    let ev = [
        (0, on(69, 1.0, 1)),
        (14_400, InstMsg::Control { cc: 74, value: 1.0 }),
        (28_800, InstMsg::Control { cc: 74, value: 0.25 }),
        (43_200, InstMsg::Control { cc: 20, value: 1.0 }),
    ];
    let (l, _) = one(map, vec![(1, steady(1000.0, 0.5))], &[], &ev, 57_600);
    let before = rms_db(&l[9600..14_400]);
    let open = rms_db(&l[24_000..28_800]);
    let quarter = rms_db(&l[38_400..43_200]);
    // 200 Hz: 1 kHz is ~28 dB down; 3.2 kHz: through; 400 Hz: ~16 dB down
    assert!(open - before > 20.0, "the cutoff opened: {before} → {open}");
    assert!(quarter < open - 8.0 && quarter > before + 6.0, "{before} {quarter} {open}");
    // a CC the map does not use changes nothing
    assert!((rms_db(&l[48_000..57_600]) - quarter).abs() < 0.05);
    let step = max_step_db(&l[4800..], 48);
    assert!(step < 0.5, "a step of {step} dB in one sample");
}

#[test]
fn live_ccs_move_level_pan_and_pitch_while_the_note_sounds() {
    // the mod wheel fades a layer in from silence; CC 20 adds 12 dB; CC 10 pans; CC 2 bends an octave
    let map = "<region> sample=src1 key=69 amp_veltrack=0 amplitude_oncc1=100 volume_oncc20=12 pan_oncc10=200 pan_curvecc10=1 \
               set_cc10=64 pitch_oncc2=1200 loop_mode=loop_continuous loop_start=0 loop_end=95999";
    let map = map.replace(" set_cc10=64", "").replace("<region>", "<control> set_cc10=64\n<region>");
    let ev = [
        (0, on(69, 1.0, 1)),
        (9600, InstMsg::Control { cc: 1, value: 1.0 }),
        (19_200, InstMsg::Control { cc: 20, value: 1.0 }),
        (28_800, InstMsg::Control { cc: 10, value: 1.0 }),
        (38_400, InstMsg::Control { cc: 2, value: 1.0 }),
    ];
    let (l, r) = one(&map, vec![(1, steady(440.0, 0.5))], &[], &ev, 52_800);
    assert!(rms_db(&l[2400..9600]) < -100.0, "silent until the wheel moves");
    let wheel = rms_db(&l[14_400..19_200]);
    assert!(wheel > -40.0, "{wheel}");
    let up = rms_db(&l[24_000..28_800]);
    assert!((up - wheel - 12.0).abs() < 0.3, "+12 dB: {wheel} → {up}");
    // centre to hard right: the left side falls away
    assert!(rms_db(&l[33_600..38_400]) < rms_db(&r[33_600..38_400]) - 30.0);
    assert!((freq(&r[24_000..28_800]) - 440.0).abs() < 2.0);
    assert!((freq(&r[43_200..52_800]) - 880.0).abs() < 4.0, "{}", freq(&r[43_200..52_800]));
    assert!(max_step_db(&r[12_000..], 109) < 0.5, "no steps");
}

#[test]
fn a_cc_sets_the_envelope_of_the_notes_that_start_after_it() {
    let map = "<region> sample=src1 key=69 amp_veltrack=0 ampeg_release=0.05 ampeg_release_oncc72=1.0";
    let tail = |cc: Option<f32>| {
        let mut ev = vec![(1000, on(69, 1.0, 1)), (6000, off(69, 1))];
        if let Some(v) = cc {
            ev.push((0, InstMsg::Control { cc: 72, value: v }));
        }
        let (l, _) = one(map, vec![(1, steady(440.0, 0.5))], &[], &ev, 48_000);
        rms_db(&l[6000 + 9600..6000 + 14_400])
    };
    assert!(tail(None) < -100.0);
    assert!(tail(Some(1.0)) > -40.0, "a 1 s release: {}", tail(Some(1.0)));
}

// ------------------------------------------------------------------ filter and envelopes

fn two_tones() -> Arc<Audio> {
    audio(&[(200.0, 0.3), (1000.0, 0.3), (5000.0, 0.3)], 1.0, 0.0)
}

/// dB of 200 Hz, 1 kHz and 5 kHz through `ops` (key 69, the recording's own pitch).
fn through(ops: &str) -> [f32; 3] {
    let map = format!("<region> sample=src1 key=69 amp_veltrack=0 {ops}");
    let (l, _) = one(&map, vec![(1, two_tones())], &[], &[(0, on(69, 1.0, 1))], 24_000);
    let s = &l[4800..24_000];
    [tone_db(s, 200.0), tone_db(s, 1000.0), tone_db(s, 5000.0)]
}

#[test]
fn filter_types_cut_where_they_should() {
    let dry = through("");
    let d = |ops: &str| {
        let w = through(ops);
        [w[0] - dry[0], w[1] - dry[1], w[2] - dry[2]]
    };
    let lp2 = d("cutoff=1000 fil_type=lpf_2p");
    assert!(lp2[0] > -1.0 && lp2[2] < -24.0, "lpf_2p {lp2:?}");
    let lp1 = d("cutoff=1000 fil_type=lpf_1p");
    assert!(lp1[0] > -1.0 && lp1[2] < -10.0 && lp1[2] > -20.0, "lpf_1p {lp1:?}");
    let hp2 = d("cutoff=1000 fil_type=hpf_2p");
    assert!(hp2[2] > -1.0 && hp2[0] < -24.0, "hpf_2p {hp2:?}");
    let hp1 = d("cutoff=1000 fil_type=hpf_1p");
    assert!(hp1[2] > -1.0 && hp1[0] < -10.0 && hp1[0] > -20.0, "hpf_1p {hp1:?}");
    let bp2 = d("cutoff=1000 fil_type=bpf_2p");
    assert!(bp2[1] > -1.5 && bp2[0] < -10.0 && bp2[2] < -10.0, "bpf_2p {bp2:?}");
    let bp1 = d("cutoff=1000 fil_type=bpf_1p");
    assert!(bp1[1] > bp1[0] + 6.0 && bp1[1] > bp1[2] + 6.0, "bpf_1p {bp1:?}");
    let br = d("cutoff=1000 fil_type=brf_2p");
    assert!(br[1] < -20.0 && br[0] > -1.5 && br[2] > -1.5, "brf_2p {br:?}");
    // resonance: a 12 dB peak at the cutoff
    let res = d("cutoff=1000 fil_type=lpf_2p resonance=12");
    assert!((res[1] - lp2[1] - 12.0).abs() < 1.5, "{res:?} vs {lp2:?}");
}

#[test]
fn the_cutoff_follows_key_velocity_and_the_filter_envelope() {
    let src = || vec![(1, steady(2000.0, 0.5))];
    let level = |map: &str, key: u8, vel: f32, from: usize, to: usize| {
        let (l, _) = one(map, src(), &[], &[(0, on(key, vel, 1))], to);
        rms_db(&l[from..to])
    };
    let kt = "<region> sample=src1 pitch_keytrack=0 pitch_keycenter=60 amp_veltrack=0 cutoff=500 fil_keytrack=100 fil_keycenter=60";
    assert!(level(kt, 72, 1.0, 4800, 14_400) > level(kt, 60, 1.0, 4800, 14_400) + 9.0, "an octave up doubles the cutoff");
    let vt = "<region> sample=src1 pitch_keytrack=0 amp_veltrack=0 cutoff=500 fil_veltrack=2400";
    assert!(level(vt, 60, 1.0, 4800, 14_400) > level(vt, 60, 0.05, 4800, 14_400) + 15.0, "harder is brighter");
    let eg = "<region> sample=src1 pitch_keytrack=0 amp_veltrack=0 cutoff=200 fileg_depth=4800 fileg_decay=0.4 fileg_sustain=0";
    let (l, _) = one(eg, src(), &[], &[(0, on(60, 1.0, 1))], 48_000);
    let (early, late) = (rms_db(&l[240..1680]), rms_db(&l[28_800..43_200]));
    assert!(early > late + 20.0, "the envelope closes the filter: {early} → {late}");
    // fileg_vel2depth: a soft note opens it less
    let v2 = "<region> sample=src1 pitch_keytrack=0 amp_veltrack=0 cutoff=200 fileg_vel2depth=4800 fileg_sustain=100";
    assert!(level(v2, 60, 1.0, 4800, 14_400) > level(v2, 60, 0.1, 4800, 14_400) + 15.0);
}

#[test]
fn the_pitch_envelope_bends_the_note() {
    let map = "<region> sample=src1 key=69 amp_veltrack=0 pitcheg_depth=1200 pitcheg_hold=0.1 pitcheg_decay=0.2 pitcheg_sustain=0";
    let (l, _) = one(map, vec![(1, steady(440.0, 0.5))], &[], &[(0, on(69, 1.0, 1))], 36_000);
    assert!((freq(&l[100..4700]) - 880.0).abs() < 5.0, "an octave up while the envelope holds: {}", freq(&l[100..4700]));
    assert!((freq(&l[19_200..33_600]) - 440.0).abs() < 2.0, "back to the note: {}", freq(&l[19_200..33_600]));
    let mid = freq(&l[8400..10_000]);
    assert!(mid > 460.0 && mid < 860.0, "it glides: {mid}");
}

#[test]
fn keys_channels_play_the_new_opcodes_too() {
    let plain = "<region> sample=src3 lokey=0 hikey=127 pitch_keycenter=60 amp_veltrack=0";
    let dark = format!("{plain} cutoff=300");
    let level = |map: &str| {
        let notes = vec![Note { v: 1.0, ..Note::new(CH, 0.0, 2.0, Some(60)) }];
        let e = Engine::new(keys_project(notes), Arc::new(NoPlugins));
        e.set_keys_bank(DEFAULT_INSTRUMENT, Some(keys_bank(map)));
        let out = e.render(0.0, 2.0, 0.0, SR).unwrap();
        let l: Vec<f32> = out.as_chunks::<2>().0.iter().map(|f| f[0]).collect();
        let s = &l[4800..14_400];
        (tone_db(s, 261.6), tone_db(s, 1046.5))
    };
    let (a, b) = (level(plain), level(&dark));
    assert!((a.0 - b.0).abs() < 3.0 && b.1 < a.1 - 12.0, "{a:?} {b:?}");
}

#[test]
fn the_new_sound_does_not_depend_on_the_block_size() {
    let map = "<region> sample=src1 key=69 fil_type=lpf_2p cutoff=300 resonance=18 fileg_decay=0.3 fileg_depth=3600 \
               pitcheg_decay=0.1 pitcheg_depth=300 cutoff_oncc74=2400 pan_oncc10=80 loop_mode=loop_continuous loop_start=0 loop_end=95999";
    let ev = [
        (5, on(69, 0.8, 1)),
        (7000, InstMsg::Control { cc: 74, value: 0.8 }),
        (9001, InstMsg::Control { cc: 10, value: 1.0 }),
        (20_000, off(69, 1)),
    ];
    let render = |bs: usize| {
        let src: HashMap<u64, Arc<Audio>> = [(1u64, two_tones())].into_iter().collect();
        let (bank, info) = multi::build(map, |id| src.get(&id).cloned()).unwrap().unwrap();
        let mut c = chop(&vals(&[]), ChopData::from_multi(None, bank, info));
        run(&mut c, &ev, 30_000, bs)
    };
    let (a, b, c) = (render(128), render(37), render(1000));
    assert!(a.0.iter().any(|x| x.abs() > 1e-3));
    assert_eq!(fnv(&a.0, &a.1), fnv(&b.0, &b.1));
    assert_eq!(fnv(&a.0, &a.1), fnv(&c.0, &c.1));
}
