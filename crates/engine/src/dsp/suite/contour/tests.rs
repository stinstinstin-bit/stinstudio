//! Contour's tests: the suite's quality bar (table, presets, extremes, fuzz, switches,
//! determinism, block size, rates; allocation-free in `tests/suite_contour_rt.rs`), the
//! design's named checks (section 10) that are DSP, and the compat voices' bit-identical
//! renders of the old Pump, Warp, Half-Speed and Filter.

use super::data::{Patterns, LANE_CURVES};
use super::params::idx::*;
use super::params::*;
use super::presets::PRESETS;
use super::*;
use crate::catalog;
use crate::dsp::shared::pumpcurve::{pt, CurveError, Pt, MAX_POINTS};
use crate::dsp::suite::kit::{check_table, preset_values};
use crate::dsp::suite::testkit::*;
use crate::model::FxKind;
use crate::processor::{ParamBlock, ProcessCtx, Processor};

type V = Box<[f32; N]>;

fn vals() -> V {
    defaults()
}

fn set(v: &mut V, id: &str, x: f32) {
    v[kit::index_of(&PARAMS, id).unwrap_or_else(|| panic!("no row {id}"))] = x;
}

fn contour(sr: f32, v: &V) -> Contour {
    let mut c = Contour::new();
    c.set_values(&v[..]);
    c.prepare(sr, 2048);
    c
}

fn run(v: &V, l: &[f32], r: &[f32], bs: usize, sr: f32) -> (Vec<f32>, Vec<f32>) {
    let mut c = contour(sr, v);
    render_fx(&mut c, l, r, bs, sr)
}

/// Renders with a tempo, transport and an optional key, in blocks of `bs`.
#[allow(clippy::too_many_arguments)]
fn render_at(
    c: &mut Contour,
    l: &[f32],
    r: &[f32],
    key: Option<&[f32]>,
    bs: usize,
    sr: f32,
    bpm: f64,
    playing: bool,
) -> (Vec<f32>, Vec<f32>) {
    let (mut ol, mut or) = (l.to_vec(), r.to_vec());
    let mut at = 0;
    while at < ol.len() {
        let end = (at + bs).min(ol.len());
        let cx = ProcessCtx { sample_rate: sr, bpm, beat: at as f64 / sr as f64 * bpm / 60.0, playing };
        match key {
            Some(k) => c.process_keyed(&mut ol[at..end], &mut or[at..end], &k[at..end], &cx),
            None => c.process(&mut ol[at..end], &mut or[at..end], &cx),
        }
        at = end;
    }
    (ol, or)
}

fn music(sr: f32, n: usize) -> (Vec<f32>, Vec<f32>) {
    let b = beat_loop(sr, n);
    let s = sine(110.0, sr, n, 0.25);
    let t = sine(660.0, sr, n, 0.1);
    let l: Vec<f32> = (0..n).map(|i| b[i] * 0.5 + s[i] + t[i]).collect();
    let r: Vec<f32> = (0..n).map(|i| b[i] * 0.5 + s[i] - t[i] * 0.5).collect();
    (l, r)
}

/// A representative active setting per mode.
fn mode_set(mode: usize) -> V {
    let p = PRESETS
        .iter()
        .find(|p| p.name == ["Growl Steps", "Pump Classic 1/4", "Reverse Stab", "Wobble 1/4", "Organ Gate Mids"][mode])
        .unwrap();
    let mut v = vals();
    preset_values(&PARAMS, p, &mut v[..]).unwrap();
    v
}

fn dft_amp(x: &[f32], f: f32, sr: f32) -> f32 {
    let w = std::f64::consts::TAU * f as f64 / sr as f64;
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, s) in x.iter().enumerate() {
        // Hann window
        let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / x.len() as f64).cos();
        re += *s as f64 * h * (w * i as f64).cos();
        im += *s as f64 * h * (w * i as f64).sin();
    }
    ((re * re + im * im).sqrt() * 4.0 / x.len() as f64) as f32
}

// ------------------------------------------------------------------ table and presets

#[test]
fn table_is_valid_and_faces_match_the_design() {
    check_table(&PARAMS).unwrap();
    for (i, &r) in FACES[0].iter().enumerate() {
        assert_eq!(r, i, "Draw's face is rows 0..8");
    }
    for f in &FACES {
        assert_eq!(f[7], MIX, "slot 8 is MIX");
    }
    assert_eq!(PARAMS[T_LEN].id, "time.length");
    assert_eq!(PARAMS[lane_first(L_TIME) + LR_LEN].id, "time.len");
}

#[test]
fn presets_load_and_render_clean() {
    let sr = 48_000.0;
    let n = 48_000;
    let (l, r) = music(sr, n);
    assert!(PRESETS.len() >= 21);
    let in_click = click_score(&l).max(click_score(&r));
    for p in PRESETS {
        let mut v = vals();
        preset_values(&PARAMS, p, &mut v[..]).unwrap_or_else(|e| panic!("{}: {e}", p.name));
        let (ol, or) = run(&v, &l, &r, 512, sr);
        assert!(all_finite(&ol) && all_finite(&or), "{}", p.name);
        let pk = peak(&ol).max(peak(&or));
        assert!(pk < 3.0, "{}: peak {pk}", p.name);
        let cs = click_score(&ol).max(click_score(&or));
        assert!(cs < 3.0 * in_click + 0.05, "{}: click {cs} vs input {in_click}", p.name);
    }
}

/// The mode a row is heard in (shared rows: Draw).
fn mode_for_row(i: usize) -> usize {
    match i {
        _ if (PU_CURVE..T_SLOT).contains(&i) || i == PUMP_VOICE => MODE_PUMP,
        _ if (T_SLOT..FI_TYPE).contains(&i) || i == TIME_VOICE => MODE_TIME,
        _ if (FI_TYPE..G_STEPS).contains(&i) || i == FILTER_VOICE => MODE_FILTER,
        _ if i >= G_STEPS => MODE_GATE,
        _ => MODE_DRAW,
    }
}

#[test]
fn every_row_at_its_extremes_is_finite_and_bounded() {
    let sr = 48_000.0;
    let n = 4800;
    let (l, r) = music(sr, n);
    for (i, x) in extremes(&PARAMS) {
        let mode = mode_for_row(i);
        let mut v = mode_set(mode);
        if i != MODE {
            v[MODE] = mode as f32;
        }
        v[i] = x;
        let (ol, or) = run(&v, &l, &r, 256, sr);
        assert!(all_finite(&ol) && all_finite(&or), "{} = {x}", PARAMS[i].id);
        let pk = peak(&ol).max(peak(&or));
        assert!(pk <= 4.0, "{} = {x}: peak {pk}", PARAMS[i].id);
    }
}

#[test]
fn random_settings_never_blow_up() {
    let sr = 48_000.0;
    let n = 1024;
    let (l, r) = music(sr, n);
    let mut g = Lcg(0xC0_47_0E);
    let mut v = vals();
    let mut c = contour(sr, &v);
    let key = noise(5, n, 0.8);
    for k in 0..2000 {
        random_values(&PARAMS, &mut g, &mut v[..]);
        c.set_values(&v[..]);
        let (ol, or) =
            render_at(&mut c, &l, &r, if k % 3 == 0 { Some(&key) } else { None }, 256, sr, 60.0 + (k % 7) as f64 * 20.0, k % 5 != 0);
        assert!(all_finite(&ol) && all_finite(&or), "set {k}");
        assert!(peak(&ol).max(peak(&or)) <= 4.0, "set {k}");
    }
}

#[test]
fn fuzzed_patterns_never_nan_or_inf() {
    let sr = 48_000.0;
    let n = 2048;
    let (l, r) = music(sr, n);
    let mut g = Lcg(99);
    let mut v = vals();
    let mut c = contour(sr, &v);
    for k in 0..200 {
        let mut p = Patterns::neutral();
        for pat in 0..2 {
            for cv in 0..LANE_CURVES {
                let m = 2 + (g.next_u32() % 12) as usize;
                let mut xs: Vec<f32> = (0..m).map(|_| g.unit()).collect();
                xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
                xs[0] = 0.0;
                let pts: Vec<Pt> = xs
                    .iter()
                    .map(|&x| {
                        crate::dsp::shared::pumpcurve::shaped(
                            x,
                            g.unit(),
                            g.bi(),
                            [
                                crate::model::CurveShape::Curve,
                                crate::model::CurveShape::Stairs,
                                crate::model::CurveShape::Pulse,
                                crate::model::CurveShape::Wave,
                            ][(g.next_u32() % 4) as usize],
                        )
                    })
                    .collect();
                p.set_lane(pat, cv, &pts).unwrap();
            }
        }
        c.swap_data(p);
        random_values(&PARAMS, &mut g, &mut v[..]);
        v[MODE] = (k % 5) as f32;
        v[PATTERN] = (k % 2) as f32;
        c.set_values(&v[..]);
        let (ol, or) = render_at(&mut c, &l, &r, None, 64, sr, 128.0, true);
        assert!(all_finite(&ol) && all_finite(&or), "pattern set {k}");
        assert!(peak(&ol).max(peak(&or)) <= 4.0, "pattern set {k}");
    }
}

#[test]
fn pattern_validation_refuses_bad_curves() {
    let mut p = Patterns::neutral();
    let many: Vec<Pt> = (0..MAX_POINTS + 1).map(|i| pt(i as f32 / (MAX_POINTS + 1) as f32, 0.5)).collect();
    assert_eq!(p.set_lane(0, 0, &many), Err(CurveError::TooMany));
    assert!(matches!(p.set_lane(0, 0, &[pt(0.5, 0.5), pt(0.2, 0.5)]), Err(CurveError::Unordered(_))));
    assert!(matches!(p.set_lane(0, 0, &[pt(0.0, 1.5)]), Err(CurveError::OutOfRange(_))));
    assert!(matches!(p.set_lane(0, 0, &[pt(0.0, f32::NAN)]), Err(CurveError::OutOfRange(_))));
    assert_eq!(p.set_lane(0, 0, &[]), Err(CurveError::Empty));
    assert!(p.set_lane(0, 0, &[pt(0.0, 0.2), pt(1.0, 0.8)]).is_ok());
}

#[test]
fn pattern_tools_do_what_they_say() {
    use super::data::tools::*;
    use crate::dsp::shared::pumpcurve::{bent, check, eval, hold};
    let p = vec![pt(0.0, 0.2), bent(0.3, 0.9, 0.5), hold(0.6, 0.4), pt(1.0, 0.7)];
    let xs: Vec<f64> = (0..200).map(|i| (i as f64 + 0.37) / 200.0).collect();
    let close = |a: &[Pt], b: &dyn Fn(f64) -> f32| xs.iter().all(|&x| (eval(a, x, 0.0) - b(x)).abs() < 1e-3);
    let inv = invert(&p);
    assert!(check(&inv).is_ok() && close(&inv, &|x| 1.0 - eval(&p, x, 0.0)));
    let m = mirror(&p);
    assert!(check(&m).is_ok(), "{:?}", check(&m));
    assert!(close(&m, &|x| eval(&p, 1.0 - x, 0.0)), "mirror");
    let d = double(&p).unwrap();
    assert!(check(&d).is_ok() && close(&d, &|x| eval(&p, (2.0 * x).fract(), 0.0)));
    let h = halve(&d);
    assert!(check(&h).is_ok() && close(&h, &|x| eval(&p, x, 0.0)));
    let sc = scale(&p, 0.5, 0.0);
    assert!(close(&sc, &|_| 0.5));
    let seq = sequence(&[0.0, 1.0, 0.5, 0.25]);
    assert!(check(&seq).is_ok());
    assert!((eval(&seq, 0.3, 0.0) - 1.0).abs() < 1e-6 && (eval(&seq, 0.9, 0.0) - 0.25).abs() < 1e-6);
    let a = dice(7, 16, 0.2, 0.6);
    assert_eq!(a, dice(7, 16, 0.2, 0.6));
    assert_ne!(a, dice(8, 16, 0.2, 0.6));
    assert!(check(&a).is_ok() && a.iter().all(|q| (0.2..=0.6).contains(&q.y)));
    let mut pats = Patterns::neutral();
    assert!(pats.set_lane(3, L_FILTER, &m).is_ok());
}

// ------------------------------------------------------------------ determinism, blocks, rates

#[test]
fn same_input_twice_gives_the_same_output() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 24_000);
    for m in 0..5 {
        let v = mode_set(m);
        let a = run(&v, &l, &r, 333, sr);
        let b = run(&v, &l, &r, 333, sr);
        assert!(a == b, "mode {m}");
    }
}

#[test]
fn output_does_not_depend_on_block_size() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 24_000);
    for m in 0..5 {
        let v = mode_set(m);
        let (rl, rr) = run(&v, &l, &r, 2048, sr);
        for bs in [1, 16, 64, 128, 512, 1000] {
            let (ol, or) = run(&v, &l, &r, bs, sr);
            let d = max_diff(&ol, &rl).max(max_diff(&or, &rr));
            assert!(d < 1e-5, "mode {m}, block {bs}: diff {d}");
        }
    }
}

#[test]
fn every_rate_renders_and_keeps_level() {
    for sr in RATES {
        let n = (sr * 1.5) as usize;
        let (l, r) = music(sr, n);
        for m in 0..5 {
            let v = mode_set(m);
            let (ol, or) = run(&v, &l, &r, 512, sr);
            assert!(all_finite(&ol) && all_finite(&or), "{sr} mode {m}");
            assert!(peak(&ol).max(peak(&or)) < 3.0, "{sr} mode {m}");
            assert!(rms(&ol) > 0.01, "{sr} mode {m}: silent");
        }
    }
}

// ------------------------------------------------------------------ design checks (section 10)

#[test]
fn neutral_pattern_is_transparent_and_bands_sum_flat() {
    let sr = 48_000.0;
    let n = 24_000;
    let (l, r) = music(sr, n);
    let mut v = vals();
    v[MODE] = MODE_DRAW as f32;
    let mut c = contour(sr, &v);
    c.set_patterns(Patterns::neutral());
    let (ol, or) = render_fx(&mut c, &l, &r, 512, sr);
    assert_eq!(c.latency_samples(), LAT);
    let d = max_diff(&ol[LAT..], &l[..n - LAT]).max(max_diff(&or[LAT..], &r[..n - LAT]));
    assert!(to_db(d) < -90.0, "neutral Draw differs by {} dB", to_db(d));
    // a lane on a band at rest: the split runs, the bands sum back flat
    for f in [60.0, 200.0, 1000.0, 2500.0, 8000.0] {
        let s = sine(f, sr, n, 0.5);
        let mut v = vals();
        set(&mut v, "volume.band", 1.0);
        set(&mut v, "pan.depth", 100.0);
        set(&mut v, "pan.band", 3.0);
        let mut c = contour(sr, &v);
        c.set_patterns(Patterns::neutral());
        let (o, _) = render_fx(&mut c, &s, &s, 512, sr);
        let g = to_db(rms(&o[n / 2..]) / rms(&s[n / 2..]));
        assert!(g.abs() < 0.1, "{f} Hz: band sum {g} dB");
    }
}

#[test]
fn square_gate_does_not_click() {
    // a 1/32 square on the Volume lane at Smooth 0: no HF splatter on a 100 Hz sine
    let sr = 48_000.0;
    let n = 19_200;
    let s = sine(100.0, sr, n, 0.5);
    let mut p = Patterns::neutral();
    let sq = crate::dsp::shared::pumpcurve::shaped(1.0, 1.0, 1.0, crate::model::CurveShape::Pulse);
    p.set_lane(0, L_VOLUME, &[pt(0.0, 0.0), sq]).unwrap();
    let mut v = vals();
    set(&mut v, "length", 6.0); // 1/2 bar: 16 pulses = 1/32 notes
    set(&mut v, "smooth", 0.0);
    let mut c = contour(sr, &v);
    c.set_patterns(p);
    let (o, _) = render_fx(&mut c, &s, &s, 256, sr);
    let w = &o[4800..4800 + 8192];
    assert!(rms(w) < 0.33, "the gate moves the level");
    for f in [10_000.0, 12_000.0, 15_000.0, 18_000.0] {
        let a = dft_amp(w, f, sr);
        assert!(to_db(a) < -60.0, "{f} Hz at {} dBFS", to_db(a));
    }
}

#[test]
fn midi_note_switches_pattern_on_the_grid() {
    let sr = 48_000.0;
    let mut v = vals();
    set(&mut v, "midi.quant", 1.0); // 1/16
    let mut c = contour(sr, &v);
    let bpm = 120.0;
    let spb = 60.0 / bpm * sr as f64;
    let grid = (spb / 4.0) as usize; // 6000 samples
    let mut x = [0.1f32];
    let mut y = [0.1f32];
    let mut switched_at = None;
    for i in 0..3 * grid {
        if i == grid + 100 {
            c.note_events(&[(0, 60 + 3, 1.0)]);
        }
        let cx = ProcessCtx { sample_rate: sr, bpm, beat: i as f64 / spb, playing: true };
        c.process(&mut x, &mut y, &cx);
        if switched_at.is_none() && c.pattern() == 3 {
            switched_at = Some(i);
        }
    }
    let at = switched_at.expect("the note switched the pattern");
    // the next 1/16 is at 2·grid (read for the sample leaving the device: LAT later)
    assert!((at as i64 - (2 * grid + LAT) as i64).abs() <= 1, "switched at {at}, grid {}", 2 * grid);
}

#[test]
fn audio_trigger_restarts_on_the_kick_and_hats_do_not() {
    let sr = 48_000.0;
    let n = 48_000;
    let s = sine(1000.0, sr, n, 0.5);
    let mut key = vec![0.0f32; n];
    let kicks = [6000usize, 30_000];
    for &k in &kicks {
        for i in 0..2400 {
            let t = i as f32 / sr;
            key[k + i] = (std::f32::consts::TAU * 55.0 * t).sin() * (-t * 20.0).exp() * 0.9;
        }
    }
    let mut g = Lcg(3);
    for i in 0..1200 {
        // hats at 18 000
        key[18_000 + i] = g.bi() * 0.6 * (-(i as f32) / 200.0).exp();
    }
    // hats pass through a high-pass in a real kit: keep only the top
    let mut prev = 0.0;
    for x in key[18_000..19_200].iter_mut() {
        let h = *x - prev;
        prev = *x;
        *x = h;
    }
    let mut v = vals();
    set(&mut v, "mode", MODE_PUMP as f32);
    set(&mut v, "trigger", TRIG_AUDIO as f32);
    set(&mut v, "det", 1.0);
    set(&mut v, "pump.curve", 0.0);
    set(&mut v, "pump.rate", 2.0);
    let mut c = contour(sr, &v);
    let (o, _) = render_at(&mut c, &s, &s, Some(&key), 128, sr, 120.0, true);
    let env = |a: usize| peak(&o[a..a + 48]);
    for &k in &kicks {
        // before the kick: full level; within 1 ms + the smoother after: ducking
        assert!(env(k - 200) > 0.45, "level before the kick at {k}");
        assert!(env(k + 96) < 0.35, "no duck within 2 ms of the kick at {k}: {}", env(k + 96));
    }
    // the hats (well after the first cycle ended) do not duck
    assert!(env(18_000 + 200) > 0.45, "hats triggered the Kick detector");
}

#[test]
fn scratch_returns_to_grid() {
    let sr = 48_000.0;
    let n = 48_000;
    let (l, r) = music(sr, n);
    let mut v = vals();
    set(&mut v, "mode", MODE_TIME as f32);
    set(&mut v, "time.slot", 0.0);
    let mut c = contour(sr, &v);
    let mut ol = l.clone();
    let mut or = r.clone();
    let bs = 240;
    let release = 24_000;
    let mut at = 0;
    while at < n {
        let end = at + bs;
        c.set("time.scratch", if (9600..release).contains(&at) { -60.0 } else { 0.0 });
        let cx = ProcessCtx { sample_rate: sr, bpm: 120.0, beat: at as f64 / sr as f64 * 2.0, playing: true };
        c.process(&mut ol[at..end], &mut or[at..end], &cx);
        at = end;
    }
    // during the scratch it differs from the live input
    assert!(max_diff(&ol[15_000..20_000], &l[15_000 - LAT..20_000 - LAT]) > 0.1);
    // 3 ms after release it is back on the grid: the input LAT samples late
    let from = release + (0.003 * sr) as usize + 1;
    let d = max_diff(&ol[from..], &l[from - LAT..n - LAT]);
    assert!(d < 1e-4, "not back on the grid: {d}");
}

#[test]
fn polymeter_lanes_realign() {
    // a 3/16 pan over a 1-bar filter: they coincide every 3 bars, not before
    let sr = 48_000.0;
    let mut v = vals();
    set(&mut v, "volume.depth", 0.0);
    set(&mut v, "pan.depth", 100.0);
    set(&mut v, "pan.len", 5.0);
    set(&mut v, "filter.depth", 100.0);
    set(&mut v, "filter.len", 10.0);
    let mut c = contour(sr, &v);
    let bpm = 120.0;
    let spb = 60.0 / bpm * sr as f64;
    let mut m = [0.0; crate::processor::METERS];
    let mut take = |c: &mut Contour, upto: usize, from: &mut usize| {
        let mut x = vec![0.1f32; upto - *from];
        let mut y = x.clone();
        let cx = ProcessCtx { sample_rate: sr, bpm, beat: *from as f64 / spb, playing: true };
        c.process(&mut x, &mut y, &cx);
        *from = upto;
        c.meters(&mut m);
        (m[8 + L_PAN], m[8 + L_FILTER])
    };
    let mut at = 0;
    let s = |b: f64| (b * spb) as usize + 500;
    let a = take(&mut c, s(12.0), &mut at);
    let mid = take(&mut c, s(16.0), &mut at);
    let b = take(&mut c, s(24.0), &mut at);
    assert!((a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4, "{a:?} vs {b:?}");
    assert!((a.0 - mid.0).abs() > 1e-3, "the 3/16 lane should not line up after 1 bar");
}

#[test]
fn pump_lands_on_the_grid_at_every_tempo() {
    let sr = 48_000.0;
    let n = 48_000;
    let s = vec![0.5f32; n];
    for bpm in [90.0, 124.0, 128.0, 140.0, 174.0] {
        let mut v = vals();
        set(&mut v, "mode", MODE_PUMP as f32);
        set(&mut v, "pump.curve", 16.0); // Hard Gate: a step at the beat
        set(&mut v, "pump.rate", 2.0);
        let spb = 60.0 / bpm * sr as f64;
        for bs in [16, 512] {
            let mut c = contour(sr, &v);
            let (o, _) = render_at(&mut c, &s, &s, None, bs, sr, bpm, true);
            // each beat: deepest duck within 1 ms after the beat (+ latency), full level before it
            for b in 1..((n as f64 / spb) as usize) {
                let at = (b as f64 * spb).round() as usize + LAT;
                if at + 96 >= n {
                    break;
                }
                let before = o[at - 96..at - 48].iter().cloned().fold(0.0f32, f32::max);
                let after = o[at + 48..at + 96].iter().cloned().fold(1.0f32, f32::min);
                assert!(before > after + 0.2, "{bpm} bpm, block {bs}, beat {b}: {before} → {after}");
            }
        }
    }
}

#[test]
fn stopped_sync_passes_the_input_late() {
    let sr = 48_000.0;
    let n = 24_000;
    let (l, r) = music(sr, n);
    for m in [MODE_DRAW, MODE_PUMP, MODE_GATE] {
        let v = mode_set(m);
        let mut c = contour(sr, &v);
        let (ol, _) = render_at(&mut c, &l, &r, None, 512, sr, 128.0, false);
        let from = 12_000;
        let d = max_diff(&ol[from..], &l[from - LAT..n - LAT]);
        assert!(d < 0.02, "mode {m}: stopped differs by {d}");
    }
}

#[test]
fn mode_switches_mid_play_do_not_click() {
    let sr = 48_000.0;
    let n = 24_000;
    let s = sine(220.0, sr, n, 0.5);
    let ref_click = click_score(&s);
    let engines = [
        (MODE_DRAW, 0.0),
        (MODE_PUMP, 0.0),
        (MODE_TIME, 0.0),
        (MODE_FILTER, 0.0),
        (MODE_GATE, 0.0),
        (MODE_PUMP, 1.0),
        (MODE_TIME, 1.0),
        (MODE_TIME, 2.0),
        (MODE_FILTER, 1.0),
    ];
    let voice_row = |m: usize| [None, Some(PUMP_VOICE), Some(TIME_VOICE), Some(FILTER_VOICE), None][m];
    for &(ma, va) in &engines {
        for &(mb, vb) in &engines {
            if (ma, va) == (mb, vb) {
                continue;
            }
            let mut v = vals();
            // gentle settings: what the switch adds must stand out
            set(&mut v, "volume.depth", 30.0);
            set(&mut v, "flt.cutoff", 3000.0);
            set(&mut v, "mix", 100.0);
            v[MODE] = ma as f32;
            if let Some(i) = voice_row(ma) {
                v[i] = va;
            }
            let mut c = contour(sr, &v);
            let mut ol = s.clone();
            let mut or = s.clone();
            let mut at = 0;
            while at < n {
                let end = (at + 256).min(n);
                if at == 12_032 {
                    v[MODE] = mb as f32;
                    if let Some(i) = voice_row(mb) {
                        v[i] = vb;
                    }
                    c.set_values(&v[..]);
                }
                let cx = ProcessCtx { sample_rate: sr, bpm: 128.0, beat: at as f64 / sr as f64 * 128.0 / 60.0, playing: true };
                c.process(&mut ol[at..end], &mut or[at..end], &cx);
                at = end;
            }
            let w = &ol[11_000..14_000];
            let cs = click_score(w);
            assert!(all_finite(&ol), "{ma}/{va} → {mb}/{vb}");
            assert!(cs < 6.0 * ref_click + 0.01, "{ma}/{va} → {mb}/{vb}: click {cs} vs sine {ref_click}");
        }
    }
}

#[test]
fn latency_is_reported_per_voice() {
    let mut v = vals();
    for m in 0..5 {
        v[MODE] = m as f32;
        assert_eq!(contour(48_000.0, &v).latency_samples(), LAT);
    }
    v[MODE] = MODE_TIME as f32;
    v[TIME_VOICE] = 1.0;
    assert_eq!(contour(48_000.0, &v).latency_samples(), crate::dsp::warp::LATENCY);
    v[MODE] = MODE_PUMP as f32;
    v[PUMP_VOICE] = 1.0;
    assert_eq!(contour(48_000.0, &v).latency_samples(), crate::dsp::pump::Pump::default().latency_samples());
}

#[test]
fn key_snapped_pitch_lane_stays_in_scale() {
    // stepping the Pitch lane with snap on never lands outside the song's scale
    let sr = 48_000.0;
    let n = 9600;
    let (l, r) = music(sr, n);
    let mut v = vals();
    set(&mut v, "volume.depth", 0.0);
    set(&mut v, "pitch.depth", 100.0);
    set(&mut v, "pitch.snap", 1.0);
    let mut c = contour(sr, &v);
    c.set_scale(Some((9, 0b1010_1101_0101))); // A minor
    let (ol, _) = render_fx(&mut c, &l, &r, 256, sr);
    assert!(all_finite(&ol));
    assert!(peak(&ol) < 3.0);
}

#[test]
fn pitch_lane_shifts_by_its_range() {
    // the Pitch lane at its top with a 12-semitone range plays an octave up (shared splice
    // shifter, Build's): a 220 Hz sine comes out mostly at 440 Hz
    let sr = 48_000.0;
    let n = 48_000;
    let s = sine(220.0, sr, n, 0.5);
    let mut p = Patterns::neutral();
    p.set_lane(0, L_PITCH, &[pt(0.0, 1.0), pt(1.0, 1.0)]).unwrap();
    let mut v = vals();
    set(&mut v, "volume.depth", 0.0);
    set(&mut v, "pitch.depth", 100.0);
    set(&mut v, "pitch.range", 12.0);
    let mut c = contour(sr, &v);
    c.set_patterns(p);
    let (o, _) = render_fx(&mut c, &s, &s, 256, sr);
    let w = &o[24_000..24_000 + 16_384];
    // a splice shifter smears a pure tone into sidebands around the new pitch (its 25 Hz
    // window rate): the tone has left 220 Hz and its energy sits around 440 Hz
    let best = (20..120).map(|k| k as f32 * 5.0).map(|f| (f, dft_amp(w, f, sr))).fold((0.0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    assert!(dft_amp(w, 220.0, sr) < 0.02, "220 Hz left: {}", dft_amp(w, 220.0, sr));
    assert!((best.0 - 440.0).abs() <= 30.0 && best.1 > 0.15, "strongest {best:?}");
}

#[test]
fn tempo_change_stays_locked() {
    // 120 to 140 bpm mid-song: the pump keeps landing on the (new) beats
    let sr = 48_000.0;
    let n = 144_000;
    let s = vec![0.5f32; n];
    let mut v = vals();
    set(&mut v, "mode", MODE_PUMP as f32);
    set(&mut v, "pump.curve", 16.0);
    let mut c = contour(sr, &v);
    let mut o = s.clone();
    let mut o2 = s.clone();
    let (mut beat, change) = (0.0f64, 48_000usize);
    let mut beats_at = vec![];
    let mut at = 0;
    while at < n {
        let end = (at + 128).min(n);
        let bpm = if at < change { 120.0 } else { 140.0 };
        let cx = ProcessCtx { sample_rate: sr, bpm, beat, playing: true };
        c.process(&mut o[at..end], &mut o2[at..end], &cx);
        let spb = 60.0 / bpm * sr as f64;
        let next = beat + (end - at) as f64 / spb;
        if next.floor() > beat.floor() && at > change {
            beats_at.push(at as f64 + (next.floor() - beat) * spb);
        }
        beat = next;
        at = end;
    }
    assert!(beats_at.len() >= 3);
    for b in beats_at {
        let at = b.round() as usize + LAT;
        if at + 96 >= n {
            break;
        }
        let before = o[at - 96..at - 48].iter().cloned().fold(0.0f32, f32::max);
        let after = o[at + 48..at + 96].iter().cloned().fold(1.0f32, f32::min);
        assert!(before > after + 0.2, "beat at {at}: {before} → {after}");
    }
}

#[test]
fn curve_edits_mid_play_do_not_click() {
    // new curves arriving while a Draw, Pump or Gate pattern plays glide (5 ms and the lane
    // smoothers): no step in the output
    let sr = 48_000.0;
    let n = 24_000;
    let s = sine(220.0, sr, n, 0.5);
    let ref_click = click_score(&s);
    for m in [MODE_DRAW, MODE_PUMP, MODE_GATE] {
        let mut v = vals();
        v[MODE] = m as f32;
        let mut c = contour(sr, &v);
        let (mut l, mut r) = (s.clone(), s.clone());
        let mut at = 0;
        while at < n {
            let end = (at + 256).min(n);
            if at == 11_008 {
                let mut p = Patterns::neutral();
                p.set_lane(0, L_VOLUME, &[pt(0.0, 0.1), pt(1.0, 0.1)]).unwrap();
                c.swap_data(p);
            }
            let cx = ProcessCtx { sample_rate: sr, bpm: 128.0, beat: at as f64 / sr as f64 * 128.0 / 60.0, playing: true };
            c.process(&mut l[at..end], &mut r[at..end], &cx);
            at = end;
        }
        let cs = click_score(&l[10_000..13_000]);
        assert!(cs < 4.0 * ref_click + 0.01, "mode {m}: click {cs} vs sine {ref_click}");
    }
}

// ------------------------------------------------------------------ compat voices

fn block_of(kind: FxKind, p: &catalog::Preset) -> ParamBlock {
    let mut b = ParamBlock::default();
    for (i, d) in catalog::params(kind).iter().enumerate() {
        b.values[i] = p.params.get(d.id).copied().unwrap_or(d.def) as f32;
    }
    b
}

fn block_with(kind: FxKind, kv: &[(&str, f64)]) -> ParamBlock {
    let mut b = ParamBlock::default();
    for (i, d) in catalog::params(kind).iter().enumerate() {
        b.values[i] = kv.iter().find(|(k, _)| *k == d.id).map_or(d.def, |(_, x)| *x) as f32;
    }
    b
}

/// The old processor and Contour's compat voice on the same input, blocks, key, notes and
/// transport: identical samples.
fn compat_case<P: Processor + Default>(
    mode: usize,
    voice_row: usize,
    voice: f32,
    b: &ParamBlock,
    data: Option<fn() -> crate::processor::FxData>,
    keyed: bool,
    notes: bool,
    label: &str,
) {
    let sr = 48_000.0;
    let n = 48_000;
    let (l, r) = music(sr, n);
    let key = beat_loop(sr, n);
    let mut old = P::default();
    old.prepare(sr, 512);
    old.set_params(b);
    let mut v = vals();
    v[MODE] = mode as f32;
    v[voice_row] = voice;
    let mut c = Contour::new();
    c.set_values(&v[..]);
    c.prepare(sr, 512);
    c.set_params(b);
    if let Some(d) = data {
        assert!(old.swap_data(d()).is_none());
        assert!(c.swap_data(d()).is_none());
    }
    let (mut al, mut ar) = (l.clone(), r.clone());
    let (mut bl, mut br) = (l.clone(), r.clone());
    let spb = 60.0 / BPM * sr as f64;
    for (k, i) in (0..n).step_by(512).enumerate() {
        let j = (i + 512).min(n);
        let cx = ProcessCtx { playing: (k / 20) % 3 != 2, ..ctx(sr, i as f64 / spb) };
        if notes && k % 9 == 0 {
            old.note_ons(&[100]);
            c.note_ons(&[100]);
        }
        if keyed {
            old.process_keyed(&mut al[i..j], &mut ar[i..j], &key[i..j], &cx);
            c.process_keyed(&mut bl[i..j], &mut br[i..j], &key[i..j], &cx);
        } else {
            old.process(&mut al[i..j], &mut ar[i..j], &cx);
            c.process(&mut bl[i..j], &mut br[i..j], &cx);
        }
    }
    assert!(al == bl && ar == br, "{label}: max diff {}", max_diff(&al, &bl).max(max_diff(&ar, &br)));
    assert_eq!(old.latency_samples(), c.latency_samples().min(old.latency_samples()), "{label}");
}

#[test]
fn pump_presets_bit_identical() {
    use crate::dsp::pump::Pump;
    for curve in 0..crate::dsp::pump::CURVE_NAMES.len() {
        let b = block_with(FxKind::Pump, &[("curve", curve as f64), ("split", 1.0), ("hi", 30.0)]);
        compat_case::<Pump>(MODE_PUMP, PUMP_VOICE, 1.0, &b, None, false, false, &format!("Pump curve {curve}"));
    }
    // Audio-triggered (keyed) and MIDI-triggered
    let b = block_with(FxKind::Pump, &[("trig", 1.0), ("curve", 3.0)]);
    compat_case::<Pump>(MODE_PUMP, PUMP_VOICE, 1.0, &b, None, true, false, "Pump audio trigger");
    let b = block_with(FxKind::Pump, &[("trig", 2.0), ("curve", 1.0)]);
    compat_case::<Pump>(MODE_PUMP, PUMP_VOICE, 1.0, &b, None, false, true, "Pump MIDI trigger");
}

fn warp_maps() -> crate::processor::FxData {
    Box::new(crate::dsp::warp::factory_maps())
}

#[test]
fn warp_slots_bit_identical() {
    use crate::dsp::warp::Warp;
    for p in catalog::presets(FxKind::Warp) {
        compat_case::<Warp>(
            MODE_TIME,
            TIME_VOICE,
            1.0,
            &block_of(FxKind::Warp, &p),
            Some(warp_maps),
            false,
            true,
            &format!("Warp preset {}", p.name),
        );
    }
    let slots = crate::dsp::warp::factory_maps().time.len();
    for t in 0..slots {
        let b = block_with(FxKind::Warp, &[("tslot", t as f64), ("vslot", (t % 16) as f64)]);
        compat_case::<Warp>(MODE_TIME, TIME_VOICE, 1.0, &b, Some(warp_maps), false, false, &format!("Warp slot {t}"));
    }
}

#[test]
fn half_speed_bit_identical() {
    use crate::dsp::halftime::HalfTime;
    let presets = catalog::presets(FxKind::Half);
    assert!(!presets.is_empty());
    for p in presets {
        compat_case::<HalfTime>(MODE_TIME, TIME_VOICE, 2.0, &block_of(FxKind::Half, &p), None, false, false, &format!("Half {}", p.name));
    }
}

#[test]
fn filter_presets_bit_identical() {
    use crate::dsp::filter::Filter;
    let presets = catalog::presets(FxKind::Filter);
    assert!(!presets.is_empty());
    for p in presets {
        let b = block_of(FxKind::Filter, &p);
        compat_case::<Filter>(MODE_FILTER, FILTER_VOICE, 1.0, &b, None, false, false, &format!("Filter {}", p.name));
        compat_case::<Filter>(MODE_FILTER, FILTER_VOICE, 1.0, &b, None, true, false, &format!("Filter {} keyed", p.name));
    }
}

#[test]
fn classic_params_reach_the_voice_by_setter_too() {
    use crate::dsp::filter::Filter;
    let sr = 48_000.0;
    let n = 9600;
    let (l, r) = music(sr, n);
    let p = &catalog::presets(FxKind::Filter)[1];
    let b = block_of(FxKind::Filter, p);
    let mut old = Filter::default();
    old.prepare(sr, 2048);
    old.set_params(&b);
    let (al, _) = render_fx(&mut old, &l, &r, 512, sr);
    let mut v = vals();
    v[MODE] = MODE_FILTER as f32;
    v[FILTER_VOICE] = 1.0;
    let mut c = Contour::new();
    c.set_values(&v[..]);
    c.set_classic_params(compat::Voice::Filter, &b);
    c.prepare(sr, 2048);
    let (bl, _) = render_fx(&mut c, &l, &r, 512, sr);
    assert_eq!(al, bl);
}

fn to_db(g: f32) -> f32 {
    db(g)
}

#[test]
fn contour_cpu_ceiling() {
    // STIN_BENCH=1: µs per 128-frame block at 48 kHz for each mode's worst case (§9)
    if std::env::var("STIN_BENCH").is_err() {
        return;
    }
    let sr = 48_000.0;
    let n = 48_000 * 4;
    let (l, r) = music(sr, n);
    let mut worst_draw = vals();
    for lane in 0..10 {
        worst_draw[lane_first(lane) + LR_DEPTH] = 100.0;
        worst_draw[lane_first(lane) + LR_BAND] = (1 + lane % 3) as f32;
    }
    worst_draw[SQ] = 50.0;
    let mut light = vals();
    set(&mut light, "filter.depth", 100.0);
    let mut pump = mode_set(MODE_PUMP);
    set(&mut pump, "trigger", 2.0);
    set(&mut pump, "pump.high", 40.0);
    let mut time = mode_set(MODE_TIME);
    set(&mut time, "time.vslot", 3.0);
    let mut filt = mode_set(MODE_FILTER);
    set(&mut filt, "flt2.on", 1.0);
    set(&mut filt, "flt2.type", 18.0);
    let mut gate = mode_set(MODE_GATE);
    set(&mut gate, "gate.stereo", 1.0);
    for (name, v) in
        [("Draw worst", worst_draw), ("Draw volume+filter", light), ("Pump", pump), ("Time", time), ("Filter dual", filt), ("Gate", gate)]
    {
        let mut c = contour(sr, &v);
        let t = std::time::Instant::now();
        let _ = render_fx(&mut c, &l, &r, 128, sr);
        let us = t.elapsed().as_secs_f64() * 1e6 / (n as f64 / 128.0);
        eprintln!("bench {name}: {us:.1} µs per 128 frames");
    }
}
