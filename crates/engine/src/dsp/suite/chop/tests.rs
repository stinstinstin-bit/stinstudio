//! Chop's tests: the suite's common checks (table, presets, extremes, fuzz, mode switches,
//! determinism, block sizes, sample rates), Classic's bit-identity with the existing sampler,
//! and the design's DSP checks (§10: Tape and Hold pitch, Hold length, choke, Legato, Thru,
//! roll period, Loop's bar lock, Key fit, Scatter, Pre-verb, slicing, data checks).

use std::sync::Arc;

use super::analysis::{self, Hit, Preverb, Scatter, SliceBy};
use super::data::{ChopData, SliceDef};
use super::params::{self as pr, COUNT};
use super::presets::PRESETS;
use super::*;
use crate::dsp::suite::kit::{check_table, preset_values, to_normalized};
use crate::dsp::suite::testkit::*;
use crate::model::SamplerState;
use crate::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};
use crate::sources::Audio;
use crate::synth::{Dest, VoicePool};

const MODES_BUILT: [usize; 4] = [pr::MODE_SLICE, pr::MODE_CLASSIC, pr::MODE_LOOP, pr::MODE_VOCAL];

fn defaults() -> Vec<f32> {
    let mut v = vec![0f32; COUNT];
    kit::defaults_into(pr::params(), &mut v);
    v
}

fn with(pairs: &[(usize, f32)]) -> Vec<f32> {
    let mut v = defaults();
    for &(i, x) in pairs {
        v[i] = x;
    }
    v
}

/// A voice-like tone (fundamental and three harmonics) at MIDI `m`, `secs` long, 8 ms fades.
fn tone_into(out: &mut Vec<f32>, m: f32, secs: f32, sr: u32, amp: f32) {
    let f = crate::synth::mtof(m);
    let n = (secs * sr as f32) as usize;
    let fade = (0.008 * sr as f32) as usize;
    for i in 0..n {
        let t = i as f32 / sr as f32;
        let w = std::f32::consts::TAU * f * t;
        let x = w.sin() + 0.3 * (2.0 * w).sin() + 0.15 * (3.0 * w).sin() + 0.08 * (4.0 * w).sin();
        let g = (i.min(n - 1 - i) as f32 / fade as f32).min(1.0);
        let y = x * g * amp * 0.6;
        out.push(y);
        out.push(y);
    }
}

fn silence_into(out: &mut Vec<f32>, secs: f32, sr: u32) {
    out.extend(std::iter::repeat_n(0.0, 2 * (secs * sr as f32) as usize));
}

/// Six sung notes with short gaps, sliced at each note.
fn vox_audio(sr: u32) -> (Arc<Audio>, Vec<usize>) {
    let mut d = vec![];
    let mut pts = vec![];
    for &m in &[57.0, 60.0, 64.0, 67.0, 62.0, 69.0] {
        pts.push(d.len() / 2);
        tone_into(&mut d, m, 0.2, sr, 0.8);
        silence_into(&mut d, 0.04, sr);
    }
    (Arc::new(Audio::from_stereo(d, sr, 2)), pts)
}

fn vox(sr: u32) -> ChopData {
    let (a, pts) = vox_audio(sr);
    let mut d = analysis::analyze(a, &SliceBy::Manual(pts), 0.0);
    for (i, s) in d.slices.iter_mut().enumerate() {
        s.word_end = i % 2 == 1;
    }
    d.check().unwrap();
    d
}

/// One long tone at MIDI `m` (a pure sine when `pure`), one slice.
fn single(m: f32, secs: f32, sr: u32, pure: bool) -> ChopData {
    let mut d = vec![];
    if pure {
        let f = crate::synth::mtof(m);
        let n = (secs * sr as f32) as usize;
        for i in 0..n {
            let g = (i.min(n - 1 - i) as f32 / (0.01 * sr as f32)).min(1.0);
            let y = (std::f32::consts::TAU * f * i as f32 / sr as f32).sin() * 0.5 * g;
            d.push(y);
            d.push(y);
        }
    } else {
        tone_into(&mut d, m, secs, sr, 0.8);
    }
    let a = Arc::new(Audio::from_stereo(d, sr, 2));
    let d = analysis::analyze(a, &SliceBy::Manual(vec![]), 0.0);
    d.check().unwrap();
    d
}

/// A one-bar drum loop (4 beats at the test tempo).
fn drums(sr: u32) -> ChopData {
    let n = (4.0 * 60.0 / BPM * sr as f64) as usize;
    let m = beat_loop(sr as f32, n);
    let d: Vec<f32> = m.iter().flat_map(|&x| [x, x]).collect();
    let a = Arc::new(Audio::from_stereo(d, sr, 2));
    let d = analysis::analyze(a, &SliceBy::Transient(0.5), 4.0);
    d.check().unwrap();
    d
}

fn classic_data(sr: u32, s: &SamplerState, slices: &[f32]) -> ChopData {
    let (a, _) = vox_audio(sr);
    ChopData::from_sampler(a, s, slices, 60, None)
}

fn make(v: &[f32], d: ChopData, sr: f32) -> Chop {
    let mut c = Chop::new();
    c.set_values(v);
    c.set_data(d);
    c.prepare(sr, 2048);
    c
}

/// Renders with the song at `bpm`, applying `changes` (frame, row, value) at the block they
/// fall in.
#[allow(clippy::too_many_arguments)]
fn run(
    c: &mut Chop,
    events: &[(usize, InstMsg)],
    frames: usize,
    bs: usize,
    sr: f32,
    bpm: f64,
    changes: &[(usize, usize, f32)],
) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0; frames];
    let mut r = vec![0.0; frames];
    let mut evs = events.to_vec();
    evs.sort_by_key(|e| e.0);
    let mut buf: Vec<InstEvent> = Vec::new();
    let (mut at, mut k, mut ci) = (0, 0, 0);
    while at < frames {
        let end = (at + bs).min(frames);
        while ci < changes.len() && changes[ci].0 < end {
            let (_, row, x) = changes[ci];
            c.set_plugin_param(row as u32, to_normalized(&pr::params()[row], x));
            ci += 1;
        }
        buf.clear();
        while k < evs.len() && evs[k].0 < end {
            buf.push(InstEvent { offset: (evs[k].0.max(at) - at) as u32, msg: evs[k].1 });
            k += 1;
        }
        let beat = at as f64 / sr as f64 * bpm / 60.0;
        let ctx = ProcessCtx { sample_rate: sr, bpm, beat, playing: true };
        c.process(&buf, &mut l[at..end], &mut r[at..end], &ctx);
        at = end;
    }
    (l, r)
}

fn render(c: &mut Chop, events: &[(usize, InstMsg)], frames: usize, bs: usize, sr: f32) -> (Vec<f32>, Vec<f32>) {
    run(c, events, frames, bs, sr, BPM, &[])
}

/// A phrase over the slices: notes on keys 36.., overlapping, then released.
fn phrase(sr: f32) -> Vec<(usize, InstMsg)> {
    let s = |t: f32| (t * sr) as usize;
    let mut e = vec![];
    for (i, k) in [36u8, 38, 37, 40, 39, 41].iter().enumerate() {
        let t = 0.12 * i as f32;
        e.push((s(t), note_on(*k, 0.6 + 0.07 * i as f32, i as i32 + 1)));
        e.push((s(t + 0.16), note_off(*k, i as i32 + 1)));
    }
    e.push((s(0.75), note_on(60, 0.9, 20)));
    e.push((s(0.95), note_off(60, 20)));
    e.push((s(0.8), note_on(96, 0.9, 21)));
    e.push((s(0.9), note_off(96, 21)));
    e
}

fn data_for(mode: usize, sr: u32) -> ChopData {
    match mode {
        pr::MODE_LOOP => drums(sr),
        pr::MODE_CLASSIC | pr::MODE_MULTI => classic_data(sr, &SamplerState::default(), &[]),
        _ => vox(sr),
    }
}

/// Frequency from the interpolated upward zero crossings.
fn freq_of(s: &[f32], sr: f32) -> f64 {
    let mut c = vec![];
    for i in 1..s.len() {
        if s[i - 1] < 0.0 && s[i] >= 0.0 {
            c.push((i - 1) as f64 + (-s[i - 1] / (s[i] - s[i - 1])) as f64);
        }
    }
    (c.len() - 1) as f64 * sr as f64 / (c[c.len() - 1] - c[0])
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}

fn sane(l: &[f32], r: &[f32], what: &str) {
    assert!(all_finite(l) && all_finite(r), "{what}: non-finite");
    let p = peak(l).max(peak(r));
    assert!(p < 3.2, "{what}: peak {p}");
}

// ------------------------------------------------------------------ the table and presets

#[test]
fn the_table_is_valid_and_the_face_comes_first() {
    check_table(pr::params()).unwrap();
    assert_eq!(pr::params().len(), COUNT);
    let face: Vec<&str> = pr::params()[..8].iter().map(|d| d.id).collect();
    assert_eq!(face, ["start", "slice_by", "pitch", "formant", "play", "roll", "snap", "era"]);
    for (i, id) in pr::NAMED {
        assert_eq!(pr::params()[i].id, id);
    }
    for (i, id) in [(pr::SRC_KEY_ROW, "src_key"), (pr::SONG_KEY_ROW, "song_key"), (pr::KIND_ROW, "kind"), (pr::INTERP_ROW, "interp")] {
        assert_eq!(pr::params()[i].id, id);
    }
    assert_eq!(pr::params()[pr::MODE].options.map(|o| o.len()), Some(5));
}

#[test]
fn every_preset_loads_and_renders_clean() {
    let sr = 48_000.0;
    assert!(PRESETS.iter().filter(|p| p.start_here).count() >= 20);
    for p in PRESETS {
        let mut v = vec![0f32; COUNT];
        preset_values(pr::params(), p, &mut v).unwrap_or_else(|e| panic!("{}: {e}", p.name));
        let mode = kit::choice(v[pr::MODE], 5);
        let mut c = make(&v, data_for(mode, sr as u32), sr);
        let (l, r) = render(&mut c, &phrase(sr), 60_000, 256, sr);
        sane(&l, &r, p.name);
        assert!(rms(&l) > 1e-4, "{}: silent", p.name);
        // nothing jumps: the largest step stays near what the material itself has
        assert!(click_score(&l) < 0.6, "{}: click {}", p.name, click_score(&l));
    }
}

#[test]
fn every_row_at_its_extremes_renders_finite_and_bounded() {
    let sr = 48_000.0;
    for (row, x) in extremes(pr::params()) {
        let v = with(&[(row, x)]);
        let mut c = make(&v, vox(sr as u32), sr);
        let (l, r) = render(&mut c, &phrase(sr), 40_000, 512, sr);
        sane(&l, &r, pr::params()[row].id);
    }
}

#[test]
fn random_settings_never_blow_up() {
    let sr = 48_000.0;
    let mut g = Lcg(99);
    let mut c = make(&defaults(), ChopData::default(), sr);
    // the same recording for every set (swapped back in each time, as the host would)
    let mut d = Some(vox(sr as u32));
    let mut v = vec![0f32; COUNT];
    let ev = vec![
        (0, note_on(36, 0.9, 1)),
        (300, note_on(39, 0.5, 2)),
        (900, note_on(60, 1.0, 3)),
        (1500, note_off(36, 1)),
        (1600, note_on(97, 1.0, 4)),
    ];
    for n in 0..2000 {
        random_values(pr::params(), &mut g, &mut v);
        c.set_values(&v);
        c.set_data(d.take().unwrap());
        let (l, r) = render(&mut c, &ev, 2048, 512, sr);
        assert!(all_finite(&l) && all_finite(&r), "set {n}");
        assert!(peak(&l).max(peak(&r)) <= 3.99, "set {n}");
        d = Some(c.set_data(ChopData::default()));
    }
}

// ------------------------------------------------------------------ switches, determinism

#[test]
fn mode_switches_mid_note_do_not_click() {
    let sr = 48_000.0;
    let at = 12_000;
    for &from in &MODES_BUILT {
        for &to in &MODES_BUILT {
            if from == to {
                continue;
            }
            let v = with(&[(pr::MODE, from as f32)]);
            let ev = [(100, note_on(38, 0.9, 1)), (100, note_on(60, 0.9, 2))];
            let mut a = make(&v, vox(sr as u32), sr);
            let (ref_l, _) = run(&mut a, &ev, 24_000, 256, sr, BPM, &[]);
            let mut b = make(&v, vox(sr as u32), sr);
            let (l, _) = run(&mut b, &ev, 24_000, 256, sr, BPM, &[(at, pr::MODE, to as f32)]);
            let refc = click_score(&ref_l[at - 4096..at + 4096]);
            let sw = click_score(&l[at - 4096..at + 4096]);
            assert!(sw <= refc * 1.5 + 2e-3, "{from} -> {to}: {sw} vs {refc}");
        }
    }
}

#[test]
fn era_play_and_tone_changes_do_not_click() {
    let sr = 48_000.0;
    let at = 9_000;
    for (row, x) in [
        (pr::ERA_ROW, 3.0),
        (pr::ERA_ROW, 1.0),
        (pr::TONE, -80.0),
        (pr::PITCH, 7.0),
        (pr::FORMANT, 5.0),
        (pr::GAIN, -20.0),
        (pr::PAN, 100.0),
        (pr::CUTOFF, 300.0),
    ] {
        let v = with(&[(pr::FILTER_ROW, 1.0)]);
        let ev = [(10, note_on(36, 0.9, 1))];
        let mut a = make(&v, single(57.0, 1.0, sr as u32, false), sr);
        let (ref_l, _) = run(&mut a, &ev, 20_000, 128, sr, BPM, &[]);
        let mut b = make(&v, single(57.0, 1.0, sr as u32, false), sr);
        let (l, _) = run(&mut b, &ev, 20_000, 128, sr, BPM, &[(at, row, x)]);
        // the new setting's own sound may be rougher (an 8-bit Era steps): compare with the
        // rougher of the two unswitched renders
        let mut n = make(&with(&[(pr::FILTER_ROW, 1.0), (row, x)]), single(57.0, 1.0, sr as u32, false), sr);
        let (new_l, _) = run(&mut n, &ev, 20_000, 128, sr, BPM, &[]);
        let refc = click_score(&ref_l[at - 2048..at + 4096]).max(click_score(&new_l[at - 2048..at + 4096]));
        let sw = click_score(&l[at - 2048..at + 4096]);
        assert!(sw <= refc * 1.6 + 2e-3, "row {}: {sw} vs {refc}", pr::params()[row].id);
    }
}

#[test]
fn same_input_twice_gives_the_same_output() {
    let sr = 48_000.0;
    for &m in &MODES_BUILT {
        let v = with(&[(pr::MODE, m as f32), (pr::VARY, 70.0), (pr::FORMANT, 3.0)]);
        let mut a = make(&v, data_for(m, 48_000), sr);
        let mut b = make(&v, data_for(m, 48_000), sr);
        let x = render(&mut a, &phrase(sr), 40_000, 256, sr);
        let y = render(&mut b, &phrase(sr), 40_000, 256, sr);
        assert_eq!(x, y, "mode {m}");
    }
}

#[test]
fn block_size_does_not_change_the_output() {
    let sr = 48_000.0;
    for &m in &MODES_BUILT {
        let v = with(&[
            (pr::MODE, m as f32),
            (pr::ROLL_ROW, 4.0),
            (pr::FILTER_ROW, 1.0),
            (pr::CUTOFF, 3000.0),
            (pr::LFO_CUT, 12.0),
            (pr::PITCH_MODE_ROW, 1.0),
            (pr::PITCH, 3.0),
        ]);
        let mut a = make(&v, data_for(m, 48_000), sr);
        let (rl, _) = render(&mut a, &phrase(sr), 40_000, 2048, sr);
        for &bs in &[16usize, 64, 128, 512, 1000] {
            let mut b = make(&v, data_for(m, 48_000), sr);
            let (l, _) = render(&mut b, &phrase(sr), 40_000, bs, sr);
            let d = max_diff(&l, &rl);
            assert!(d <= 1e-6, "mode {m} block {bs}: {d} (−120 dBFS is 1e-6)");
        }
    }
}

#[test]
fn every_rate_plays_every_mode() {
    for &sr in &RATES {
        for &m in &MODES_BUILT {
            let v = with(&[(pr::MODE, m as f32), (pr::FORMANT, 2.0)]);
            let mut c = make(&v, data_for(m, 48_000), sr);
            let n = (0.9 * sr) as usize;
            let (l, r) = render(&mut c, &phrase(sr), n, 512, sr);
            sane(&l, &r, "rate");
            assert!(rms(&l) > 1e-4, "mode {m} at {sr}: silent");
        }
        // Tape pitch is right at every rate (the recording stays at 48 kHz)
        let v = with(&[(pr::PITCH, 12.0)]);
        let mut c = make(&v, single(57.0, 1.0, 48_000, true), sr);
        let (l, _) = render(&mut c, &[(0, note_on(36, 1.0, 1))], (0.4 * sr) as usize, 512, sr);
        let f = freq_of(&l[(0.05 * sr) as usize..(0.35 * sr) as usize], sr);
        assert!(cents(f, 2.0 * crate::synth::mtof(57.0) as f64).abs() < 17.0, "{sr}: {f}");
    }
}

// ------------------------------------------------------------------ Classic: bit-identical

/// The existing sampler driven directly, the way a sampler channel plays it.
pub(super) fn direct(d: &ChopData, ci: usize, events: &[(usize, InstMsg)], frames: usize, bs: usize, sr: f32) -> Vec<f32> {
    let h = d.hosted.as_ref().unwrap();
    let mut pool = VoicePool::new(sr);
    let mut tracks = vec![(vec![0f32; bs], vec![0f32; bs])];
    let mut click = vec![0f32; bs];
    let mut dirty = [false];
    let mut out = vec![0f32; frames];
    let mut at = 0;
    let mut k = 0;
    let mut live: [Option<i32>; 128] = [None; 128];
    while at < frames {
        let end = (at + bs).min(frames);
        let mut p = at;
        loop {
            while k < events.len() && events[k].0.max(at) <= p {
                match events[k].1 {
                    InstMsg::NoteOn { key, vel, id, .. } => {
                        if pool.note_on(&h.chans[ci], ci, Dest::Track(0), key, vel) {
                            live[key as usize] = Some(id);
                        }
                    }
                    InstMsg::NoteOff { key, id } => {
                        if live[key as usize] == Some(id) {
                            live[key as usize] = None;
                            pool.note_off(&h.chans, h.chans[ci].id, key);
                        }
                    }
                    InstMsg::Control { cc: 64, value } => pool.sustain(&h.chans, value >= 0.5),
                    InstMsg::Bend(v) => pool.set_bend((v - 0.5) * 2.0 * crate::midi::BEND_RANGE),
                    _ => {}
                }
                k += 1;
            }
            if p >= end {
                break;
            }
            let q = events.get(k).map_or(end, |e| e.0.clamp(p, end));
            let q = if q == p { end } else { q };
            let n = q - p;
            tracks[0].0[..n].fill(0.0);
            tracks[0].1[..n].fill(0.0);
            pool.render(n, &mut tracks, &mut [], &mut click[..n], &h.chans, &mut dirty, BPM);
            out[p..q].copy_from_slice(&tracks[0].0[..n]);
            p = q;
        }
        at = end;
    }
    out
}

pub(super) fn classic_events(sr: f32) -> Vec<(usize, InstMsg)> {
    let s = |t: f32| (t * sr) as usize;
    vec![
        (s(0.0), note_on(60, 0.8, 1)),
        (s(0.05), note_on(64, 0.5, 2)),
        (s(0.1), InstMsg::Bend(0.7)),
        (s(0.2), InstMsg::Control { cc: 64, value: 1.0 }),
        (s(0.25), note_off(60, 1)),
        (s(0.3), InstMsg::Bend(0.5)),
        (s(0.35), note_on(67, 1.0, 3)),
        (s(0.45), InstMsg::Control { cc: 64, value: 0.0 }),
        (s(0.5), note_off(64, 2)),
        (s(0.6), note_off(67, 3)),
        (s(0.65), note_on(55, 0.9, 4)),
        (s(0.8), note_off(55, 4)),
    ]
}

#[test]
fn classic_is_bit_identical_to_the_existing_sampler() {
    let sr = 48_000.0;
    let tuned =
        SamplerState { semi: -3, fine: 12.0, env: true, attack: 0.02, release: 0.3, start: 0.1, reverse: true, ..SamplerState::default() };
    for (k, s) in [SamplerState::default(), tuned].iter().enumerate() {
        for &bs in &[64usize, 256, 1000] {
            let ev = classic_events(sr);
            let want = direct(&classic_data(48_000, s, &[]), 0, &ev, 48_000, bs, sr);
            let mut c = make(&with(&[(pr::MODE, pr::MODE_CLASSIC as f32)]), classic_data(48_000, s, &[]), sr);
            let (l, _) = render(&mut c, &ev, 48_000, bs, sr);
            assert!(rms(&want) > 1e-4);
            assert!(l == want, "state {k} block {bs}: differs by {}", max_diff(&l, &want));
        }
    }
}

#[test]
fn old_slice_channels_play_bit_identical_in_slice_mode() {
    let sr = 48_000.0;
    let cuts = [0.0, 0.2, 0.45, 0.7];
    let ev = vec![
        (0, note_on(60, 0.8, 1)),
        (6000, note_off(60, 1)),
        (8000, note_on(61, 0.9, 2)),
        (20000, note_on(63, 0.7, 3)),
        (30000, note_off(61, 2)),
    ];
    let want = direct(&classic_data(48_000, &SamplerState::default(), &cuts), 1, &ev, 40_000, 256, sr);
    let mut c = make(&defaults(), classic_data(48_000, &SamplerState::default(), &cuts), sr);
    let (l, _) = render(&mut c, &ev, 40_000, 256, sr);
    assert!(rms(&want) > 1e-4);
    assert!(l == want, "differs by {}", max_diff(&l, &want));
    // the old slices are also Chop's slice table
    assert_eq!(c.data().slices.len(), 4);
}

#[test]
fn classic_face_moves_the_sampler_only_away_from_neutral() {
    let sr = 48_000.0;
    let ev = [(0, note_on(60, 0.8, 1))];
    let mut a = make(&with(&[(pr::MODE, 2.0)]), classic_data(48_000, &SamplerState::default(), &[]), sr);
    let (base, _) = render(&mut a, &ev, 12_000, 256, sr);
    let mut b = make(&with(&[(pr::MODE, 2.0), (pr::PITCH, 12.0)]), classic_data(48_000, &SamplerState::default(), &[]), sr);
    let (up, _) = render(&mut b, &ev, 12_000, 256, sr);
    assert!(max_diff(&base, &up) > 0.01);
    let f0 = freq_of(&base[500..8000], sr);
    let f1 = freq_of(&up[500..4000], sr);
    assert!(cents(f1, 2.0 * f0).abs() < 17.0, "{f0} {f1}");
}

// ------------------------------------------------------------------ Slice: the doc's checks

#[test]
fn tape_pitch_is_within_one_percent() {
    let sr = 48_000.0;
    for semis in [-7.0f32, 5.0, 12.0] {
        let mut c = make(&with(&[(pr::PITCH, semis)]), single(57.0, 1.0, 48_000, true), sr);
        let (l, _) = render(&mut c, &[(0, note_on(36, 1.0, 1))], 20_000, 256, sr);
        let f = freq_of(&l[1000..15_000], sr);
        let want = crate::synth::mtof(57.0 + semis) as f64;
        assert!((f / want - 1.0).abs() < 0.01, "{semis}: {f} vs {want}");
    }
}

#[test]
fn hold_keeps_length_and_pitch() {
    let sr = 48_000.0;
    let secs = 0.8;
    for semis in [-5.0f32, 4.0, 7.0] {
        let d = single(57.0, secs, 48_000, true);
        let v = with(&[(pr::PITCH, semis), (pr::PITCH_MODE_ROW, 1.0), (pr::TRIGGER_ROW, 1.0)]);
        let mut c = make(&v, d, sr);
        let (l, _) = render(&mut c, &[(0, note_on(36, 1.0, 1))], 48_000, 256, sr);
        let last = l.iter().rposition(|x| x.abs() > 1e-3).unwrap();
        let len_err_ms = (last as f32 - secs * sr).abs() / sr * 1000.0;
        assert!(len_err_ms < 5.0, "{semis}: length off by {len_err_ms} ms");
        let f = freq_of(&l[4800..33_600], sr);
        let want = crate::synth::mtof(57.0 + semis) as f64;
        assert!(cents(f, want).abs() < 1.0, "{semis}: {} cents", cents(f, want));
    }
}

#[test]
fn choke_silences_within_5_ms_and_other_groups_ring() {
    let sr = 48_000.0;
    let mk = |grp1: u8| {
        let mut d = vox(48_000);
        d.slices[0].choke = 1;
        d.slices[1].choke = grp1;
        d
    };
    let v = with(&[(pr::PLAY_ROW, pr::PLAY_POLY as f32)]);
    let at = 3000;
    // both in group 1: the first is silent 5 ms after the second starts
    let mut a = make(&v, mk(1), sr);
    let (both, _) = render(&mut a, &[(0, note_on(36, 1.0, 1)), (at, note_on(37, 1.0, 2))], 9000, 256, sr);
    let mut b = make(&v, mk(1), sr);
    let (solo, _) = render(&mut b, &[(at, note_on(37, 1.0, 2))], 9000, 256, sr);
    let after = at + (0.005 * sr) as usize;
    assert!(max_diff(&both[after..], &solo[after..]) < 1e-6);
    // another group keeps ringing
    let mut c = make(&v, mk(2), sr);
    let (both2, _) = render(&mut c, &[(0, note_on(36, 1.0, 1)), (at, note_on(37, 1.0, 2))], 9000, 256, sr);
    assert!(max_diff(&both2[after..], &solo[after..]) > 0.05);
}

#[test]
fn thru_plays_to_the_end_and_choke_stops_at_the_slice_end() {
    let sr = 48_000.0;
    let d = vox(48_000);
    let s0_end = d.slices[0].end;
    let total = d.audio.as_ref().unwrap().frames;
    let mut a = make(&with(&[(pr::PLAY_ROW, pr::PLAY_THRU as f32)]), d, sr);
    let (l, _) = render(&mut a, &[(0, note_on(36, 1.0, 1))], total + 4000, 512, sr);
    let last = l.iter().rposition(|x| x.abs() > 1e-3).unwrap();
    assert!(last > total - 3000 && last <= total, "Thru ended at {last} of {total}");
    let mut b = make(&defaults(), vox(48_000), sr);
    let (l, _) = render(&mut b, &[(0, note_on(36, 1.0, 1))], total + 4000, 512, sr);
    let last = l.iter().rposition(|x| x.abs() > 1e-3).unwrap();
    assert!(last <= s0_end, "Choke ran past its slice: {last} > {s0_end}");
}

#[test]
fn legato_keeps_the_position_within_1_ms() {
    let sr = 48_000.0;
    // two slices of the same pure tone: moving keeps the place it had reached
    let mut d = single(57.0, 1.0, 48_000, true);
    d.slices = vec![SliceDef::new(0, 24_000), SliceDef::new(24_000, 48_000)];
    let v = with(&[(pr::PLAY_ROW, pr::PLAY_LEGATO as f32)]);
    let at = 9_000;
    let mut a = make(&v, d, sr);
    let (l, _) = render(&mut a, &[(0, note_on(36, 1.0, 1)), (at, note_on(37, 1.0, 2))], 20_000, 256, sr);
    // the voice now reads slice 1 from `at` frames in: compare with the recording there
    let rec = single(57.0, 1.0, 48_000, true);
    let a = rec.audio.unwrap();
    let want: Vec<f32> = (0..2000).map(|i| a.data[2 * (wave_audio_file::PAD_LEAD + 24_000 + at + 2000 + i)]).collect();
    let got = &l[at + 2000..at + 4000];
    let err = |lag: i32| got.iter().enumerate().map(|(i, g)| (g - want[(i as i32 + lag).clamp(0, 1999) as usize]).powi(2)).sum::<f32>();
    let best = (-60i32..=60).min_by(|&x, &y| err(x).partial_cmp(&err(y)).unwrap()).unwrap();
    assert!(best.abs() <= 48, "lag {best}");
}

#[test]
fn a_16th_roll_at_120_repeats_every_6000_samples() {
    let sr = 48_000.0;
    let mut d = vox(48_000);
    d.slices[0] = SliceDef::new(0, 40_000);
    let v = with(&[(pr::ROLL_ROW, 4.0)]);
    let mut c = make(&v, d, sr);
    let (l, _) = run(&mut c, &[(0, note_on(36, 1.0, 1))], 30_000, 256, sr, 120.0, &[]);
    let d = max_diff(&l[7000..12_000], &l[13_000..18_000]);
    assert!(d < 1e-5, "roll period: {d}");
    assert!(max_diff(&l[7000..12_000], &l[7500..12_500]) > 0.05);
}

#[test]
fn glide_reaches_the_new_pitch_on_time() {
    let sr = 48_000.0;
    let mut d = single(57.0, 2.0, 48_000, true);
    d.slices = vec![SliceDef::new(0, 96_000), SliceDef::new(0, 96_000)];
    d.slices[1].pitch = 12.0;
    let v = with(&[(pr::GLIDE, 200.0), (pr::PLAY_ROW, pr::PLAY_CHOKE as f32)]);
    let mut c = make(&v, d, sr);
    let at = 10_000;
    let (l, _) = render(&mut c, &[(0, note_on(36, 1.0, 1)), (at, note_on(37, 1.0, 2))], 40_000, 256, sr);
    // halfway through the glide it is between; after 200 ms (+5 %) it is there
    let mid = freq_of(&l[at + 4300..at + 5300], sr);
    let end = freq_of(&l[at + 10_100..at + 16_000], sr);
    let f0 = crate::synth::mtof(57.0) as f64;
    assert!(cents(end, 2.0 * f0).abs() < 5.0, "end {end}");
    assert!(cents(mid, f0).abs() > 300.0 && cents(mid, 2.0 * f0).abs() > 300.0, "mid {mid}");
}

#[test]
fn key_fit_lands_within_3_cents_of_a_key_note() {
    let sr = 48_000.0;
    // a hit sung 30 cents sharp of C#: in C major it lands on D (62)
    let d = single(61.3, 1.0, 48_000, true);
    let det = d.slices[0].note;
    assert!((det - 61.3).abs() < 0.03, "detected {det}");
    for mode in [pr::MODE_SLICE, pr::MODE_VOCAL] {
        let v = with(&[(pr::MODE, mode as f32), (pr::KEY_FIT, 1.0), (pr::SONG_KEY_ROW, 0.0), (pr::SCALE_ROW, 0.0), (pr::SPREAD, 0.0)]);
        let mut c = make(&v, single(61.3, 1.0, 48_000, true), sr);
        let (l, _) = render(&mut c, &[(0, note_on(36, 1.0, 1))], 30_000, 256, sr);
        let f = freq_of(&l[2000..28_000], sr);
        let c62 = cents(f, crate::synth::mtof(62.0) as f64);
        assert!(c62.abs() < 3.0, "mode {mode}: {c62} cents off D");
    }
}

#[test]
fn vary_changes_each_hit_and_is_seeded() {
    let sr = 48_000.0;
    let v = with(&[(pr::VARY, 100.0)]);
    let ev = [(0, note_on(37, 1.0, 1)), (6000, note_on(37, 1.0, 2))];
    let mut a = make(&v, vox(48_000), sr);
    let (l, _) = render(&mut a, &ev, 12_000, 256, sr);
    assert!(max_diff(&l[0..5000], &l[6000..11_000]) > 0.01, "two hits sound the same");
    let mut b = make(&v, vox(48_000), sr);
    assert_eq!(render(&mut b, &ev, 12_000, 256, sr).0, l);
}

#[test]
fn formant_moves_apart_from_pitch() {
    let sr = 48_000.0;
    let mut a = make(&with(&[(pr::FORMANT, 6.0)]), single(57.0, 1.0, 48_000, false), sr);
    let (l, _) = render(&mut a, &[(0, note_on(36, 1.0, 1))], 20_000, 256, sr);
    let mut b = make(&defaults(), single(57.0, 1.0, 48_000, false), sr);
    let (m, _) = render(&mut b, &[(0, note_on(36, 1.0, 1))], 20_000, 256, sr);
    // the pitch stays (the period repeats at the same length), the timbre changes
    let per = (sr / crate::synth::mtof(57.0)).round() as usize;
    let rep = |x: &[f32]| (5000..9000).map(|i| (x[i] - x[i + per]).abs()).fold(0f32, f32::max) / peak(&x[5000..9000]);
    assert!(rep(&l) < 0.2, "formant shift moved the pitch: {}", rep(&l));
    assert!(max_diff(&l[5000..9000], &m[5000..9000]) > 0.05);
}

// ------------------------------------------------------------------ Loop mode

#[test]
fn loop_lands_bar_one_on_the_beat_and_follows_tempo() {
    let sr = 48_000.0;
    let v = with(&[(pr::MODE, pr::MODE_LOOP as f32)]);
    // tempos with a whole number of samples per bar: at others each repeat is read a fraction
    // of a sample apart (correct, and audible only as interpolation differences)
    for bpm in [128.0, 150.0] {
        let bar = (4.0 * 60.0 / bpm * sr as f64) as usize;
        let mut a = make(&v, drums(48_000), sr);
        let (l, _) = run(&mut a, &[(0, note_on(60, 1.0, 1))], 3 * bar + 2000, 256, sr, bpm, &[]);
        // each repeat is the same (to within the read's interpolation)
        let d = max_diff(&l[bar + 1000..bar + 5000], &l[2 * bar + 1000..2 * bar + 5000]);
        assert!(d < 2e-3, "{bpm}: repeat differs by {d}");
        // bar-locked: a note that starts mid-bar plays what the song is at
        let mut b = make(&v, drums(48_000), sr);
        let (m, _) = run(&mut b, &[(bar / 2 + 77, note_on(60, 1.0, 1))], 3 * bar + 2000, 256, sr, bpm, &[]);
        let d = max_diff(&l[2 * bar..2 * bar + 4000], &m[2 * bar..2 * bar + 4000]);
        assert!(d < 1e-4, "{bpm}: bar lock differs by {d}");
    }
}

#[test]
fn every_stretch_and_perform_key_plays() {
    let sr = 48_000.0;
    for st in 0..pr::STRETCH.len() {
        for k in 0..7u8 {
            let v = with(&[(pr::MODE, pr::MODE_LOOP as f32), (pr::STRETCH_ROW, st as f32)]);
            let mut a = make(&v, drums(48_000), sr);
            let ev = [(0, note_on(60, 1.0, 1)), (20_000, note_on(96 + k, 1.0, 2)), (40_000, note_off(96 + k, 2))];
            let (l, r) = render(&mut a, &ev, 60_000, 512, sr);
            sane(&l, &r, "stretch");
            assert!(rms(&l[..20_000]) > 1e-3, "stretch {st} silent");
            assert!(click_score(&l) < 0.8, "stretch {st} key {k}: click {}", click_score(&l));
        }
    }
}

// ------------------------------------------------------------------ Vocal mode

#[test]
fn vocal_throw_echoes_a_dotted_eighth_later() {
    let sr = 48_000.0;
    let tail = |amt: f32| {
        let v = with(&[(pr::MODE, pr::MODE_VOCAL as f32), (pr::THROW, amt), (pr::THROW_ON_ROW, 1.0), (pr::PLAY_ROW, 1.0)]);
        let mut c = make(&v, vox(48_000), sr);
        let frames = 96_000;
        let (l, r) = run(&mut c, &[(0, note_on(36, 1.0, 1)), (4800, note_off(36, 1))], frames, 256, sr, 120.0, &[]);
        (l, r)
    };
    let (dl, _) = tail(0.0);
    let (wl, wr) = tail(100.0);
    // at 120 BPM a dotted 8th is 0.375 s: the dry hit is long gone, the echo sounds
    let echo = 18_000 + 4800;
    let w = |x: &[f32]| peak(&x[echo..echo + 9600]);
    assert!(w(&wl).max(w(&wr)) > 3.0 * w(&dl) + 1e-3, "echo {} vs dry {}", w(&wl).max(w(&wr)), w(&dl));
}

#[test]
fn vocal_throw_sends_only_the_chosen_hits() {
    let sr = 48_000.0;
    let ev = [(0, note_on(36, 1.0, 1)), (100, note_on(37, 1.0, 2))];
    let throw_peak = |on: f32, amt: f32| {
        let v = with(&[(pr::MODE, pr::MODE_VOCAL as f32), (pr::THROW, amt), (pr::THROW_ON_ROW, on), (pr::PLAY_ROW, 1.0)]);
        let mut c = make(&v, vox(48_000), sr);
        let mut l = vec![0f32; 2048];
        let mut r = vec![0f32; 2048];
        let evs: Vec<InstEvent> = ev.iter().map(|e| InstEvent { offset: e.0 as u32, msg: e.1 }).collect();
        c.process(&evs, &mut l, &mut r, &ctx(sr, 0.0));
        let (tl, _) = c.throw_bus(2048);
        (peak(tl), peak(&l))
    };
    assert_eq!(throw_peak(1.0, 0.0).0, 0.0);
    let (every, dry) = throw_peak(1.0, 100.0);
    assert!(every > 0.05 && dry > 0.05);
    // word ends: only slice 1 (odd slices end words here) sends
    let (ends, _) = throw_peak(0.0, 100.0);
    assert!(ends > 0.02 && ends < every, "{ends} {every}");
}

#[test]
fn scatter_keeps_to_the_grid_avoids_and_is_seeded() {
    let base = Scatter {
        bars: 16,
        tiles: vec![0, 1, 2, 3],
        density: 0.6,
        pitch_range: 2.0,
        vel_range: 0.3,
        seed: 7,
        allow: [true, true, false, true],
        avoid: vec![(8.0, 12.0), (30.5, 31.0)],
        ..Scatter::default()
    };
    let hits = analysis::scatter(&base);
    assert!(hits.len() > 10);
    for h in &hits {
        let bar = (h.beat / 4.0).floor() as u32;
        let step = ((h.beat - bar as f64 * 4.0) / 0.25).round() as usize;
        assert!(analysis::allowed_steps(&base, bar)[step], "hit off the grid at {}", h.beat);
        assert!(!base.avoid.iter().any(|&(a, b)| h.beat >= a && h.beat < b), "hit inside avoid at {}", h.beat);
        assert!(h.cents.abs() <= 200.0 && h.cents % 100.0 == 0.0);
    }
    assert_eq!(analysis::scatter(&base), hits);
    assert_ne!(analysis::scatter(&Scatter { seed: 8, ..base.clone() }), hits);
    // locked hits survive a re-roll
    let lock = Hit { beat: 5.5, tile: 2, vel: 0.9, cents: 0.0, locked: true };
    for seed in 0..20 {
        let s = Scatter { seed, locked: vec![lock], ..base.clone() };
        let out = analysis::scatter(&s);
        assert!(out.contains(&lock));
        assert!(!out.iter().any(|h| !h.locked && (h.beat - 5.5).abs() < 0.25));
    }
    // phrase ends only: the last bar of each 4
    let pe = analysis::scatter(&Scatter { phrase_ends_only: true, density: 1.0, avoid: vec![], ..base.clone() });
    assert!(!pe.is_empty() && pe.iter().all(|h| (h.beat / 4.0).floor() as u32 % 4 == 3));
}

#[test]
fn pre_verb_render_ends_within_1_ms_of_the_hit_onset() {
    let sr = 48_000u32;
    // a hit with 20 ms of silence before its sound
    let mut d = vec![];
    silence_into(&mut d, 0.3, sr);
    let cut = d.len() / 2;
    silence_into(&mut d, 0.02, sr);
    tone_into(&mut d, 60.0, 0.3, sr, 0.9);
    let a = Arc::new(Audio::from_stereo(d, sr, 2));
    let data = analysis::analyze(a, &SliceBy::Manual(vec![cut]), 0.0);
    let hit_at = 200_000u64;
    let job: Preverb = analysis::preverb_job(&data, 1, hit_at, 1.5).unwrap();
    assert_eq!(job.swell, 72_000);
    // the stand-in for Expanse's reverse render: a swell, then its own trailing silence
    let mut render: Vec<f32> = (0..job.swell).map(|i| (i as f32 / job.swell as f32).powi(3) * 0.5).collect();
    render.extend(std::iter::repeat_n(0.0, 3000));
    let (start, used) = analysis::preverb_place(&job, &render);
    let end = start + used as u64;
    let onset = hit_at + (0.02 * sr as f32) as u64;
    let err_ms = (end as f64 - onset as f64).abs() / sr as f64 * 1000.0;
    assert!(err_ms <= 1.0, "ends {err_ms} ms from the onset");
}

// ------------------------------------------------------------------ slicing and data

#[test]
fn slicing_finds_transients_syllables_and_markers() {
    let sr = 48_000u32;
    let (a, pts) = vox_audio(sr);
    // transients within 2 ms of each note start
    let t = analysis::transient_points(&a, 0.5);
    for &p in &pts[1..] {
        assert!(t.iter().any(|&x| (x as i64 - p as i64).abs() <= 96), "no transient near {p}: {t:?}");
    }
    // syllables: 6 of 6 voiced bursts, no cut inside one
    let d = analysis::analyze(a.clone(), &SliceBy::Syllable, 0.0);
    assert_eq!(d.slices.len(), 6, "{:?}", d.slices.iter().map(|s| s.start).collect::<Vec<_>>());
    for s in &d.slices {
        for (i, &p) in pts.iter().enumerate() {
            let burst_end = p + (0.2 * sr as f32) as usize;
            assert!(!(s.start > p + 480 && s.start < burst_end - 480), "cut inside burst {i} at {}", s.start);
        }
    }
    // even and markers read exactly
    let e = analysis::analyze(a.clone(), &SliceBy::Even(8), 0.0);
    assert_eq!(e.slices.len(), 8);
    let m = analysis::analyze(a.clone(), &SliceBy::Markers(vec![10_000, 30_000]), 0.0);
    assert_eq!(m.slices.iter().map(|s| s.start).collect::<Vec<_>>(), vec![0, 10_000, 30_000]);
    // a WAV's cue chunk
    let mut wav = b"RIFF\0\0\0\0WAVE".to_vec();
    wav.extend_from_slice(b"cue ");
    wav.extend_from_slice(&(4u32 + 2 * 24).to_le_bytes());
    wav.extend_from_slice(&2u32.to_le_bytes());
    for (id, at) in [(1u32, 1234u32), (2, 56_789)] {
        wav.extend_from_slice(&id.to_le_bytes());
        wav.extend_from_slice(&at.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&0u32.to_le_bytes());
        wav.extend_from_slice(&0u32.to_le_bytes());
        wav.extend_from_slice(&at.to_le_bytes());
    }
    assert_eq!(analysis::read_wav_cues(&wav).unwrap(), vec![1234, 56_789]);
}

#[test]
fn slice_boundaries_cut_off_zero_do_not_click() {
    let sr = 48_000.0;
    let mut d = single(57.0, 1.0, 48_000, true);
    d.slices = vec![SliceDef::new(1234, 9_871)];
    let mut c = make(&with(&[(pr::TRIGGER_ROW, 1.0)]), d, sr);
    let (l, _) = render(&mut c, &[(100, note_on(36, 1.0, 1))], 12_000, 256, sr);
    // the doc's measure: energy above 8 kHz at least 60 dB under the tone, start and end
    let mut hp = [crate::dsp::Biquad::default(); 4];
    for b in hp.iter_mut() {
        b.set(crate::dsp::FilterType::Highpass, sr, 8_000.0, 0.707, 0.0);
    }
    let h: Vec<f32> = l.iter().map(|&x| hp.iter_mut().fold(x, |y, b| b.tick(y))).collect();
    let tone = peak(&l[2000..7000]);
    let splash = peak(&h);
    let db = 20.0 * (splash / tone).log10();
    assert!(db <= -60.0, "HF splash {db:.1} dB");
}

#[test]
fn bad_data_is_refused_before_the_swap() {
    let mut d = vox(48_000);
    d.slices[2].end = d.slices[2].start;
    assert!(d.check().is_err());
    let mut d = vox(48_000);
    d.slices[0].speed = f32::NAN;
    assert!(d.check().is_err());
    let mut d = vox(48_000);
    d.marks.swap(3, 4);
    assert!(d.check().is_err());
    let loud = Arc::new(Audio::from_stereo(vec![0.0, 0.0, 40.0, 40.0], 48_000, 2));
    assert!(ChopData::from_audio(loud).check().is_err());
}

#[test]
fn values_and_data_arrive_through_swap_data() {
    let sr = 48_000.0;
    let mut c = make(&defaults(), ChopData::default(), sr);
    let mut b = [0f32; COUNT];
    b.copy_from_slice(&defaults());
    b[pr::PITCH] = 7.0;
    assert!(c.swap_data(Box::new(b)).is_some());
    assert_eq!(c.values()[pr::PITCH], 7.0);
    let back = c.swap_data(Box::new(vox(48_000))).unwrap();
    assert!(back.downcast::<ChopData>().is_ok());
    assert_eq!(c.data().slices.len(), 6);
    let (l, _) = render(&mut c, &[(0, note_on(36, 1.0, 1))], 4000, 256, sr);
    assert!(rms(&l) > 1e-3);
}

// ------------------------------------------------------------------ lane sampler (Pulse's hook)

fn lanes_render(ls: &mut lanes::LaneSampler, hits: &[(usize, bool, f32)], frames: usize, bs: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames];
    let mut at = 0;
    while at < frames {
        let end = (at + bs).min(frames);
        for &(f, choke, semis) in hits.iter().filter(|h| h.0 >= at && h.0 < end) {
            if choke {
                ls.choke(0, f - at);
            } else {
                ls.hit(0, f - at, 0.8, semis, 0.0);
            }
        }
        ls.render(0, &mut out[at..end]);
        at = end;
    }
    out
}

fn lane_sampler(sr: f32) -> lanes::LaneSampler {
    let mut ls = lanes::LaneSampler::new();
    ls.prepare(sr, 2048);
    assert!(!ls.has(0));
    ls.set_lane(0, Some(Box::new(single(57.0, 1.0, sr as u32, true))));
    assert!(ls.has(0) && !ls.has(1));
    ls
}

#[test]
fn a_one_shot_lane_plays_as_the_analysed_one_does() {
    let sr = 48_000.0;
    let hits = [(1234, false, 0.0), (20_000, false, 12.0), (30_001, true, 0.0)];
    let a = lanes_render(&mut lane_sampler(sr), &hits, 40_000, 512);
    let mut ls = lanes::LaneSampler::new();
    ls.prepare(sr, 2048);
    let audio = single(57.0, 1.0, sr as u32, true).audio.unwrap();
    ls.set_lane(0, Some(Box::new(analysis::one_shot(audio))));
    let b = lanes_render(&mut ls, &hits, 40_000, 512);
    assert!(peak(&b) > 0.1, "the one-shot lane plays");
    assert!(max_diff(&a, &b) < 1e-4, "differs by {}", max_diff(&a, &b));
}

#[test]
fn lane_hits_land_on_their_frame_at_any_block_size() {
    let sr = 48_000.0;
    let hits = [(1234, false, 0.0), (20_000, false, 12.0), (30_001, true, 0.0)];
    let a = lanes_render(&mut lane_sampler(sr), &hits, 40_000, 2048);
    for bs in [16, 100, 512] {
        let b = lanes_render(&mut lane_sampler(sr), &hits, 40_000, bs);
        assert!(a == b, "block {bs}: differs by {}", max_diff(&a, &b));
    }
    assert_eq!(a.iter().position(|x| x.abs() > 0.0), Some(1235));
    // +12 is an octave: twice the frequency (Tape pitch)
    let f0 = freq_of(&a[5000..15_000], sr);
    let f1 = freq_of(&a[22_000..29_000], sr);
    assert!((f1 / f0 - 2.0).abs() < 0.02, "{f0} -> {f1}");
    // the choke silences within 5 ms
    assert!(peak(&a[30_001 + 240..]) < 1e-4);
    let cut = click_score(&a[29_000..31_000]);
    assert!(cut <= click_score(&a[25_000..27_000]) * 1.5 + 1e-3, "choke click {cut}");
}

#[test]
fn beats_keeps_each_hit_on_its_beat_at_half_and_double_tempo() {
    let sr = 48_000.0;
    let v = with(&[(pr::MODE, pr::MODE_LOOP as f32), (pr::STRETCH_ROW, 1.0)]);
    // where the kick crosses 0.4 after its onset, in the recording
    let src = beat_loop(sr, 4000);
    let o_src = src.iter().position(|x| x.abs() > 0.4).unwrap() as i64;
    for bpm in [BPM * 0.5, BPM * 2.0] {
        let spb = 60.0 / bpm * sr as f64;
        let frames = (8.0 * spb) as usize + 1000;
        let mut a = make(&v, drums(48_000), sr);
        let (l, _) = run(&mut a, &[(0, note_on(60, 1.0, 1))], frames, 256, sr, bpm, &[]);
        for j in 1..8 {
            let e = (j as f64 * spb).round() as i64;
            let w = &l[(e - 240) as usize..(e + (spb * 0.5) as i64) as usize];
            let hit = w.iter().position(|x| x.abs() > 0.4).map(|p| p as i64 + e - 240).unwrap_or(i64::MAX);
            let err = hit - e - o_src;
            assert!(err.abs() <= 48, "{bpm} BPM beat {j}: off by {err} samples");
        }
    }
}

#[test]
fn a_recording_without_words_is_cut_at_its_hits() {
    // noise hits twice a second: nothing a pitch reader calls a voice
    let (sr, mut seed) = (48000u32, 7u32);
    let x: Vec<f32> = (0..sr as usize * 4)
        .flat_map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = (-((i as f32 / sr as f32) % 0.5) * 40.0).exp() * (seed as f32 / u32::MAX as f32 - 0.5);
            [v, v]
        })
        .collect();
    let d = analysis::analyze(std::sync::Arc::new(crate::sources::Audio::from_stereo(x, sr, 1)), &SliceBy::Syllable, 0.0);
    assert!((6..=10).contains(&d.slices.len()), "{} slices", d.slices.len());
    assert!(d.check().is_ok());
}
