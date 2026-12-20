//! Build's own tests: presets, the BUILD control's range, level and click checks, the drop,
//! block-size and sample-rate independence, and stability.

use super::params::{idx, preset_values, presets, PARAMS};
use super::voices;
use super::*;
use crate::processor::{ParamBlock, ProcessCtx, Processor, MAX_PARAMS};
use std::f32::consts::TAU;

const SR: f32 = 48_000.0;
const BPM: f64 = 128.0;
/// The drop in these tests: bar 17 (beat 64, 0-based), with 4/4 bars.
const DROP: f64 = 64.0;

fn ceiling() -> f32 {
    db_to_gain(CEILING_DBTP)
}

fn block(v: [f32; MAX_PARAMS]) -> ParamBlock {
    ParamBlock { values: v, ..Default::default() }
}

/// A parameter set with the song's drop and bar length filled in (as the engine will).
fn with_drop(mut v: [f32; MAX_PARAMS], drop: f64) -> [f32; MAX_PARAMS] {
    v[idx::SONG_DROP] = (drop + 1.0) as f32;
    v[idx::SONG_BAR] = 4.0;
    v
}

fn make(v: [f32; MAX_PARAMS], sr: f32) -> Build {
    let mut b = Build::default();
    b.set_params(&block(v));
    b.prepare(sr, 4096);
    b
}

/// Only the dry path and the effect under test: no generators, echo, width or hit.
fn bare(mut v: [f32; MAX_PARAMS]) -> [f32; MAX_PARAMS] {
    v[idx::AIR] = 0.0;
    v[idx::ROLL] = 0.0;
    v[idx::SPACE] = 0.0;
    v[idx::WIDTH] = 0.0;
    v[idx::HIT] = 0.0;
    v[idx::HEADROOM] = 0.0;
    v
}

fn beats_to_frames(beats: f64, sr: f32) -> usize {
    (beats * 60.0 / BPM * sr as f64).round() as usize
}

struct Render {
    l: Vec<f32>,
    r: Vec<f32>,
}

/// Runs `b` from `start` (beats) for `frames` frames in blocks of `bs`, feeding `input(frame)`.
fn render(b: &mut Build, sr: f32, start: f64, frames: usize, bs: usize, playing: bool, input: &dyn Fn(usize) -> (f32, f32)) -> Render {
    let mut l: Vec<f32> = (0..frames).map(|i| input(i).0).collect();
    let mut r: Vec<f32> = (0..frames).map(|i| input(i).1).collect();
    let dbeat = BPM / (60.0 * sr as f64);
    let mut done = 0;
    while done < frames {
        let n = bs.min(frames - done);
        let ctx = ProcessCtx { sample_rate: sr, bpm: BPM, beat: start + done as f64 * dbeat, playing };
        b.process(&mut l[done..done + n], &mut r[done..done + n], &ctx);
        done += n;
    }
    Render { l, r }
}

fn sine(f: f32, a: f32, sr: f32) -> impl Fn(usize) -> (f32, f32) {
    move |i| {
        let x = a * (TAU * f * i as f32 / sr).sin();
        (x, x)
    }
}

/// Deterministic broadband noise, like a full mix.
fn noise(a: f32) -> impl Fn(usize) -> (f32, f32) {
    move |i| {
        let h = |k: u32| {
            let mut x = k.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
            x ^= x >> 15;
            x = x.wrapping_mul(0x2C1B_3C6D);
            x ^= x >> 12;
            (x as f32 / u32::MAX as f32) * 2.0 - 1.0
        };
        (a * h(2 * i as u32), a * h(2 * i as u32 + 1))
    }
}

/// Level (dB) of frequency `f` in `x[a..b]`, by a single-bin DFT.
fn level_at(x: &[f32], a: usize, b: usize, f: f32, sr: f32) -> f32 {
    let (mut re, mut im) = (0f64, 0f64);
    for (k, v) in x[a..b].iter().enumerate() {
        let ph = std::f64::consts::TAU * f as f64 * (a + k) as f64 / sr as f64;
        re += *v as f64 * ph.cos();
        im += *v as f64 * ph.sin();
    }
    let amp = 2.0 * (re * re + im * im).sqrt() / (b - a) as f64;
    20.0 * (amp.max(1e-12)).log10() as f32
}

fn rms_db(x: &[f32]) -> f32 {
    let s: f64 = x.iter().map(|v| (*v as f64) * (*v as f64)).sum();
    10.0 * ((s / x.len().max(1) as f64).max(1e-24)).log10() as f32
}

fn peak(r: &Render) -> f32 {
    r.l.iter().chain(r.r.iter()).fold(0f32, |m, v| m.max(v.abs()))
}

fn all_finite(r: &Render) -> bool {
    r.l.iter().chain(r.r.iter()).all(|v| v.is_finite())
}

// ------------------------------------------------------------------------------ presets

#[test]
fn presets_load_with_valid_names_and_values() {
    let ps = presets();
    assert_eq!(ps.len(), 19);
    assert_eq!(ps[0].name, "Classic Lift");
    assert!(ps[0].params.is_empty(), "Classic Lift is the defaults");
    let mut names: Vec<_> = ps.iter().map(|p| p.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 19, "preset names are unique");
    for p in &ps {
        for (k, val) in &p.params {
            let d = PARAMS.iter().find(|d| d.id == *k).unwrap_or_else(|| panic!("{}: unknown parameter {k}", p.name));
            assert!(*val >= d.min && *val <= d.max, "{}: {k} = {val} is outside {}..{}", p.name, d.min, d.max);
            if let Some(opts) = d.options {
                assert!(val.fract() == 0.0 && (*val as usize) < opts.len(), "{}: {k} is not a choice", p.name);
            }
        }
        // every preset loads into a parameter set the engine reads back unchanged
        let v = preset_values(p);
        assert_eq!(sanitize(&v), v, "{}", p.name);
        let mut b = make(with_drop(v, DROP), SR);
        assert_eq!(b.v[..PARAMS.len()], v[..PARAMS.len()]);
        let out = render(&mut b, SR, DROP - 34.0, beats_to_frames(40.0, SR), 512, true, &noise(0.25));
        assert!(all_finite(&out), "{}", p.name);
    }
}

#[test]
fn parameter_list_is_well_formed() {
    assert_eq!(PARAMS.len(), idx::COUNT);
    assert!(PARAMS.len() <= idx::SONG_DROP, "song slots stay hidden");
    let mut ids: Vec<_> = PARAMS.iter().map(|d| d.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), PARAMS.len(), "ids are unique");
    for d in PARAMS {
        assert!(d.min < d.max && d.def >= d.min && d.def <= d.max, "{}", d.id);
        if let Some(opts) = d.options {
            assert_eq!(d.max as usize + 1, opts.len(), "{}", d.id);
        }
        assert!(!params::help(d.id).is_empty(), "{} has a help line", d.id);
    }
    // the defaults are Classic Lift's design values
    let v = params::defaults();
    assert_eq!(v[idx::LENGTH], 3.0); // 8 bars
    assert_eq!(v[idx::CURVE], 1.0); // Rise
    assert_eq!(v[idx::GAP], 2.0); // 1/2 bar
    assert_eq!(v[idx::SWEEP], 70.0);
    assert_eq!(v[idx::SONG_DROP], 0.0);
}

// ------------------------------------------------------------------------------ the BUILD control

fn hand(build: f32) -> [f32; MAX_PARAMS] {
    let mut v = params::defaults();
    v[idx::MODE] = 1.0;
    v[idx::BUILD] = build;
    v
}

#[test]
fn build_zero_is_a_clean_pass_through() {
    let mut b = make(hand(0.0), SR);
    let lat = b.latency_samples();
    assert_eq!(lat, Build::latency_samples_at(SR));
    assert!(lat > 0 && lat < 100, "about 1 ms of look-ahead: {lat}");
    let input = noise(0.25);
    let n = 48_000;
    let out = render(&mut b, SR, 0.0, n, 256, true, &input);
    let mut worst = 0f32;
    for i in lat..n {
        let (x, y) = input(i - lat);
        worst = worst.max((out.l[i] - x).abs()).max((out.r[i] - y).abs());
    }
    assert!(worst < 1e-4, "BUILD 0 changes the sound by {worst}");
}

#[test]
fn build_control_is_clamped_to_its_range() {
    let d = &PARAMS[idx::BUILD];
    assert_eq!((d.min, d.max), (0.0, 100.0));
    let mut v = hand(250.0);
    v[idx::SWEEP] = f32::NAN;
    v[idx::LENGTH] = 99.0;
    v[idx::HEADROOM] = -5.0;
    let s = sanitize(&v);
    assert_eq!(s[idx::BUILD], 100.0);
    assert_eq!(s[idx::SWEEP], PARAMS[idx::SWEEP].def as f32);
    assert_eq!(s[idx::LENGTH], PARAMS[idx::LENGTH].max as f32);
    assert_eq!(s[idx::HEADROOM], 0.0);
    assert_eq!(sanitize(&hand(-40.0))[idx::BUILD], 0.0);
    // the processor never sees an out-of-range value
    let mut b = make(v, SR);
    let out = render(&mut b, SR, 0.0, 24_000, 512, true, &noise(0.3));
    assert!(all_finite(&out));
    assert!(peak(&out) <= ceiling() + 1e-4);
}

#[test]
fn build_amount_takes_the_lows_away_step_by_step() {
    let mut last = f32::INFINITY;
    for build in [0.0, 25.0, 50.0, 75.0, 100.0] {
        let mut b = make(bare(hand(build)), SR);
        let out = render(&mut b, SR, 0.0, 48_000, 512, true, &sine(60.0, 0.25, SR));
        let lvl = level_at(&out.l, 24_000, 48_000, 60.0, SR);
        assert!(lvl <= last + 0.05, "BUILD {build}: 60 Hz at {lvl} dB, was {last}");
        last = lvl;
    }
    // -12 dB in; at the top the lows are well gone
    assert!(last < -12.0 - 24.0, "60 Hz at BUILD 100: {last} dB");
}

#[test]
fn hand_mode_moves_smoothly_between_settings() {
    let mut b = make(bare(hand(0.0)), SR);
    let input = sine(220.0, 0.25, SR);
    let mut out = render(&mut b, SR, 0.0, 4800, 64, true, &input);
    b.set_params(&block(bare(hand(100.0))));
    let more = render(&mut b, SR, 0.0, 4800, 64, true, &|i| input(i + 4800));
    out.l.extend(more.l);
    // second difference: a 220 Hz sine at 0.25 has about 0.0005; a click is over 0.01
    let d2 = (2..out.l.len()).map(|i| (out.l[i] - 2.0 * out.l[i - 1] + out.l[i - 2]).abs()).fold(0f32, f32::max);
    assert!(d2 < 0.01, "jump of {d2}");
}

// ------------------------------------------------------------------------------ Bars mode and the drop

#[test]
fn lows_leave_during_the_build_and_come_back_on_the_drop() {
    // Classic Lift: 8 bars from beat 32, a 1/2-bar gap before the drop on beat 64
    let v = bare(with_drop(params::defaults(), DROP));
    let mut b = make(v, SR);
    let start = 24.0;
    let total = beats_to_frames(48.0, SR);
    let out = render(&mut b, SR, start, total, 512, true, &sine(60.0, 0.25, SR));
    let lat = b.latency_samples();
    let at = |beat: f64| beats_to_frames(beat - start, SR) + lat;
    let before = level_at(&out.l, at(26.0), at(31.5), 60.0, SR);
    let late = level_at(&out.l, at(58.0), at(61.5), 60.0, SR);
    let gap = level_at(&out.l, at(62.2), at(63.8), 60.0, SR);
    let after = level_at(&out.l, at(64.5), at(70.0), 60.0, SR);
    assert!((before + 12.04).abs() < 0.5, "before the build: {before} dB");
    assert!(late < before - 18.0, "last bars of the build: {late} dB");
    assert!(gap < before - 40.0, "gap: {gap} dB");
    assert!((after - before).abs() < 0.5, "after the drop: {after} dB vs {before} dB");
}

#[test]
fn the_build_is_never_louder_than_the_drop() {
    for p in presets() {
        let v = with_drop(preset_values(&p), DROP);
        if v[idx::MODE] != 0.0 {
            continue; // Hand and Wash have no build of their own (Wash has its own level test)
        }
        let len = params::LENGTH_BARS[v[idx::LENGTH] as usize] * 4.0;
        let mut b = make(v, SR);
        let start = DROP - len - 4.0;
        let total = beats_to_frames(len + 13.0, SR);
        let out = render(&mut b, SR, start, total, 512, true, &noise(0.35));
        let lat = b.latency_samples();
        let at = |beat: f64| beats_to_frames(beat - start, SR) + lat;
        let drop_lvl = rms_db(&out.l[at(DROP + 4.0)..at(DROP + 8.0)]);
        let mut loudest = f32::NEG_INFINITY;
        let mut beat = DROP - len;
        while beat < DROP {
            loudest = loudest.max(rms_db(&out.l[at(beat)..at(beat + 1.0)]));
            beat += 1.0;
        }
        assert!(loudest <= drop_lvl + 0.5, "{}: build reaches {loudest} dB, the drop {drop_lvl} dB", p.name);
        assert!(peak(&out) <= ceiling() + 1e-4, "{}: peak {}", p.name, peak(&out));
    }
}

#[test]
fn no_clicks_at_the_gap_and_the_drop() {
    let v = bare(with_drop(params::defaults(), DROP));
    let mut b = make(v, SR);
    let start = DROP - 36.0;
    let out = render(&mut b, SR, start, beats_to_frames(44.0, SR), 333, true, &sine(220.0, 0.25, SR));
    let d2 = (2..out.l.len()).map(|i| (out.l[i] - 2.0 * out.l[i - 1] + out.l[i - 2]).abs()).fold(0f32, f32::max);
    assert!(d2 < 0.01, "click of {d2} (a hard cut of this sine would be up to 0.25)");
}

#[test]
fn the_gap_is_silent_and_space_rings_through_it() {
    let mut v = with_drop(params::defaults(), DROP);
    v[idx::AIR] = 0.0;
    v[idx::GAP] = 3.0; // 1 bar
    v[idx::HIT] = 0.0;
    let dry = bare(v);
    let start = DROP - 36.0;
    let total = beats_to_frames(40.0, SR);
    let lat = Build::latency_samples_at(SR);
    let at = |beat: f64| beats_to_frames(beat - start, SR) + lat;
    let out = render(&mut make(dry, SR), SR, start, total, 512, true, &sine(440.0, 0.25, SR));
    let silent = rms_db(&out.l[at(DROP - 3.9)..at(DROP - 0.1)]);
    assert!(silent < -80.0, "dry only: the gap is silent ({silent} dB)");
    let out = render(&mut make(v, SR), SR, start, total, 512, true, &sine(440.0, 0.25, SR));
    let gap = rms_db(&out.l[at(DROP - 3.9)..at(DROP - 0.1)]);
    assert!(gap > -45.0 && gap < -12.0, "the echo and reverb ring on in the gap: {gap} dB");
}

#[test]
fn tails_cut_stops_the_wet_and_keep_lets_it_ring() {
    let mut v = with_drop(params::defaults(), DROP);
    v[idx::AIR] = 0.0;
    v[idx::GAP] = 0.0;
    v[idx::HIT] = 0.0;
    v[idx::SPACE] = 80.0;
    let start = DROP - 36.0;
    let total = beats_to_frames(45.0, SR);
    let drop_frame = beats_to_frames(DROP - start, SR);
    // the song stops at the drop: what is left is the tail
    let src = noise(0.2);
    let input = move |i: usize| if i < drop_frame { src(i) } else { (0.0, 0.0) };
    let lat = Build::latency_samples_at(SR);
    let at = |beat: f64| beats_to_frames(beat - start, SR) + lat;
    v[idx::TAILS] = 0.0;
    let cut = render(&mut make(v, SR), SR, start, total, 512, true, &input);
    v[idx::TAILS] = 1.0;
    let keep = render(&mut make(v, SR), SR, start, total, 512, true, &input);
    let cut_lvl = rms_db(&cut.l[at(DROP) + 480..at(DROP + 4.0)]);
    let keep_lvl = rms_db(&keep.l[at(DROP) + 480..at(DROP + 4.0)]);
    assert!(cut_lvl < -70.0, "Cut: {cut_lvl} dB after 10 ms");
    assert!(keep_lvl > -40.0, "Keep: {keep_lvl} dB in the bar after the drop");
    // and Keep lets go after that bar
    let later = rms_db(&keep.l[at(DROP + 6.0)..at(DROP + 8.0)]);
    assert!(later < -60.0, "Keep after its bar: {later} dB");
}

#[test]
fn the_drop_is_on_its_sample_at_any_sample_rate() {
    for sr in [44_100.0, 48_000.0, 96_000.0] {
        for hit in [voices::IMPACT, voices::SUB_DROP, voices::DOWNLIFTER] {
            let mut v = bare(with_drop(params::defaults(), DROP));
            v[idx::HIT] = hit as f32;
            let mut b = make(v, sr);
            let start = DROP - 2.0;
            let out = render(&mut b, sr, start, beats_to_frames(4.0, sr), 1000, true, &|_| (0.0, 0.0));
            let onset = out.l.iter().position(|x| x.abs() > 1e-6).expect("the hit plays");
            let want = (DROP - start) * 60.0 / BPM * sr as f64 + b.latency_samples() as f64;
            assert!((onset as f64 - want).abs() <= 1.5, "sr {sr}, hit {hit}: onset {onset}, drop {want}");
        }
    }
}

#[test]
fn the_reverse_kick_ends_on_the_drop() {
    let mut v = bare(with_drop(params::defaults(), DROP));
    v[idx::HIT] = voices::REVERSE_KICK as f32;
    let mut b = make(v, SR);
    let start = DROP - 2.0;
    let out = render(&mut b, SR, start, beats_to_frames(4.0, SR), 256, true, &|_| (0.0, 0.0));
    let drop = beats_to_frames(2.0, SR) + b.latency_samples();
    let swell = rms_db(&out.l[drop - 2400..drop]);
    let after = rms_db(&out.l[drop + 240..drop + 4800]);
    let early = rms_db(&out.l[..drop - beats_to_frames(0.5, SR) - 10]);
    assert!(swell > -30.0, "the reversed kick swells into the drop: {swell} dB");
    assert!(after < -80.0, "and is over at the drop: {after} dB");
    assert!(early < -100.0, "nothing before it starts: {early} dB");
}

#[test]
fn the_build_rises_toward_the_drop_and_down_falls_from_it() {
    let mut v = bare(with_drop(params::defaults(), DROP));
    v[idx::GAP] = 0.0;
    let start = DROP - 36.0;
    let total = beats_to_frames(44.0, SR);
    let lat = Build::latency_samples_at(SR);
    let at = |beat: f64| beats_to_frames(beat - start, SR) + lat;
    let up = render(&mut make(v, SR), SR, start, total, 512, true, &sine(60.0, 0.25, SR));
    v[idx::DIR] = 1.0;
    let down = render(&mut make(v, SR), SR, start, total, 512, true, &sine(60.0, 0.25, SR));
    let early = |r: &Render| level_at(&r.l, at(DROP - 30.0), at(DROP - 28.0), 60.0, SR);
    let late = |r: &Render| level_at(&r.l, at(DROP - 2.0), at(DROP - 0.1), 60.0, SR);
    assert!(early(&up) > late(&up) + 18.0, "Up: lows leave as the drop nears");
    assert!(late(&down) > early(&down) + 18.0, "Down: lows come back as the drop nears");
}

#[test]
fn no_drop_or_a_stopped_transport_passes_the_sound_through() {
    let input = noise(0.25);
    for (v, playing) in [(params::defaults(), true), (with_drop(params::defaults(), DROP), false)] {
        let mut b = make(v, SR);
        let n = beats_to_frames(8.0, SR);
        let out = render(&mut b, SR, DROP - 4.0, n, 512, playing, &input);
        let lat = b.latency_samples();
        let worst = (lat..n).map(|i| (out.l[i] - input(i - lat).0).abs()).fold(0f32, f32::max);
        assert!(worst < 1e-4, "playing {playing}: off by {worst}");
        let mut m = [0f32; METERS];
        b.meters(&mut m);
        assert_eq!(m[10], if playing { 1.0 } else { 0.0 }, "the no-drop warning meter");
    }
}

// ------------------------------------------------------------------------------ the roll

#[test]
fn the_roll_speeds_up_on_a_grid_that_lands_on_the_drop() {
    let p = presets().into_iter().find(|p| p.name == "Snare Climb").unwrap();
    let mut v = with_drop(preset_values(&p), DROP);
    v[idx::HIT] = 0.0;
    v[idx::GAP] = 0.0;
    v[idx::SWING] = 0.0;
    v[idx::FILL] = 0.0;
    let mut b = make(v, SR);
    let start = DROP - 33.0;
    let frames = beats_to_frames(33.0, SR);
    let dbeat = BPM / (60.0 * SR as f64);
    let mut hits = Vec::new();
    let (mut l, mut r) = ([0f32; 1], [0f32; 1]);
    for i in 0..frames {
        let beat = start + i as f64 * dbeat;
        b.process(&mut l, &mut r, &ProcessCtx { sample_rate: SR, bpm: BPM, beat, playing: true });
        if b.roll.iter().any(|v| v.is_on() && v.age() == 1) {
            hits.push(beat);
        }
    }
    assert!(hits.len() > 20, "{} hits", hits.len());
    // every hit is on the grid that ends on the drop
    for h in &hits {
        let off = ((DROP - h) / 0.125).fract();
        assert!(!(1e-3..=1.0 - 1e-3).contains(&off), "hit at beat {h} is off the 1/32 grid");
    }
    // the steps get shorter and end on 1/32 notes
    let gaps: Vec<f64> = hits.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.first().unwrap() > gaps.last().unwrap());
    for w in gaps.windows(2) {
        assert!(w[1] <= w[0] + 1e-3, "the roll never slows down: {w:?}");
    }
    assert!((gaps.last().unwrap() - 0.125).abs() < 1e-3, "it ends on 1/32 notes");
}

// ------------------------------------------------------------------------------ real-time behaviour

#[test]
fn the_result_does_not_depend_on_block_size() {
    for name in ["Classic Lift", "Snare Climb", "Endless Climb", "Gap and Tail", "Crush Ramp", "Semitone Lift", "Fake Out"] {
        let p = presets().into_iter().find(|p| p.name == name).unwrap();
        let v = with_drop(preset_values(&p), DROP);
        let start = DROP - 20.0;
        let n = beats_to_frames(24.0, SR);
        let reference = render(&mut make(v, SR), SR, start, n, 32, true, &noise(0.2));
        for bs in [1usize, 37, 64, 1000, 4096, 8192] {
            let out = render(&mut make(v, SR), SR, start, n, bs, true, &noise(0.2));
            let worst = (0..n).map(|i| (out.l[i] - reference.l[i]).abs().max((out.r[i] - reference.r[i]).abs())).fold(0f32, f32::max);
            assert!(worst < 1e-5, "{name}: block {bs} differs by {worst}");
        }
    }
}

#[test]
fn the_sound_is_the_same_at_any_sample_rate() {
    // the lows at a given BUILD do not move with the sample rate
    let mut lows = Vec::new();
    for sr in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        let mut b = make(bare(hand(70.0)), sr);
        let n = sr as usize;
        let out = render(&mut b, sr, 0.0, n, 512, true, &sine(100.0, 0.25, sr));
        lows.push(level_at(&out.l, n / 2, n, 100.0, sr));
    }
    for l in &lows {
        assert!((l - lows[0]).abs() < 0.5, "100 Hz at BUILD 70 by sample rate: {lows:?}");
    }
}

#[test]
fn hot_input_stays_under_the_ceiling() {
    for p in presets() {
        let v = with_drop(preset_values(&p), DROP);
        let mut b = make(v, SR);
        let out = render(&mut b, SR, DROP - 34.0, beats_to_frames(40.0, SR), 777, true, &noise(2.0));
        assert!(all_finite(&out), "{}", p.name);
        assert!(peak(&out) <= ceiling() + 1e-4, "{}: {} over {}", p.name, peak(&out), ceiling());
    }
}

#[test]
fn silence_after_a_build_decays_to_true_zero_without_denormals() {
    let mut v = with_drop(params::defaults(), DROP);
    v[idx::TAILS] = 1.0;
    v[idx::SPACE] = 100.0;
    let mut b = make(v, SR);
    let start = DROP - 33.0;
    let drop_frame = beats_to_frames(33.0, SR);
    let src = noise(0.3);
    let input = move |i: usize| if i < drop_frame { src(i) } else { (0.0, 0.0) };
    let out = render(&mut b, SR, start, drop_frame + 20 * 48_000, 4096, true, &input);
    for x in out.l.iter().chain(out.r.iter()) {
        assert!(*x == 0.0 || x.abs() >= f32::MIN_POSITIVE, "subnormal output {x:e}");
    }
    let tail = &out.l[out.l.len() - 48_000..];
    assert!(rms_db(tail) < -140.0, "the tail ends: {} dB", rms_db(tail));
}

#[test]
fn reset_clears_every_sound_and_the_dry_path_starts_over() {
    // a build in full swing: echo, reverb, noise, roll, then reset
    let p = presets().into_iter().find(|p| p.name == "Endless Climb").unwrap();
    let mut v = with_drop(preset_values(&p), DROP);
    v[idx::TAILS] = 1.0;
    let mut b = make(v, SR);
    render(&mut b, SR, DROP - 2.0, beats_to_frames(2.5, SR), 512, true, &noise(0.3));
    b.reset();
    let quiet = render(&mut b, SR, DROP - 2.0, 48_000, 512, false, &|_| (0.0, 0.0));
    assert_eq!(peak(&quiet), 0.0, "nothing rings on after a reset");
    // the dry path is exactly where a fresh one starts
    let v = bare(with_drop(params::defaults(), DROP));
    let mut b = make(v, SR);
    let a = render(&mut b, SR, DROP - 8.0, 48_000, 512, true, &noise(0.2));
    b.reset();
    let c = render(&mut b, SR, DROP - 8.0, 48_000, 512, true, &noise(0.2));
    let worst = a.l.iter().zip(&c.l).map(|(x, y)| (x - y).abs()).fold(0f32, f32::max);
    assert!(worst == 0.0, "reset returns to the same state: off by {worst}");
    // a jump back across the drop fires nothing on the way and stays in range
    let out = render(&mut b, SR, DROP - 30.0, 48_000, 512, true, &noise(0.2));
    assert!(all_finite(&out) && peak(&out) <= ceiling() + 1e-4);
}

#[test]
fn large_and_odd_buffers_are_stable() {
    let v = with_drop(preset_values(&presets().into_iter().find(|p| p.name == "Endless Climb").unwrap()), DROP);
    let mut b = make(v, SR);
    let out = render(&mut b, SR, DROP - 70.0, beats_to_frames(80.0, SR), 16_384, true, &noise(0.5));
    assert!(all_finite(&out));
    assert!(peak(&out) <= ceiling() + 1e-4);
    let mut b = make(v, SR);
    let out = render(&mut b, SR, DROP - 6.0, 30_000, 3, true, &noise(0.5));
    assert!(all_finite(&out));
}

// ------------------------------------------------------------------------------ Wash mode

fn wash_presets() -> Vec<crate::catalog::Preset> {
    presets().into_iter().filter(|p| preset_values(p)[idx::MODE] == 2.0).collect()
}

fn wash(p: &crate::catalog::Preset, amount: f32) -> [f32; MAX_PARAMS] {
    let mut v = preset_values(p);
    v[idx::BUILD] = amount;
    v
}

#[test]
fn wash_presets_are_wash_mode() {
    let ws = wash_presets();
    assert_eq!(ws.len(), 5);
    for p in &ws {
        assert!(p.name.starts_with("Wash "), "{}", p.name);
    }
}

#[test]
fn wash_zero_is_a_clean_pass_through_in_every_flavour() {
    for p in wash_presets() {
        let mut b = make(wash(&p, 0.0), SR);
        let lat = b.latency_samples();
        let input = noise(0.25);
        let n = 24_000;
        let out = render(&mut b, SR, 0.0, n, 256, true, &input);
        let mut worst = 0f32;
        for i in lat..n {
            let (x, y) = input(i - lat);
            worst = worst.max((out.l[i] - x).abs()).max((out.r[i] - y).abs());
        }
        assert!(worst < 1e-4, "{}: WASH 0 changes the sound by {worst}", p.name);
    }
}

#[test]
fn wash_takes_the_lows_away_step_by_step() {
    for p in wash_presets() {
        let mut first = f32::NAN;
        let mut last = f32::INFINITY;
        for amount in [0.0, 25.0, 50.0, 75.0, 100.0] {
            let mut b = make(wash(&p, amount), SR);
            let out = render(&mut b, SR, 0.0, 96_000, 512, true, &sine(60.0, 0.25, SR));
            let lvl = level_at(&out.l, 48_000, 96_000, 60.0, SR);
            assert!(lvl <= last + 0.1, "{} at WASH {amount}: 60 Hz at {lvl} dB, was {last}", p.name);
            if amount == 0.0 {
                first = lvl;
            }
            last = lvl;
        }
        assert!(last < first - 20.0, "{}: 60 Hz at WASH 100 is {last} dB, at 0 {first} dB", p.name);
    }
}

#[test]
fn wash_is_never_louder_than_the_dry_sound() {
    let input = noise(0.25);
    let dry = render(&mut make(wash(&wash_presets()[0], 0.0), SR), SR, 0.0, 96_000, 512, true, &input);
    let dry_lvl = rms_db(&dry.l[48_000..]).max(rms_db(&dry.r[48_000..]));
    for p in wash_presets() {
        for amount in [10.0, 25.0, 50.0, 75.0, 100.0] {
            let out = render(&mut make(wash(&p, amount), SR), SR, 0.0, 96_000, 512, true, &input);
            let lvl = rms_db(&out.l[48_000..]).max(rms_db(&out.r[48_000..]));
            assert!(lvl <= dry_lvl + 0.2, "{} at WASH {amount}: {lvl} dB, dry {dry_lvl} dB", p.name);
            assert!(peak(&out) <= ceiling() + 1e-4, "{} at WASH {amount}: peak {}", p.name, peak(&out));
        }
    }
}

/// Washes noise in at 100 for two seconds, then turns WASH back to 0 and stops the input.
fn wash_and_let_go(p: &crate::catalog::Preset, tails: f32, input: &dyn Fn(usize) -> (f32, f32), stop_input: bool) -> (Render, usize) {
    let mut v = wash(p, 100.0);
    v[idx::TAILS] = tails;
    let mut b = make(v, SR);
    let n1 = 96_000;
    let mut out = render(&mut b, SR, 0.0, n1, 512, true, input);
    v[idx::BUILD] = 0.0;
    b.set_params(&block(v));
    let rest = render(&mut b, SR, n1 as f64 * BPM / (60.0 * SR as f64), 3 * 48_000, 512, true, &|i| {
        if stop_input {
            (0.0, 0.0)
        } else {
            input(n1 + i)
        }
    });
    out.l.extend(rest.l);
    out.r.extend(rest.r);
    (out, n1 + b.latency_samples())
}

#[test]
fn wash_snaps_back_on_cut_and_rings_a_bar_on_keep() {
    let p = wash_presets().into_iter().find(|p| p.name == "Wash Long").unwrap();
    let src = noise(0.2);
    let (cut, at) = wash_and_let_go(&p, 0.0, &src, true);
    let (keep, _) = wash_and_let_go(&p, 1.0, &src, true);
    let bar = beats_to_frames(4.0, SR);
    let cut_lvl = rms_db(&cut.l[at + 9_600..at + bar / 2]);
    let keep_lvl = rms_db(&keep.l[at + 9_600..at + bar / 2]);
    assert!(cut_lvl < -70.0, "Cut: {cut_lvl} dB 200 ms after WASH went back to 0");
    assert!(keep_lvl > -40.0, "Keep: {keep_lvl} dB in the bar after WASH went back to 0");
    let later = rms_db(&keep.l[at + bar + 24_000..at + bar + 48_000]);
    assert!(later < -60.0, "Keep after its bar: {later} dB");
}

#[test]
fn wash_returns_without_a_click() {
    let p = wash_presets().into_iter().find(|p| p.name == "Wash Easy").unwrap();
    let src = sine(220.0, 0.25, SR);
    for tails in [0.0, 1.0] {
        let (out, _) = wash_and_let_go(&p, tails, &src, false);
        let d2 = (2..out.l.len()).map(|i| (out.l[i] - 2.0 * out.l[i - 1] + out.l[i - 2]).abs()).fold(0f32, f32::max);
        assert!(d2 < 0.01, "tails {tails}: jump of {d2}");
    }
}

#[test]
fn wash_leaves_air_roll_and_the_hit_out() {
    let p = wash_presets().into_iter().find(|p| p.name == "Wash Easy").unwrap();
    let mut v = wash(&p, 100.0);
    v[idx::AIR] = 100.0;
    v[idx::TONE] = 1.0;
    v[idx::ROLL] = 100.0;
    v[idx::HIT] = voices::IMPACT as f32;
    let mut b = make(with_drop(v, DROP), SR);
    let out = render(&mut b, SR, DROP - 8.0, beats_to_frames(16.0, SR), 512, true, &|_| (0.0, 0.0));
    assert!(peak(&out) == 0.0, "Wash on silence makes sound: peak {}", peak(&out));
}

// ------------------------------------------------------------------------------ stages 2 and 3

/// Hand mode with only the module under test (no Sweep either).
fn solo(build: f32, set: &[(usize, f32)]) -> [f32; MAX_PARAMS] {
    let mut v = bare(hand(build));
    v[idx::SWEEP] = 0.0;
    for (i, x) in set {
        v[*i] = *x;
    }
    v
}

/// Frequency of a sine-like signal from its rising zero crossings.
fn pitch_hz(x: &[f32], sr: f32) -> f32 {
    let ups: Vec<usize> = (1..x.len()).filter(|&i| x[i - 1] <= 0.0 && x[i] > 0.0).collect();
    if ups.len() < 3 {
        return 0.0;
    }
    (ups.len() - 1) as f32 * sr / (ups[ups.len() - 1] - ups[0]) as f32
}

#[test]
fn crush_at_zero_is_a_clean_pass_through_and_never_louder() {
    let input = noise(0.25);
    let n = 48_000;
    for voice in 0..4 {
        // module up, BUILD 0
        let mut b = make(solo(0.0, &[(idx::CRUSH, 100.0), (idx::VOICE, voice as f32)]), SR);
        let lat = b.latency_samples();
        let out = render(&mut b, SR, 0.0, n, 256, true, &input);
        let worst = (lat..n).map(|i| (out.l[i] - input(i - lat).0).abs()).fold(0f32, f32::max);
        assert!(worst < 1e-4, "voice {voice}: Crush at BUILD 0 changes the sound by {worst}");
        // at the top: crushed, never louder
        let mut b = make(solo(100.0, &[(idx::CRUSH, 100.0), (idx::VOICE, voice as f32)]), SR);
        let out = render(&mut b, SR, 0.0, n, 256, true, &input);
        let dry: Vec<f32> = (0..n).map(|i| input(i).0).collect();
        let (o, d) = (rms_db(&out.l[n / 2..]), rms_db(&dry[n / 2..]));
        assert!(o <= d + 0.5, "voice {voice}: crushed {o} dB, dry {d} dB");
        assert!(o > d - 12.0, "voice {voice}: crushed far too quiet, {o} dB");
        assert!(all_finite(&out) && peak(&out) <= ceiling() + 1e-4);
    }
}

#[test]
fn crush_lowers_the_sample_rate_as_it_rises() {
    // a 3 kHz tone held at a 4 kHz rate folds down to 1 kHz
    let input = sine(3000.0, 0.25, SR);
    let n = 48_000;
    let image = |build: f32| {
        let mut b = make(solo(build, &[(idx::CRUSH, 100.0)]), SR);
        let out = render(&mut b, SR, 0.0, n, 512, true, &input);
        level_at(&out.l, n / 2, n, 1000.0, SR)
    };
    let (off, top) = (image(0.0), image(100.0));
    assert!(off < -90.0, "no 1 kHz image at BUILD 0: {off} dB");
    assert!(top > -40.0, "a clear 1 kHz image at the top: {top} dB");
}

/// Bars mode, only Pitch, no gap.
fn pitch_build(mode: f32) -> [f32; MAX_PARAMS] {
    let mut v = bare(with_drop(params::defaults(), DROP));
    v[idx::SWEEP] = 0.0;
    v[idx::GAP] = 0.0;
    v[idx::PITCH] = 100.0;
    v[idx::PITCH_MODE] = mode;
    v
}

#[test]
fn pitch_glides_up_an_octave_and_is_back_exactly_at_the_drop() {
    let v = pitch_build(0.0);
    let mut b = make(v, SR);
    let lat = b.latency_samples();
    let start = DROP - 36.0;
    let input = sine(440.0, 0.25, SR);
    let out = render(&mut b, SR, start, beats_to_frames(44.0, SR), 333, true, &input);
    let at = |beat: f64| beats_to_frames(beat - start, SR) + lat;
    let before = pitch_hz(&out.l[at(DROP - 34.0)..at(DROP - 33.0)], SR);
    let top = pitch_hz(&out.l[at(DROP - 0.4)..at(DROP - 0.05)], SR);
    let after = pitch_hz(&out.l[at(DROP + 0.5)..at(DROP + 2.0)], SR);
    assert!((before - 440.0).abs() < 3.0, "before the build: {before} Hz");
    assert!(top > 440.0 * 2f32.powf(11.0 / 12.0) && top < 900.0, "near the drop: {top} Hz");
    assert!((after - 440.0).abs() < 3.0, "after the drop: {after} Hz");
    // from a beat after the drop on, the sound is the input again, sample for sample
    let from = at(DROP + 0.25);
    let worst = (from..out.l.len()).map(|i| (out.l[i] - input(i - lat).0).abs()).fold(0f32, f32::max);
    assert!(worst < 1e-4, "after the drop the sound differs by {worst}");
    let d2 = (2..out.l.len()).map(|i| (out.l[i] - 2.0 * out.l[i - 1] + out.l[i - 2]).abs()).fold(0f32, f32::max);
    assert!(d2 < 0.03, "click of {d2}");
}

#[test]
fn pitch_step_goes_up_one_semitone_for_the_last_bar() {
    let mut b = make(pitch_build(1.0), SR);
    let lat = b.latency_samples();
    let start = DROP - 36.0;
    let out = render(&mut b, SR, start, beats_to_frames(40.0, SR), 512, true, &sine(440.0, 0.25, SR));
    let at = |beat: f64| beats_to_frames(beat - start, SR) + lat;
    let before = pitch_hz(&out.l[at(DROP - 7.0)..at(DROP - 5.0)], SR);
    let last = pitch_hz(&out.l[at(DROP - 3.5)..at(DROP - 0.5)], SR);
    assert!((before - 440.0).abs() < 3.0, "before the last bar: {before} Hz");
    let semi = 440.0 * 2f32.powf(1.0 / 12.0);
    assert!((last - semi).abs() < 3.0, "the last bar: {last} Hz, wanted {semi}");
}

#[test]
fn keep_lows_leaves_the_bass_where_it_is() {
    let n = 48_000;
    let input = sine(50.0, 0.25, SR);
    let low = |keep: f32| {
        let mut b = make(solo(100.0, &[(idx::PITCH, 100.0), (idx::KEEP_LOWS, keep)]), SR);
        let out = render(&mut b, SR, 0.0, n, 512, true, &input);
        level_at(&out.l, n / 2, n, 50.0, SR)
    };
    let dry = -12.04;
    let (kept, moved) = (low(1.0), low(0.0));
    assert!((kept - dry).abs() < 1.0, "Keep lows on: 50 Hz at {kept} dB");
    assert!(moved < dry - 15.0, "Keep lows off: 50 Hz moved up, left {moved} dB");
}

#[test]
fn glue_lifts_quiet_detail_as_the_build_rises() {
    let n = 96_000;
    let input = sine(300.0, 0.01, SR); // -40 dB
    let lvl = |build: f32| {
        let mut b = make(solo(build, &[(idx::GLUE, 100.0)]), SR);
        let out = render(&mut b, SR, 0.0, n, 512, true, &input);
        rms_db(&out.l[n / 2..])
    };
    let dry = rms_db(&(0..n / 2).map(|i| input(i).0).collect::<Vec<_>>());
    let (off, top) = (lvl(0.0), lvl(100.0));
    assert!((off - dry).abs() < 0.3, "Glue at BUILD 0: {off} dB vs {dry} dB");
    assert!(top > dry + 3.0, "Glue at the top lifts quiet detail: {top} dB vs {dry} dB");
}

#[test]
fn pump_motion_and_stutter_follow_the_build_change_the_sound_and_leave_after_the_drop() {
    let mut v = bare(with_drop(params::defaults(), DROP));
    v[idx::SWEEP] = 0.0;
    v[idx::GAP] = 0.0;
    v[idx::PUMP] = 100.0;
    v[idx::MOTION] = 100.0;
    v[idx::STUTTER] = 1.0; // last bar
    v[idx::TAPE] = 2.0; // 1/2 beat
    v[idx::REVERSE] = 1.0;
    v[idx::FAKE] = 1.0;
    let mut b = make(v, SR);
    let tl = b.s.timeline().unwrap();
    let t = |beat: f64| b.targets(beat, Some(&tl), true);
    // Pump: deepest and fastest (1/32 note) at the top
    let top = t(DROP - 0.01);
    assert!(top.pump.depth > 0.95 && top.pump.rate_beats == 0.125, "{:?}", top.pump);
    assert!(t(DROP - 30.0).pump.depth < top.pump.depth);
    assert!((top.motion.mix - 0.4).abs() < 0.02, "{:?}", top.motion);
    // Stutter: off before the last bar, 1/4 note slices at its start, 1/64 at the drop
    assert_eq!(t(DROP - 4.5).stutter.slice_beats, 0.0);
    assert_eq!(t(DROP - 3.9).stutter.slice_beats, 1.0);
    assert_eq!(t(DROP - 0.1).stutter.slice_beats, 0.0625);
    assert!(t(DROP - 0.1).stutter.reverse);
    assert_eq!(t(DROP - 3.9).stutter.from_beat, DROP - 4.0);
    // the tape stops over the last half beat
    assert_eq!(t(DROP - 0.6).stutter.tape, 0.0);
    assert!((t(DROP - 0.25).stutter.tape - 0.5).abs() < 1e-6);
    // the fake drop is the last bar, and nothing is left after the drop
    assert!(t(DROP - 1.0).stutter.half_time && !t(DROP - 4.5).stutter.half_time);
    assert_eq!(t(DROP + 0.5).stutter, StutterTargets::default());
    assert_eq!(t(DROP + 0.5).pump, PumpTargets::default());
    // the modules make sound: near the drop the output is far from the input; after the drop
    // it is the input again (late by Build's latency and the time engine's 2-sample read)
    let lat = b.latency_samples() + crate::dsp::shared::timefx::LATENCY;
    let input = noise(0.2);
    let start = DROP - 36.0;
    let out = render(&mut b, SR, start, beats_to_frames(40.0, SR), 512, true, &input);
    let at = |beat: f64| beats_to_frames(beat - start, SR);
    let diff = |a: usize, z: usize| (a..z).map(|i| (out.l[i] - input(i - lat).0).abs()).fold(0f32, f32::max);
    let near = diff(at(DROP - 2.0), at(DROP - 0.05));
    assert!(near > 0.1, "near the drop Pump, Motion and Stutter change the sound: {near}");
    let after = diff(at(DROP + 1.5), out.l.len());
    assert!(after < 1e-3, "after the drop they leave the sound alone: {after}");
    assert!(out.l.iter().all(|x| x.is_finite()));
}

#[test]
fn trigger_mode_starts_at_the_next_bar_line_and_drops_length_bars_later() {
    let mut v = params::defaults();
    v[idx::MODE] = 3.0;
    v[idx::SONG_BAR] = 4.0;
    // Bars mode ignores a trigger
    let mut bars = make(with_drop(params::defaults(), DROP), SR);
    bars.trigger(5.3);
    assert_eq!(bars.trig_drop, None);
    let mut b = make(v, SR);
    let input = sine(60.0, 0.25, SR);
    // nothing happens until a trigger
    let lat = b.latency_samples();
    let out = render(&mut b, SR, 0.0, beats_to_frames(5.0, SR), 512, true, &input);
    let worst = (lat..out.l.len()).map(|i| (out.l[i] - input(i - lat).0).abs()).fold(0f32, f32::max);
    assert!(worst < 1e-4, "before a trigger Build passes the sound through: {worst}");
    b.trigger(5.3);
    assert_eq!(b.trig_drop, Some(8.0 + 32.0), "starts at bar line 8, drops 8 bars later");
    let start = 5.0;
    let out = render(&mut b, SR, start, beats_to_frames(46.0, SR), 512, true, &input);
    let at = |beat: f64| beats_to_frames(beat - start, SR) + lat;
    let early = level_at(&out.l, at(6.0), at(7.5), 60.0, SR);
    let late = level_at(&out.l, at(36.0), at(37.0), 60.0, SR);
    let after = level_at(&out.l, at(45.0), at(49.0), 60.0, SR);
    assert!((early + 12.04).abs() < 0.5, "before the build starts: {early} dB");
    assert!(late < -30.0, "near the drop the lows are gone: {late} dB");
    assert!((after + 12.04).abs() < 0.5, "after the drop: {after} dB");
}

#[test]
fn in_key_moves_the_riser_to_the_song_key() {
    let offset = |in_key: f32, key: Option<i32>| {
        let mut v = params::defaults();
        v[idx::IN_KEY] = in_key;
        v[idx::SONG_KEY] = key.map_or(0.0, |k| (k + 1) as f32);
        make(v, SR).key_offset()
    };
    assert_eq!(offset(1.0, Some(9)), 0.0, "A stays");
    assert_eq!(offset(1.0, Some(0)), 3.0, "C: up 3");
    assert_eq!(offset(1.0, Some(4)), -5.0, "E: down 5");
    assert_eq!(offset(1.0, Some(3)), -6.0, "D#: down 6");
    assert_eq!(offset(0.0, Some(0)), 0.0, "In key off");
    assert_eq!(offset(1.0, None), 0.0, "no key known");
}
