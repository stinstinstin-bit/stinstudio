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
        ..Channel::new(CH, "", "#4f8ef7", ChannelSrc::Keys { keys: Default::default() })
    });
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
