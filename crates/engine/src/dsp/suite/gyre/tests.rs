//! Gyre's tests: the table and presets, every row's range, fuzzing, mode switches, determinism,
//! block-size and rate independence, the compat voices (bit-identical), and the design's named
//! checks (section 10) that are DSP.

use super::params::*;
use super::presets::PRESETS;
use super::*;
use crate::dsp::suite::kit::{check_table, preset_values, to_normalized};
use crate::dsp::suite::testkit::*;

const MAXB: usize = 4096;

fn vals(over: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vec![0.0f32; SLOTS];
    kit::defaults_into(PARAMS, &mut v);
    for (i, x) in over {
        v[*i] = *x;
    }
    v
}

fn make(v: &[f32], sr: f32) -> Gyre {
    let mut g = Gyre::new();
    g.set_values(v);
    g.prepare(sr, MAXB);
    g
}

fn set(g: &mut Gyre, row: usize, x: f32) {
    g.set_plugin_param(row as u32, to_normalized(&PARAMS[row], x));
}

/// A chord (pad-like) test signal, slightly different left and right.
fn chord(sr: f32, n: usize) -> (Vec<f32>, Vec<f32>) {
    let f = [220.0f32, 277.18, 329.63, 440.0];
    let l = (0..n).map(|i| f.iter().map(|f| (std::f32::consts::TAU * f * i as f32 / sr).sin()).sum::<f32>() * 0.18).collect();
    let r = (0..n).map(|i| f.iter().map(|f| (std::f32::consts::TAU * f * 1.002 * i as f32 / sr).sin()).sum::<f32>() * 0.18).collect();
    (l, r)
}

fn bounded(x: &[f32]) -> bool {
    all_finite(x) && peak(x) <= 3.99
}

/// Amplitude of `f` in `x` (single-bin DFT).
fn amp_at(x: &[f32], f: f32, sr: f32) -> f32 {
    let (mut re, mut im) = (0f64, 0f64);
    for (k, v) in x.iter().enumerate() {
        let ph = std::f64::consts::TAU * f as f64 * k as f64 / sr as f64;
        re += *v as f64 * ph.cos();
        im += *v as f64 * ph.sin();
    }
    (2.0 * (re * re + im * im).sqrt() / x.len() as f64) as f32
}

/// One typical setting per mode (Gyre voice).
fn mode_set(m: usize) -> Vec<f32> {
    match m {
        MODE_CHORUS => vals(&[(idx::MODE, 0.0), (idx::CH_FB, 30.0)]),
        MODE_FLANGE => vals(&[(idx::MODE, 1.0), (idx::FL_FB, 70.0), (idx::FL_RATE, 0.5)]),
        MODE_PHASE => vals(&[(idx::MODE, 2.0), (idx::PH_STAGES, 7.0), (idx::PH_FB, 60.0), (idx::PH_RATE, 0.7)]),
        MODE_ROTARY => vals(&[(idx::MODE, 3.0), (idx::ROT_SPEED, 1.0), (idx::MIX, 100.0)]),
        MODE_TREMOLO => vals(&[(idx::MODE, 4.0), (idx::TR_TYPE, 2.0), (idx::MIX, 100.0)]),
        MODE_SHIFT => vals(&[(idx::MODE, 5.0), (idx::SH_TYPE, 2.0), (idx::SH_FB, 60.0), (idx::SH_DELAY, 120.0)]),
        _ => vals(&[(idx::MODE, 6.0), (idx::W_SPREAD, 50.0), (idx::W_BASS, 120.0), (idx::W_BANDS, 2.0), (idx::MIX, 100.0)]),
    }
}

// ---------------------------------------------------------------- table and presets

#[test]
fn table_is_valid_and_faces_point_at_real_rows() {
    check_table(PARAMS).unwrap();
    assert!(COUNT <= SLOTS);
    assert_eq!(PARAMS[8].id, "mode");
    assert_eq!(&FACES[0][..], &[0, 1, 2, 3, 4, 5, 6, 7]);
    for f in FACES.iter() {
        assert_eq!(f[7], idx::MIX);
        for r in f {
            assert!(*r < COUNT);
        }
    }
    assert_eq!(MODES.len(), FACES.len());
}

#[test]
fn presets_load_and_render_clean() {
    let n = (SR * 1.5) as usize;
    let (cl, cr) = chord(SR, n);
    let lp = beat_loop(SR, n);
    let ref_cs = click_score(&cl).max(click_score(&lp));
    assert!(PRESETS.len() >= 24);
    for p in PRESETS {
        let mut v = vec![0.0f32; SLOTS];
        preset_values(PARAMS, p, &mut v).unwrap();
        for (il, ir) in [(&cl, &cr), (&lp, &lp)] {
            let mut g = make(&v, SR);
            g.note_ons(&[0]);
            let (l, r) = render_fx(&mut g, il, ir, 256, SR);
            assert!(bounded(&l) && bounded(&r), "{}: unbounded", p.name);
            assert!(peak(&l).max(peak(&r)) < 2.0, "{}: peak {}", p.name, peak(&l).max(peak(&r)));
            assert!(rms(&l) + rms(&r) > 1e-3, "{}: silent", p.name);
            let cs = click_score(&l).max(click_score(&r));
            assert!(cs < 6.0 * ref_cs + 0.05, "{}: click {cs} vs {ref_cs}", p.name);
        }
    }
}

#[test]
fn every_row_at_min_and_max_is_finite_and_bounded() {
    let x = noise(3, 4096, 0.5);
    for m in 0..7 {
        let base = mode_set(m);
        for (row, val) in extremes(PARAMS) {
            if row == idx::MODE {
                continue;
            }
            let mut v = base.clone();
            v[row] = val;
            let mut g = make(&v, SR);
            let (l, r) = render_fx(&mut g, &x, &x, 512, SR);
            assert!(bounded(&l) && bounded(&r), "mode {m} row {} = {val}", PARAMS[row].id);
        }
    }
}

#[test]
fn fuzzed_settings_never_go_nan_or_unbounded() {
    let mut rng = Lcg(99);
    let sigs: [Vec<f32>; 4] =
        [noise(5, 512, 0.9), (0..512).map(|i| if (i / 37) % 2 == 0 { 1.0 } else { -1.0 }).collect(), vec![0.8; 512], vec![0.0; 512]];
    let mut v = vals(&[]);
    for m in 0..7 {
        let mut g = make(&mode_set(m), SR);
        for k in 0..300 {
            random_values(PARAMS, &mut rng, &mut v);
            if k % 2 == 0 {
                v[idx::MODE] = m as f32;
            }
            g.set_values(&v);
            let s = &sigs[k % 4];
            let mut l = s.clone();
            let mut r: Vec<f32> = s.iter().map(|x| -0.7 * x).collect();
            let c = ctx(SR, k as f64 * 0.25);
            g.process(&mut l, &mut r, &c);
            assert!(bounded(&l) && bounded(&r), "mode {m} set {k}");
        }
    }
}

#[test]
fn every_mode_switch_mid_play_is_click_free() {
    let n = (SR * 0.6) as usize;
    let (cl, cr) = chord(SR, n);
    let at = (SR * 0.3) as usize / 256 * 256;
    for a in 0..7 {
        for b in 0..7 {
            if a == b {
                continue;
            }
            let base = mode_set(a);
            let mut g = make(&base, SR);
            let mut ol = cl.clone();
            let mut or = cr.clone();
            let mut i = 0;
            while i < n {
                let e = (i + 256).min(n);
                if i == at {
                    let nb = mode_set(b);
                    g.set_values(&nb);
                }
                g.process(&mut ol[i..e], &mut or[i..e], &ctx(SR, i as f64 / SR as f64 * BPM / 60.0));
                i = e;
            }
            // reference: each mode alone
            let ra = render_fx(&mut make(&base, SR), &cl, &cr, 256, SR);
            let rb = render_fx(&mut make(&mode_set(b), SR), &cl, &cr, 256, SR);
            let w = at - 512..at + 4096;
            let refc = click_score(&ra.0[w.clone()]).max(click_score(&rb.0[w.clone()]));
            let refc = refc.max(click_score(&ra.1[w.clone()])).max(click_score(&rb.1[w.clone()]));
            let cs = click_score(&ol[w.clone()]).max(click_score(&or[w.clone()]));
            assert!(cs <= 2.0 * refc + 0.01, "{a} -> {b}: {cs} vs {refc}");
        }
    }
}

#[test]
fn choice_changes_inside_a_mode_dip_without_clicks() {
    let n = (SR * 0.5) as usize;
    let (cl, cr) = chord(SR, n);
    let at = (SR * 0.25) as usize / 128 * 128;
    for (m, row, to) in [
        (MODE_CHORUS, idx::CH_STYLE, 5.0),
        (MODE_FLANGE, idx::FL_STYLE, 2.0),
        (MODE_PHASE, idx::PH_STAGES, 11.0),
        (MODE_ROTARY, idx::ROT_CAB, 3.0),
        (MODE_TREMOLO, idx::TR_TYPE, 1.0),
        (MODE_SHIFT, idx::SH_TYPE, 0.0),
    ] {
        let mut g = make(&mode_set(m), SR);
        let reference = render_fx(&mut make(&mode_set(m), SR), &cl, &cr, 128, SR);
        let mut ol = cl.clone();
        let mut or = cr.clone();
        let mut i = 0;
        while i < n {
            let e = (i + 128).min(n);
            if i == at {
                set(&mut g, row, to);
            }
            g.process(&mut ol[i..e], &mut or[i..e], &ctx(SR, i as f64 / SR as f64 * BPM / 60.0));
            i = e;
        }
        let w = at - 256..at + 4096;
        let refc = click_score(&reference.0[w.clone()]).max(click_score(&cl[w.clone()]));
        let cs = click_score(&ol[w.clone()]);
        assert!(bounded(&ol) && cs <= 2.5 * refc + 0.01, "mode {m} row {}: {cs} vs {refc}", PARAMS[row].id);
    }
}

#[test]
fn same_input_twice_gives_the_same_output() {
    let x = beat_loop(SR, 24_000);
    for m in 0..7 {
        let a = render_fx(&mut make(&mode_set(m), SR), &x, &x, 256, SR);
        let b = render_fx(&mut make(&mode_set(m), SR), &x, &x, 256, SR);
        assert!(a == b, "mode {m}");
    }
}

#[test]
fn output_does_not_depend_on_the_block_size() {
    let x = beat_loop(SR, 20_000);
    let y: Vec<f32> = x.iter().map(|s| -0.5 * s).collect();
    let mut sets: Vec<Vec<f32>> = (0..7).map(mode_set).collect();
    let mut synced = mode_set(MODE_FLANGE);
    synced[idx::LFO_SYNC] = 1.0;
    sets.push(synced);
    let mut ph = mode_set(MODE_PHASE);
    ph[idx::PH_MOVE] = 1.0;
    ph[idx::LFO_SYNC] = 1.0;
    sets.push(ph);
    let mut routed = mode_set(MODE_CHORUS);
    routed[idx::SAFE_BASS] = 1.0;
    routed[idx::DUCK] = 60.0;
    sets.push(routed);
    for (k, v) in sets.iter().enumerate() {
        let a = render_fx(&mut make(v, SR), &x, &y, 64, SR);
        for bs in [1usize, 16, 128, 1000, 2048] {
            let b = render_fx(&mut make(v, SR), &x, &y, bs, SR);
            assert!(a == b, "set {k} block {bs}: {}", max_diff(&a.0, &b.0));
        }
    }
}

#[test]
fn every_mode_runs_at_every_rate() {
    for &sr in RATES.iter() {
        let n = (sr * 0.4) as usize;
        let (cl, cr) = chord(sr, n);
        for m in 0..7 {
            let (l, r) = render_fx(&mut make(&mode_set(m), sr), &cl, &cr, 512, sr);
            assert!(bounded(&l) && bounded(&r), "mode {m} at {sr}");
            let ratio = (rms(&l) + rms(&r)) / (rms(&cl) + rms(&cr));
            assert!(ratio > 0.3 && ratio < 2.5, "mode {m} at {sr}: level ratio {ratio}");
        }
    }
}

// ---------------------------------------------------------------- the design's named checks

#[test]
fn mono_safe_settings_keep_the_mono_sum() {
    let sr = SR;
    let n = (sr * 0.5) as usize;
    let cases: Vec<(&str, Vec<f32>)> = vec![
        ("spread velvet", vals(&[(idx::MODE, 6.0), (idx::W_SPREAD, 100.0), (idx::MIX, 100.0)])),
        ("spread comb", vals(&[(idx::MODE, 6.0), (idx::W_SPREAD, 100.0), (idx::W_METHOD, 1.0), (idx::MIX, 100.0)])),
        ("width 200 + side", vals(&[(idx::MODE, 6.0), (idx::W_WIDTH, 200.0), (idx::W_SIDE, 6.0), (idx::MIX, 100.0)])),
        ("safe haas", vals(&[(idx::MODE, 6.0), (idx::W_HAAS, 1.0), (idx::W_HAAS_MIX, 100.0), (idx::MIX, 100.0)])),
        ("bands", vals(&[(idx::MODE, 6.0), (idx::W_BANDS, 3.0), (idx::W_B1, 0.0), (idx::W_B1 + 3, 200.0), (idx::MIX, 100.0)])),
        ("dimension", vals(&[(idx::MODE, 0.0), (idx::CH_STYLE, 4.0), (idx::CH_DIM1 + 3, 1.0), (idx::MIX, 100.0)])),
        ("safe chorus", vals(&[(idx::MODE, 0.0), (idx::SAFE, 1.0), (idx::CH_DEPTH, 80.0)])),
        ("safe flange", vals(&[(idx::MODE, 1.0), (idx::SAFE, 1.0)])),
    ];
    for (name, v) in cases {
        let g0 = make(&v, sr);
        assert!(g0.mono_safe(), "{name}: badge");
        for f in [40.0f32, 200.0, 1000.0, 5000.0, 15_000.0] {
            let l = sine(f, sr, n, 0.4);
            let r = sine(f * 1.003, sr, n, 0.3);
            let (ol, or) = render_fx(&mut make(&v, sr), &l, &r, 256, sr);
            let w = n / 2..n;
            let sum_in: Vec<f32> = l[w.clone()].iter().zip(&r[w.clone()]).map(|(a, b)| a + b).collect();
            let sum_out: Vec<f32> = ol[w.clone()].iter().zip(&or[w.clone()]).map(|(a, b)| a + b).collect();
            let d = db(rms(&sum_out)) - db(rms(&sum_in));
            assert!(d.abs() < 0.1, "{name} at {f} Hz: mono sum moved {d} dB");
        }
    }
    // and the badge is off where it would be a lie
    assert!(!make(&vals(&[(idx::MODE, 6.0), (idx::W_HAAS, 2.0), (idx::MIX, 100.0)]), SR).mono_safe());
    assert!(!make(&vals(&[(idx::MODE, 6.0), (idx::W_MID, -3.0), (idx::MIX, 100.0)]), SR).mono_safe());
}

#[test]
fn bass_mono_below_crossover() {
    let n = (SR * 1.0) as usize;
    let v = vals(&[(idx::MODE, 6.0), (idx::W_BASS, 200.0), (idx::MIX, 100.0)]);
    // side content at 50 Hz (two octaves under) and at 2 kHz
    let lo = sine(50.0, SR, n, 0.5);
    let hi = sine(2000.0, SR, n, 0.3);
    let l: Vec<f32> = lo.iter().zip(&hi).map(|(a, b)| a + b).collect();
    let r: Vec<f32> = lo.iter().zip(&hi).map(|(a, b)| -a - b).collect();
    let (ol, or) = render_fx(&mut make(&v, SR), &l, &r, 256, SR);
    let side: Vec<f32> = ol.iter().zip(&or).map(|(a, b)| 0.5 * (a - b)).collect();
    let w = n / 2..n;
    let s50 = amp_at(&side[w.clone()], 50.0, SR);
    let s2k = amp_at(&side[w.clone()], 2000.0, SR);
    assert!(db(s50 / 0.5) < -80.0, "side at 50 Hz {} dB", db(s50 / 0.5));
    assert!((db(s2k / 0.3)).abs() < 0.2, "side at 2 kHz {} dB", db(s2k / 0.3));
}

#[test]
fn frequency_shift_is_clean() {
    for &sr in RATES.iter() {
        let n = (sr * 0.5) as usize;
        let v = vals(&[(idx::MODE, 5.0), (idx::SH_TYPE, 0.0), (idx::SH_AMOUNT, 100.0), (idx::MIX, 100.0)]);
        let x = sine(1000.0, sr, n, 0.5);
        let (l, _) = render_fx(&mut make(&v, sr), &x, &x, 512, sr);
        let w = &l[n / 2..];
        let up = amp_at(w, 1100.0, sr);
        let down = amp_at(w, 900.0, sr);
        assert!(up > 0.4, "{sr}: shifted level {up}");
        assert!(db(down / up) < -40.0, "{sr}: opposite sideband {} dB", db(down / up));
        // and Down moves it down
        let v = vals(&[(idx::MODE, 5.0), (idx::SH_AMOUNT, 100.0), (idx::SH_DIR, 1.0), (idx::MIX, 100.0)]);
        let (l, _) = render_fx(&mut make(&v, sr), &x, &x, 512, sr);
        let w = &l[n / 2..];
        assert!(db(amp_at(w, 1100.0, sr) / amp_at(w, 900.0, sr)) < -40.0, "{sr}: down");
    }
}

#[test]
fn hilbert_stays_ninety_degrees_across_the_band() {
    use super::shift::Hilbert;
    for &sr in RATES.iter() {
        let mut h = Hilbert::default();
        h.prepare(sr, 20.0, false);
        for f in [30.0f32, 100.0, 1000.0, 10_000.0, 18_000.0] {
            h.reset();
            let n = (sr * 0.6) as usize;
            let x = sine(f, sr, n, 1.0);
            let (mut i_s, mut q_s) = (Vec::with_capacity(n), Vec::with_capacity(n));
            for s in &x {
                let (i, q) = h.tick(*s);
                i_s.push(i);
                q_s.push(q);
            }
            // single-bin phase of each
            let ph = |y: &[f32]| {
                let (mut re, mut im) = (0f64, 0f64);
                for (k, v) in y.iter().enumerate().skip(n / 2) {
                    let a = std::f64::consts::TAU * f as f64 * k as f64 / sr as f64;
                    re += *v as f64 * a.cos();
                    im += *v as f64 * a.sin();
                }
                im.atan2(re)
            };
            let mut d = (ph(&i_s) - ph(&q_s)).to_degrees();
            while d > 180.0 {
                d -= 360.0;
            }
            while d < -180.0 {
                d += 360.0;
            }
            assert!((d.abs() - 90.0).abs() < 0.5, "{sr} Hz rate, {f} Hz: {d}° ({} sections)", h.sections());
        }
    }
}

#[test]
fn through_zero_nulls_at_the_zero_point_and_reports_latency() {
    for &sr in RATES.iter() {
        let n = (sr * 0.3) as usize;
        let lat = (flange::TZF_LAT_S * sr).round() as usize;
        // depth 0: the sweep sits on the zero point, mix 50 % = a full null
        let v = vals(&[(idx::MODE, 1.0), (idx::FL_STYLE, 1.0), (idx::FL_DEPTH, 0.0), (idx::FL_FB, 0.0), (idx::MIX, 50.0)]);
        let mut g = make(&v, sr);
        assert_eq!(g.latency_samples(), lat);
        let x = noise(4, n, 0.5);
        let (l, _) = render_fx(&mut g, &x, &x, 256, sr);
        assert!(db(peak(&l[n / 3..])) < -60.0, "{sr}: null {} dBFS", db(peak(&l[n / 3..])));
        // mix 0: the dry is the input delayed by exactly the reported latency
        let v = vals(&[(idx::MODE, 1.0), (idx::FL_STYLE, 1.0), (idx::MIX, 0.0)]);
        let (l, _) = render_fx(&mut make(&v, sr), &x, &x, 256, sr);
        assert!(max_diff(&l[lat..], &x[..n - lat]) < 1e-6, "{sr}: dry alignment");
        // a moving sweep crosses zero without a click
        let v = vals(&[(idx::MODE, 1.0), (idx::FL_STYLE, 1.0), (idx::FL_DEPTH, 100.0), (idx::FL_RATE, 2.0), (idx::FL_FB, 0.0)]);
        let s = sine(300.0, sr, n, 0.5);
        let (l, _) = render_fx(&mut make(&v, sr), &s, &s, 256, sr);
        assert!(click_score(&l[lat + 64..]) < 4.0 * click_score(&s) + 1e-3, "{sr}: crossing click");
    }
    let classic = make(&vals(&[(idx::MODE, 1.0)]), SR);
    assert_eq!(classic.latency_samples(), 0);
}

#[test]
fn barberpole_has_no_reset_click() {
    for style in [2.0f32, 3.0] {
        let v = vals(&[(idx::MODE, 1.0), (idx::FL_STYLE, style), (idx::FL_RATE, 0.5), (idx::FL_FB, 60.0)]);
        let n = (SR * 20.0) as usize;
        let x = sine(440.0, SR, n, 0.4);
        let (l, _) = render_fx(&mut make(&v, SR), &x, &x, 512, SR);
        assert!(bounded(&l));
        let step = |y: &[f32]| y.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        let steady = step(&l[SR as usize..(SR * 3.0) as usize]);
        let all = step(&l[SR as usize..]);
        assert!(all <= steady * 1.25 + 1e-4, "style {style}: {all} vs {steady}");
    }
}

#[test]
fn rotary_brake_slows_with_inertia() {
    let brake_s = 2.0f32;
    let v = vals(&[(idx::MODE, 3.0), (idx::ROT_SPEED, 1.0), (idx::ROT_BRAKE, brake_s), (idx::MIX, 100.0)]);
    let mut g = make(&v, SR);
    let x = noise(1, SR as usize, 0.3);
    render_fx(&mut g, &x, &x, 512, SR);
    let (h0, _) = g.rotary_speeds();
    assert!((h0 - 6.75).abs() < 0.01, "fast {h0}");
    set(&mut g, idx::ROT_SPEED, 2.0);
    // one control tick for the change, then brake_s seconds
    let mut l = vec![0.0f32; CTL];
    let mut r = vec![0.0f32; CTL];
    g.process(&mut l, &mut r, &ctx(SR, 0.0));
    let (h_start, _) = g.rotary_speeds();
    let n = (brake_s * SR) as usize;
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    for (a, b) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        g.process(a, b, &ctx(SR, 0.0));
    }
    let (h, d) = g.rotary_speeds();
    let want = h_start * (-1.0f32).exp();
    assert!((h - want).abs() / want < 0.05, "horn {h}, want {want}");
    assert!(d > 0.0 && d < 5.9, "drum slows too, more slowly: {d}");
    // speeding up takes time too (inertia), the drum longer than the horn
    set(&mut g, idx::ROT_SPEED, 1.0);
    let mut l = vec![0.0f32; 4800];
    let mut r = l.clone();
    g.process(&mut l, &mut r, &ctx(SR, 0.0));
    let (h1, d1) = g.rotary_speeds();
    let (ph, pd) = ((h1 - h) / (6.75 - h), (d1 - d) / (5.9 - d));
    assert!(h1 < 6.5 && ph > 0.0 && pd > 0.0 && ph > 2.0 * pd, "horn {h1} ({ph}), drum {d1} ({pd})");
}

#[test]
fn ring_carrier_tracks_the_key() {
    for key in [1usize, 10] {
        let v = vals(&[
            (idx::MODE, 5.0),
            (idx::SH_TYPE, 1.0),
            (idx::SH_KEY, 1.0),
            (idx::SONG_KEY, key as f32),
            (idx::SH_OCTAVE, -1.0),
            (idx::MIX, 100.0),
        ]);
        let n = (SR * 2.0) as usize;
        let x = vec![0.5f32; n];
        let (l, _) = render_fx(&mut make(&v, SR), &x, &x, 512, SR);
        // count rising zero crossings with sub-sample interpolation over the last second
        let w = &l[n / 2..];
        let mut first = None;
        let mut last = 0.0f64;
        let mut count = 0;
        for i in 1..w.len() {
            if w[i - 1] < 0.0 && w[i] >= 0.0 {
                let t = (i - 1) as f64 + (w[i - 1] / (w[i - 1] - w[i])) as f64;
                if first.is_none() {
                    first = Some(t);
                } else {
                    count += 1;
                }
                last = t;
            }
        }
        let f = count as f64 / ((last - first.unwrap()) / SR as f64);
        let want = 440.0 * ((59.0 + key as f64 - 69.0) / 12.0).exp2() / 2.0;
        let cents = 1200.0 * (f / want).log2();
        assert!(cents.abs() < 1.0, "key {key}: {f} Hz vs {want} ({cents} cents)");
    }
}

#[test]
fn lfo_locks_to_the_bar_also_after_a_jump() {
    let v = vals(&[(idx::MODE, 1.0), (idx::LFO_SYNC, 1.0), (idx::LFO_DIV, 11.0)]);
    let mut g = make(&v, SR);
    let mut m = [0.0f32; METERS];
    let spb = 60.0 / BPM * SR as f64;
    // run up to the first sample of bar 2, then read that one sample's phase
    let pre = (4.0 * spb).round() as usize;
    let mut l = vec![0.0f32; pre];
    let mut r = l.clone();
    for (i, (a, b)) in l.chunks_mut(300).zip(r.chunks_mut(300)).enumerate() {
        g.process(a, b, &ctx(SR, (i * 300) as f64 / spb));
    }
    let mut one_l = [0.0f32];
    let mut one_r = [0.0f32];
    g.process(&mut one_l, &mut one_r, &ctx(SR, pre as f64 / spb));
    g.meters(&mut m);
    let per = 1.0 / (4.0 * spb);
    assert!(m[1] < per as f32 * 1.01 || m[1] > 1.0 - per as f32 * 1.01, "bar line phase {}", m[1]);
    // jump: the playhead lands on bar 9
    g.process(&mut one_l, &mut one_r, &ctx(SR, 32.0));
    g.meters(&mut m);
    assert!(m[1].abs() < 1e-6, "after a jump {}", m[1]);
}

#[test]
fn compat_voices_are_bit_identical() {
    use crate::catalog::{load_preset, new_fx, param_block, presets as cat_presets};
    use crate::dsp::modulation::{Chorus as OldChorus, Phaser as OldPhaser};
    use crate::dsp::stereo::Stereo as OldStereo;
    use crate::model::FxKind;

    fn blocks(kind: FxKind) -> Vec<(String, ParamBlock)> {
        let mut out: Vec<(String, ParamBlock)> = cat_presets(kind)
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut fx = new_fx(1, kind, BPM);
                load_preset(&mut fx, i, BPM);
                (p.name.to_string(), param_block(&fx))
            })
            .collect();
        if out.is_empty() {
            let fx = new_fx(1, kind, BPM);
            out.push(("defaults".into(), param_block(&fx)));
        }
        out
    }
    fn run(p: &mut dyn Processor, x: &[f32], bs: usize, ramp: bool) -> (Vec<f32>, Vec<f32>) {
        let _ftz = NoDenormals::new();
        let mut l = x.to_vec();
        let mut r: Vec<f32> = x.iter().map(|s| -0.5 * s + 0.1 * s * s).collect();
        let mut i = 0;
        let mut beat = 0.0f64;
        while i < l.len() {
            let e = (i + bs).min(l.len());
            let bpm = if ramp { 100.0 + 50.0 * i as f64 / l.len() as f64 } else { BPM };
            let c = ProcessCtx { sample_rate: SR, bpm, beat, playing: true };
            p.process(&mut l[i..e], &mut r[i..e], &c);
            beat += (e - i) as f64 / SR as f64 * bpm / 60.0;
            i = e;
        }
        (l, r)
    }
    let x = beat_loop(SR, (SR * 1.5) as usize);
    for (kind, mode) in [(FxKind::Chorus, 0.0f32), (FxKind::Phaser, 2.0), (FxKind::Stereo, 6.0)] {
        let mut list = blocks(kind);
        // synced and free versions of every preset (the LFO sync row is index 1 in both)
        if kind != FxKind::Stereo {
            let extra: Vec<(String, ParamBlock)> = list
                .iter()
                .map(|(n, pb)| {
                    let mut pb = *pb;
                    pb.values[1] = 1.0 - pb.values[1].round();
                    (format!("{n} (sync flipped)"), pb)
                })
                .collect();
            list.extend(extra);
        }
        assert!(!list.is_empty());
        for (name, pb) in list {
            for ramp in [false, true] {
                let mut old: Box<dyn Processor> = match kind {
                    FxKind::Chorus => Box::new(OldChorus::default()),
                    FxKind::Phaser => Box::new(OldPhaser::default()),
                    _ => Box::new(OldStereo::default()),
                };
                old.prepare(SR, 256);
                old.set_params(&pb);
                // as a migrated project would: values, the old block, then prepare
                let mut new = Gyre::new();
                new.set_values(&vals(&[(idx::MODE, mode), (idx::VOICE, 1.0)]));
                match kind {
                    FxKind::Chorus => new.set_classic_chorus(&pb),
                    FxKind::Phaser => new.set_classic_phaser(&pb),
                    _ => new.set_classic_stereo(&pb),
                }
                new.prepare(SR, 256);
                let a = run(old.as_mut(), &x, 256, ramp);
                let b = run(&mut new, &x, 256, ramp);
                assert!(a == b, "{kind:?} preset {name} (ramp {ramp}) differs");
                assert_eq!(new.tail_samples(), old.tail_samples(), "{name}");
                assert_eq!(new.latency_samples(), 0);
                let (mut ma, mut mb) = ([0.0f32; METERS], [0.0f32; METERS]);
                old.meters(&mut ma);
                new.meters(&mut mb);
                assert_eq!(ma, mb, "{kind:?} {name}: meters");
            }
        }
        // the old block through set_params (an insert whose block arrives after prepare)
        let (_, pb) = blocks(kind).remove(0);
        let mut new = make(&vals(&[(idx::MODE, mode), (idx::VOICE, 1.0)]), SR);
        new.set_params(&pb);
        let mut old: Box<dyn Processor> = match kind {
            FxKind::Chorus => Box::new(OldChorus::default()),
            FxKind::Phaser => Box::new(OldPhaser::default()),
            _ => Box::new(OldStereo::default()),
        };
        old.prepare(SR, MAXB);
        old.set_params(&pb);
        assert!(run(old.as_mut(), &x, 512, false) == run(&mut new, &x, 512, false), "{kind:?} via set_params");
    }
}

#[test]
fn switching_into_and_out_of_a_classic_voice_crossfades() {
    let n = (SR * 1.0) as usize;
    let (cl, cr) = chord(SR, n);
    let mut g = make(&vals(&[(idx::MODE, 2.0)]), SR);
    let a = (SR * 0.3) as usize / 256 * 256;
    let b = (SR * 0.6) as usize / 256 * 256;
    let mut ol = cl.clone();
    let mut or = cr.clone();
    let mut i = 0;
    while i < n {
        let e = (i + 256).min(n);
        if i == a {
            set(&mut g, idx::VOICE, 1.0);
        }
        if i == b {
            set(&mut g, idx::VOICE, 0.0);
        }
        g.process(&mut ol[i..e], &mut or[i..e], &ctx(SR, i as f64 / SR as f64 * BPM / 60.0));
        i = e;
    }
    assert!(bounded(&ol));
    let cs = click_score(&ol[a - 1000..]);
    assert!(cs < 3.0 * click_score(&cl) + 0.01, "{cs}");
}

#[test]
fn duck_keeps_the_hits_dry() {
    let n = (SR * 2.0) as usize;
    let x = beat_loop(SR, n);
    let base = vals(&[(idx::MODE, 1.0), (idx::FL_FB, 80.0), (idx::MIX, 100.0)]);
    let mut ducked = base.clone();
    ducked[idx::DUCK] = 100.0;
    let (a, _) = render_fx(&mut make(&base, SR), &x, &x, 256, SR);
    let (b, _) = render_fx(&mut make(&ducked, SR), &x, &x, 256, SR);
    // right on each hit, the ducked output is much closer to the dry
    let spb = (60.0 / BPM as f32 * SR) as usize;
    let (mut ea, mut eb) = (0.0f32, 0.0f32);
    for k in 1..(n / spb) {
        let w = k * spb + 100..k * spb + 1200;
        ea += max_diff(&a[w.clone()], &x[w.clone()]);
        eb += max_diff(&b[w.clone()], &x[w.clone()]);
    }
    assert!(eb < 0.6 * ea, "ducked {eb} vs {ea}");
}

#[test]
fn safe_bass_keeps_the_lows_out_of_the_effect() {
    let n = (SR * 1.0) as usize;
    let lo = sine(50.0, SR, n, 0.5);
    let v = vals(&[(idx::MODE, 4.0), (idx::TR_DEPTH, 100.0), (idx::SAFE_BASS, 1.0), (idx::SAFE_HZ, 300.0), (idx::MIX, 100.0)]);
    let (l, _) = render_fx(&mut make(&v, SR), &lo, &lo, 256, SR);
    // the tremolo would chop the 50 Hz tone; with Safe bass its level stays put
    let w = &l[n / 4..];
    let env_min = w.chunks(960).map(peak).fold(1.0f32, f32::min);
    assert!(env_min > 0.47, "lows were modulated: {env_min}");
}

#[test]
fn chorus_depth_never_goes_seasick() {
    // at 8 Hz and full depth the pitch swing stays within the chorus's ±18 cents
    let v = vals(&[(idx::MODE, 0.0), (idx::CH_RATE, 8.0), (idx::CH_DEPTH, 100.0), (idx::CH_VOICES, 1.0), (idx::MIX, 100.0)]);
    let n = (SR * 1.0) as usize;
    let x = sine(1000.0, SR, n, 0.5);
    let (l, _) = render_fx(&mut make(&v, SR), &x, &x, 256, SR);
    // instantaneous frequency from zero-crossing intervals
    let mut last = None;
    let mut worst = 0.0f64;
    for i in (n / 4)..n {
        if l[i - 1] < 0.0 && l[i] >= 0.0 {
            let t = (i - 1) as f64 + (l[i - 1] / (l[i - 1] - l[i])) as f64;
            if let Some(p) = last {
                let f: f64 = SR as f64 / (t - p);
                worst = worst.max((1200.0 * (f / 1000.0).log2()).abs());
            }
            last = Some(t);
        }
    }
    assert!(worst < 22.0, "pitch swing {worst} cents");
}

#[test]
fn feedback_extremes_stay_bounded_for_a_long_run() {
    // the design's ten-minute run, shortened to 30 s (debug builds): flange and phase at 95 %,
    // the shifting echo at 110 %, on a full-scale square
    let n = (SR * 30.0) as usize;
    let x: Vec<f32> = (0..n).map(|i| if (i / 200) % 2 == 0 { 1.0 } else { -1.0 }).collect();
    for v in [
        vals(&[(idx::MODE, 1.0), (idx::FL_FB, 95.0), (idx::FL_DIFFUSE, 100.0), (idx::MIX, 100.0)]),
        vals(&[(idx::MODE, 1.0), (idx::FL_STYLE, 2.0), (idx::FL_FB, -95.0), (idx::MIX, 100.0)]),
        vals(&[(idx::MODE, 2.0), (idx::PH_STAGES, 11.0), (idx::PH_FB, 95.0), (idx::MIX, 100.0)]),
        vals(&[(idx::MODE, 5.0), (idx::SH_TYPE, 2.0), (idx::SH_FB, 110.0), (idx::SH_DELAY, 30.0), (idx::MIX, 100.0)]),
    ] {
        let mut g = make(&v, SR);
        let (l, r) = render_fx(&mut g, &x, &x, 1024, SR);
        assert!(all_finite(&l) && all_finite(&r));
        let pk = peak(&l[n - (SR as usize)..]).max(peak(&r[n - (SR as usize)..]));
        assert!(pk < 3.0, "mode {}: peak {pk}", v[idx::MODE]);
        assert_eq!(g.guard.faults, 0);
    }
    // a sustaining echo reports an open tail
    let mut g = make(&vals(&[(idx::MODE, 5.0), (idx::SH_TYPE, 2.0), (idx::SH_FB, 105.0)]), SR);
    let x = noise(2, 4096, 0.3);
    render_fx(&mut g, &x, &x, 512, SR);
    assert_eq!(g.tail_samples(), None);
}
