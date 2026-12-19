use super::params::{idx, FACE, N, STYLES, TABLE};
use super::presets::PRESETS;
use super::*;
use crate::catalog::{new_fx, param_block};
use crate::dsp::limiter_v2::LimiterV2;
use crate::dsp::master::Master;
use crate::dsp::suite::kit::{check_table, preset_values};
use crate::dsp::suite::testkit::*;
use crate::mastering;
use crate::model::FxKind;

fn vals() -> Vec<f32> {
    TABLE.iter().map(|d| d.def as f32).collect()
}

fn with(pairs: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vals();
    for (i, x) in pairs {
        v[*i] = *x;
    }
    v
}

fn crest(sr: f32, v: &[f32]) -> Crest {
    let mut c = Crest::new();
    c.set_values(v);
    c.prepare(sr, 4096);
    c
}

fn run(v: &[f32], l: &[f32], r: &[f32], bs: usize, sr: f32) -> (Vec<f32>, Vec<f32>) {
    let mut c = crest(sr, v);
    render_fx(&mut c, l, r, bs, sr)
}

/// A house-ish test mix: kick loop, bass, a little noise; L and R differ.
fn music(sr: f32, n: usize) -> (Vec<f32>, Vec<f32>) {
    let k = beat_loop(sr, n);
    let b = sine(55.0, sr, n, 0.25);
    let h = noise(3, n, 0.05);
    let h2 = noise(4, n, 0.05);
    let l = (0..n).map(|i| k[i] + b[i] + h[i]).collect();
    let r = (0..n).map(|i| k[i] + b[i] + h2[i]).collect();
    (l, r)
}

fn tp_db(x: &[f32]) -> f32 {
    db(mastering::true_peak(x))
}

fn goertzel(x: &[f32], f: f32, sr: f32) -> f32 {
    let w = std::f64::consts::TAU * f as f64 / sr as f64;
    let (mut s1, mut s2) = (0f64, 0f64);
    let c = 2.0 * w.cos();
    for (i, v) in x.iter().enumerate() {
        // Hann window
        let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / x.len() as f64).cos();
        let s = *v as f64 * h + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    ((s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0).sqrt() / x.len() as f64) as f32
}

#[test]
fn table_is_valid() {
    check_table(&TABLE).unwrap();
    assert_eq!(TABLE.len(), N);
    for (i, id) in [
        (idx::DITHER, "dither"),
        (idx::MODE, "mode"),
        (idx::KSCALE, "kscale"),
        (idx::C_OUT, "c.out"),
        (idx::C_X1 + 2, "c.x3"),
        (idx::C_TRIM + 3, "c.b4.trim"),
        (idx::C_BSHAPE + 3, "c.b4.shape"),
        (idx::M_CLIP, "m.clip"),
        (idx::M_EQ + 4, "m.eq5"),
        (idx::M_THR + 2, "m.thr3"),
        (idx::M_STYLE_T, "m.style_t"),
        (idx::LEGACY, "legacy"),
    ] {
        assert_eq!(TABLE[i].id, id);
    }
    for f in FACE.iter().flatten() {
        assert!(*f < N);
    }
    assert_eq!(FACE[0], [0, 1, 2, 3, 4, 5, 6, 7]);
}

fn limit_block(gain: f64) -> crate::processor::ParamBlock {
    let mut fx = new_fx(1, FxKind::Limit, 128.0);
    fx.params.insert("gain".into(), gain);
    fx.params.insert("ceil".into(), -1.0);
    fx.params.insert("look".into(), 2.5);
    fx.params.insert("rel".into(), 60.0);
    param_block(&fx)
}

fn master_block() -> (crate::model::Fx, crate::processor::ParamBlock) {
    let mut fx = new_fx(1, FxKind::Master, 128.0);
    for (k, v) in [("drive", 6.0), ("sub", -1.5), ("pres", 1.0), ("clip", 40.0), ("match", 0.0)] {
        fx.params.insert(k.into(), v);
    }
    let pb = param_block(&fx);
    (fx, pb)
}

#[test]
fn legacy_is_bit_identical_to_the_engine_devices() {
    for &sr in &[44_100.0f32, 48_000.0, 96_000.0] {
        let n = (sr * 1.5) as usize;
        let (l, r) = music(sr, n);
        let l: Vec<f32> = l.iter().map(|x| x * 1.4).collect();
        for &bs in &[64usize, 256, 1024] {
            // Engine Limiter
            let pb = limit_block(6.0);
            let mut old = LimiterV2::default();
            old.prepare(sr, 4096);
            old.set_params(&pb);
            let want = render_fx(&mut old, &l, &r, bs, sr);
            let mut c = crest(sr, &with(&[(idx::MODE, 3.0), (idx::LEGACY, 0.0)]));
            c.set_params(&pb);
            let got = render_fx(&mut c, &l, &r, bs, sr);
            assert!(want.0 == got.0 && want.1 == got.1, "limiter sr {sr} bs {bs}");
            let mut fx = new_fx(1, FxKind::Limit, 128.0);
            fx.params.insert("look".into(), 2.5);
            assert_eq!(c.latency_samples(), crate::catalog::latency(&fx, sr));
            // Engine Master
            let (fx, pb) = master_block();
            let mut old = Master::default();
            old.prepare(sr, 4096);
            old.set_params(&pb);
            let want = render_fx(&mut old, &l, &r, bs, sr);
            let mut c = crest(sr, &with(&[(idx::MODE, 3.0), (idx::LEGACY, 1.0)]));
            c.set_params(&pb);
            let got = render_fx(&mut c, &l, &r, bs, sr);
            assert!(want.0 == got.0 && want.1 == got.1, "master sr {sr} bs {bs}");
            assert_eq!(c.latency_samples(), crate::catalog::latency(&fx, sr));
        }
    }
}

#[test]
fn steady_style_is_limiter_v2() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 48_000);
    for &bs in &[64usize, 512, 1000] {
        let pb = {
            let mut fx = new_fx(1, FxKind::Limit, 128.0);
            fx.params.insert("gain".into(), 8.0);
            fx.params.insert("ceil".into(), -1.0);
            param_block(&fx)
        };
        let mut old = LimiterV2::default();
        old.prepare(sr, 4096);
        old.set_params(&pb);
        let want = render_fx(&mut old, &l, &r, bs, sr);
        let v = with(&[(idx::STYLE, 8.0), (idx::LQUAL, 0.0), (idx::GAIN, 8.0), (idx::CEIL, -1.0)]);
        let got = run(&v, &l, &r, bs, sr);
        assert!(want.0 == got.0 && want.1 == got.1, "bs {bs}: {}", max_diff(&want.0, &got.0));
    }
}

/// A sine at a quarter of the rate with a 45° phase: every sample sits 3 dB under the peak
/// (EBU Tech 3341's inter-sample test), and a 0 dBFS sweep near Nyquist.
fn hard_signals(sr: f32, n: usize) -> Vec<Vec<f32>> {
    let isp: Vec<f32> = (0..n).map(|i| (std::f32::consts::FRAC_PI_2 * i as f32 + std::f32::consts::FRAC_PI_4).sin()).collect();
    let sweep: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f64 / sr as f64;
            let dur = n as f64 / sr as f64;
            let (f0, f1) = (0.3 * sr as f64, 0.49 * sr as f64);
            (std::f64::consts::TAU * (f0 * t + (f1 - f0) * t * t / (2.0 * dur))).sin() as f32
        })
        .collect();
    let (m, _) = music(sr, n);
    let m: Vec<f32> = m.iter().map(|x| x * 3.0).collect();
    vec![isp, sweep, m]
}

#[test]
fn true_peak_stays_under_the_ceiling_in_every_style() {
    let sr = 48_000.0;
    let sigs = hard_signals(sr, 24_000);
    let mut bad = Vec::new();
    for style in 0..10 {
        for &q in &[0.0f32, 2.0] {
            if q == 0.0 && style % 3 != 0 {
                continue;
            }
            for (k, s) in sigs.iter().enumerate() {
                let v = with(&[(idx::STYLE, style as f32), (idx::LQUAL, q), (idx::GAIN, 6.0), (idx::CEIL, -1.0)]);
                let (ol, or) = run(&v, s, s, 256, sr);
                let t = tp_db(&ol).max(tp_db(&or));
                if t > -1.0 + 0.1 {
                    bad.push(format!("{} q{q} sig{k}: {t:.3} dBTP", STYLES[style]));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn reported_latency_matches_an_impulse() {
    let sr = 48_000.0;
    let n = 4800;
    let mut x = vec![0f32; n];
    x[1000] = 0.25;
    for v in [
        with(&[]),
        with(&[(idx::LQUAL, 0.0), (idx::LOOK, 5.0)]),
        with(&[(idx::STYLE, 8.0)]),
        with(&[(idx::MODE, 1.0), (idx::C_QUAL, 3.0)]),
        with(&[(idx::MODE, 1.0), (idx::C_QUAL, 0.0)]),
        with(&[(idx::MODE, 2.0)]),
    ] {
        let mut c = crest(sr, &v);
        let lat = c.latency_samples();
        let (ol, _) = render_fx(&mut c, &x, &x, 128, sr);
        let at = ol.iter().enumerate().fold((0, 0f32), |m, (i, y)| if y.abs() > m.1 { (i, y.abs()) } else { m }).0;
        // the minimum-phase oversampling pairs put the impulse's peak a little after their
        // low-frequency delay (what the latency compensates); Master has two pairs
        let tol = if v[idx::MODE] == 2.0 { 2 } else { 1 };
        assert!((at as i64 - 1000 - lat as i64).abs() <= tol, "mode {} latency {lat}, impulse at {}", v[idx::MODE], at - 1000);
    }
}

/// Harmonic distortion (dB) of a 60 Hz bass note pushed 6 dB into the limiter.
fn thd(style: usize) -> f32 {
    let sr = 48_000.0;
    let n = 96_000;
    let s = sine(60.0, sr, n, 1.0);
    let v = with(&[(idx::STYLE, style as f32), (idx::GAIN, 6.0), (idx::CEIL, -1.0), (idx::LQUAL, 2.0)]);
    let (o, _) = run(&v, &s, &s, 256, sr);
    let tail = &o[48_000..];
    let f = goertzel(tail, 60.0, sr);
    let h: f32 = (2..8).map(|k| goertzel(tail, 60.0 * k as f32, sr).powi(2)).sum::<f32>().sqrt();
    db(h / f)
}

#[test]
fn styles_rank_by_distortion() {
    let t: Vec<f32> = (0..10).map(thd).collect();
    let (guard, bite, even) = (t[6], t[4], t[3]);
    assert!(guard <= even + 0.5, "Guard {guard} vs Even {even}: {t:?}");
    assert!(bite >= even, "Bite {bite} vs Even {even}: {t:?}");
    assert!(t.iter().all(|x| *x < -15.0), "{t:?}");
    for (i, x) in t.iter().enumerate() {
        if i != 4 {
            assert!(guard <= *x + 0.5, "Guard {guard} vs {} {x}", STYLES[i]);
            assert!(bite >= *x - 0.5, "Bite {bite} vs {} {x}", STYLES[i]);
        }
    }
}

/// Peak of the first 10 ms (the attack) over RMS of the first 60 ms of each kick, averaged (dB).
fn kick_crest(x: &[f32], sr: f32, offset: usize) -> f32 {
    let spb = (60.0 / BPM as f32 * sr) as usize;
    let (a, b) = ((0.010 * sr) as usize, (0.06 * sr) as usize);
    let mut acc = 0.0;
    let mut k = 0;
    let mut at = spb * 2 + offset;
    while at + b < x.len() {
        acc += db(peak(&x[at..at + a]) / rms(&x[at..at + b]));
        k += 1;
        at += spb;
    }
    acc / k as f32
}

#[test]
fn thump_keeps_the_kick_onset() {
    let sr = 48_000.0;
    let n = 48_000 * 3;
    let k = beat_loop(sr, n);
    let b = sine(110.0, sr, n, 0.15);
    let x: Vec<f32> = (0..n).map(|i| k[i] + b[i]).collect();
    let v = with(&[(idx::STYLE, 1.0), (idx::GAIN, 6.0), (idx::CEIL, -1.0)]);
    let mut c = crest(sr, &v);
    let lat = c.latency_samples();
    let (o, _) = render_fx(&mut c, &x, &x, 256, sr);
    let ci = kick_crest(&x, sr, 0);
    let co = kick_crest(&o, sr, lat);
    let ve = with(&[(idx::STYLE, 3.0), (idx::GAIN, 6.0), (idx::CEIL, -1.0)]);
    let (oe, _) = run(&ve, &x, &x, 256, sr);
    let ce = kick_crest(&oe, sr, lat);
    assert!((ci - co).abs() <= 1.0, "kick crest in {ci} Thump {co} (Even {ce})");
}

#[test]
fn every_clip_shape_is_a_wire_below_its_knee() {
    let sr = 48_000.0;
    let s = sine(997.0, sr, 9600, 0.3);
    for shape in 0..8 {
        let v = with(&[(idx::MODE, 1.0), (idx::C_SHAPE, shape as f32), (idx::C_SOFT, 50.0), (idx::C_CEIL, 0.0), (idx::C_QUAL, 0.0)]);
        let (o, _) = run(&v, &s, &s, 128, sr);
        let d = max_diff(&o, &s);
        assert!(d < 1e-6, "{shape}: {d}");
    }
}

#[test]
fn clip_aliasing_at_8x_is_low() {
    let sr = 48_000.0;
    let n = 48_000;
    let s = sine(5000.0, sr, n, 0.5);
    for shape in [0.0f32, 1.0, 5.0] {
        let v = with(&[(idx::MODE, 1.0), (idx::C_SHAPE, shape), (idx::C_DRIVE, 12.0), (idx::C_CEIL, -6.0), (idx::C_QUAL, 3.0)]);
        let (o, _) = run(&v, &s, &s, 256, sr);
        let tail = &o[4800..];
        let f = goertzel(tail, 5000.0, sr);
        for alias in [3000.0f32, 7000.0, 13_000.0, 17_000.0, 23_000.0] {
            let a = db(goertzel(tail, alias, sr) / f);
            assert!(a < -60.0, "shape {shape}: alias at {alias} Hz {a:.1} dB");
        }
    }
}

#[test]
fn bands_sum_flat_without_drive() {
    let sr = 48_000.0;
    let x = noise(9, 24_000, 0.1);
    let one = run(&with(&[(idx::MODE, 1.0)]), &x, &x, 128, sr);
    for bands in 1..4 {
        let more = run(&with(&[(idx::MODE, 1.0), (idx::C_BANDS, bands as f32)]), &x, &x, 128, sr);
        assert!(max_diff(&one.0, &more.0) < 1e-5, "{bands}: {}", max_diff(&one.0, &more.0));
    }
}

#[test]
fn set_output_puts_the_loudest_peak_on_the_ceiling() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 48_000);
    let mut v = with(&[(idx::MODE, 1.0), (idx::C_DRIVE, 6.0), (idx::C_CEIL, -1.0), (idx::C_SOFT, 60.0)]);
    let g = set_output_db(&v, &l, &r, sr);
    v[idx::C_OUT] = g;
    let (ol, or) = run(&v, &l, &r, 512, sr);
    let pk = db(peak(&ol).max(peak(&or)));
    assert!((pk + 1.0).abs() <= 0.05, "peak {pk} (gain {g})");
}

#[test]
fn dither_level_shape_and_silence() {
    let sr = 48_000.0;
    let n = 48_000;
    let x = sine(440.0, sr, n, 0.01);
    let lsb = 1.0 / 32_768.0f64;
    let mut lf = [0f64; 3];
    for shape in 0..3 {
        let mut d = finish::Dither::default();
        d.prepare(sr);
        d.set(16, shape);
        let (mut l, mut r) = (x.clone(), x.clone());
        d.run(&mut l, &mut r);
        let e: Vec<f64> = l.iter().zip(&x).map(|(a, b)| (*a - *b) as f64).collect();
        let rms = (e.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt();
        if shape == 0 {
            let want = 20.0 * (lsb / 2.0).log10();
            assert!((20.0 * rms.log10() - want).abs() < 0.7, "flat {} vs {want}", 20.0 * rms.log10());
        }
        // low-frequency part of the error: a 16-sample average
        let avg: Vec<f64> = e.chunks(16).map(|c| c.iter().sum::<f64>() / 16.0).collect();
        lf[shape] = (avg.iter().map(|v| v * v).sum::<f64>() / avg.len() as f64).sqrt();
    }
    assert!(lf[1] < lf[0] * 0.7 && lf[2] < lf[0] * 0.7, "{lf:?}");
    // digital silence stays silent
    let mut d = finish::Dither::default();
    d.prepare(sr);
    d.set(16, 2);
    let (mut l, mut r) = (vec![0f32; 4800], vec![0f32; 4800]);
    d.run(&mut l, &mut r);
    assert!(l[480..].iter().chain(&r[480..]).all(|v| *v == 0.0));
}

#[test]
fn level_match_compares_at_equal_loudness() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 48_000 * 8);
    let v = with(&[(idx::GAIN, 10.0), (idx::MATCH, 1.0)]);
    let (ol, or) = run(&v, &l, &r, 512, sr);
    let a = mastering::measure(&l[48_000 * 5..], &r[48_000 * 5..], sr).unwrap().0;
    let b = mastering::measure(&ol[48_000 * 5..], &or[48_000 * 5..], sr).unwrap().0;
    assert!((a - b).abs() < 1.0, "in {a} out {b}");
}

#[test]
fn loudness_readouts_and_platform_preview() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 48_000 * 6);
    let v = with(&[(idx::GAIN, 12.0), (idx::PLATFORM, 1.0)]);
    let mut c = crest(sr, &v);
    let (ol, _) = render_fx(&mut c, &l, &r, 512, sr);
    let mut m = [0f32; METERS];
    c.meters(&mut m);
    assert!(m[3] > -12.0 && m[3] < -3.0, "integrated {}", m[3]);
    assert!((m[7] - (-14.0 - m[3])).abs() < 1e-3);
    assert!((m[9] - (-14.0 - m[3])).abs() < 0.5, "preview {} for integrated {}", m[9], m[3]);
    // the preview turned the output down
    assert!(rms(&ol[48_000 * 5..]) < rms(&l[48_000 * 5..]) * 1.2);
}

/// Runs a value set over the music, switches to another halfway (same instance) and returns
/// (steady click score of each, switched score).
fn switch_clicks(a: &[f32], b: &[f32], bs: usize) -> (f32, f32, f32) {
    let sr = 48_000.0;
    let n = 48_000;
    let half = 24_000;
    let (l, r) = music(sr, n);
    let pb = limit_block(4.0);
    let steady = |v: &[f32]| {
        let mut c = crest(sr, v);
        c.set_params(&pb);
        let (o, _) = render_fx(&mut c, &l, &r, bs, sr);
        click_score(&o[9600..])
    };
    let (sa, sb) = (steady(a), steady(b));
    let mut c = crest(sr, a);
    c.set_params(&pb);
    let (mut sl, mut sr_) = (l.clone(), r.clone());
    render_fx_into(&mut c, &mut sl[..half], &mut sr_[..half], bs, sr);
    c.set_values(b);
    c.set_params(&pb);
    render_fx_into(&mut c, &mut sl[half..], &mut sr_[half..], bs, sr);
    assert!(all_finite(&sl));
    (sa, sb, click_score(&sl[half - 2000..]))
}

fn render_fx_into(p: &mut Crest, l: &mut [f32], r: &mut [f32], bs: usize, sr: f32) {
    let mut at = 0;
    while at < l.len() {
        let e = (at + bs).min(l.len());
        p.process(&mut l[at..e], &mut r[at..e], &ctx(sr, 0.0));
        at = e;
    }
}

#[test]
fn mode_switches_do_not_click() {
    let mode = |m: usize| with(&[(idx::MODE, m as f32), (idx::GAIN, 4.0), (idx::C_DRIVE, 4.0), (idx::M_GAIN, 4.0)]);
    for a in 0..4 {
        for b in 0..4 {
            if a == b {
                continue;
            }
            let (sa, sb, sw) = switch_clicks(&mode(a), &mode(b), 128);
            assert!(sw <= 1.5 * sa.max(sb) + 0.005, "{a} → {b}: {sw} vs {sa} / {sb}");
        }
    }
}

#[test]
fn discrete_changes_crossfade_without_clicks() {
    let base = with(&[(idx::GAIN, 6.0)]);
    let changes: &[(usize, f32)] = &[
        (idx::STYLE, 8.0),
        (idx::STYLE, 4.0),
        (idx::STYLE, 9.0),
        (idx::STYLE, 5.0),
        (idx::LOOK, 1.5),
        (idx::LQUAL, 4.0),
        (idx::DC, 1.0),
        (idx::DITHER, 1.0),
    ];
    for (row, x) in changes {
        let mut b = base.clone();
        b[*row] = *x;
        let (sa, sb, sw) = switch_clicks(&base, &b, 128);
        assert!(sw <= 1.5 * sa.max(sb) + 0.005, "{} → {x}: {sw} vs {sa} / {sb}", TABLE[*row].id);
    }
    let base = with(&[(idx::MODE, 1.0), (idx::C_DRIVE, 6.0)]);
    let changes: &[(usize, f32)] = &[
        (idx::C_SHAPE, 6.0),
        (idx::C_SHAPE, 2.0),
        (idx::C_BANDS, 3.0),
        (idx::C_WHERE, 3.0),
        (idx::C_QUAL, 4.0),
        (idx::C_SOFT, 0.0),
        (idx::C_DRIVE, 20.0),
    ];
    for (row, x) in changes {
        let mut b = base.clone();
        b[*row] = *x;
        let (sa, sb, sw) = switch_clicks(&base, &b, 128);
        assert!(sw <= 1.5 * sa.max(sb) + 0.005, "{} → {x}: {sw} vs {sa} / {sb}", TABLE[*row].id);
    }
    let base = with(&[(idx::MODE, 2.0), (idx::M_GAIN, 5.0)]);
    let changes: &[(usize, f32)] = &[
        (idx::M_STYLE, 4.0),
        (idx::M_CLIP_SHAPE, 6.0),
        (idx::M_CLIP_AMT, 80.0),
        (idx::M_EQ, 4.0),
        (idx::M_THR + 1, -24.0),
        (idx::M_LOW_CTL, 100.0),
    ];
    for (row, x) in changes {
        let mut b = base.clone();
        b[*row] = *x;
        let (sa, sb, sw) = switch_clicks(&base, &b, 128);
        assert!(sw <= 1.5 * sa.max(sb) + 0.005, "{} → {x}: {sw} vs {sa} / {sb}", TABLE[*row].id);
    }
}

fn mode_sets() -> Vec<Vec<f32>> {
    let club = PRESETS.iter().find(|p| p.name == "Club Master").unwrap();
    let mut m = vals();
    preset_values(&TABLE, club, &mut m).unwrap();
    vec![
        with(&[(idx::GAIN, 8.0)]),
        with(&[(idx::GAIN, 8.0), (idx::STYLE, 2.0)]),
        with(&[(idx::GAIN, 8.0), (idx::STYLE, 8.0)]),
        with(&[(idx::GAIN, 8.0), (idx::STYLE, 9.0), (idx::DITHER, 1.0)]),
        with(&[(idx::MODE, 1.0), (idx::C_DRIVE, 8.0), (idx::C_BANDS, 3.0), (idx::C_WHERE, 3.0)]),
        m,
    ]
}

#[test]
fn same_input_same_output_and_block_size_independent() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 24_000);
    for v in mode_sets() {
        let a = run(&v, &l, &r, 64, sr);
        let b = run(&v, &l, &r, 64, sr);
        assert!(a.0 == b.0 && a.1 == b.1);
        for &bs in &BLOCKS {
            let c = run(&v, &l, &r, bs, sr);
            let d = max_diff(&a.0, &c.0).max(max_diff(&a.1, &c.1));
            assert!(d == 0.0, "mode {} style {} bs {bs}: {d}", v[idx::MODE], v[idx::STYLE]);
        }
    }
}

#[test]
fn every_rate_works_and_holds_the_ceiling() {
    for &sr in &RATES {
        let n = (sr * 0.75) as usize;
        let (l, r) = music(sr, n);
        let l: Vec<f32> = l.iter().map(|x| x * 2.0).collect();
        for v in mode_sets() {
            let (ol, or) = run(&v, &l, &r, 512, sr);
            assert!(all_finite(&ol) && all_finite(&or));
            let pk = peak(&ol).max(peak(&or));
            // M+S clipping holds mid and side each at the ceiling: L or R may reach twice it
            let top = if v[idx::C_WHERE] == 3.0 { 2.2 } else { 1.5 };
            assert!(pk > 0.05 && pk < top, "sr {sr} mode {}: {pk}", v[idx::MODE]);
            if v[idx::MODE] == 0.0 && v[idx::DITHER] == 0.0 {
                let t = tp_db(&ol).max(tp_db(&or));
                assert!(t <= -0.9, "sr {sr}: {t}");
            }
        }
    }
}

#[test]
fn every_preset_loads_and_renders_clean() {
    let sr = 48_000.0;
    let n = 48_000;
    let half = n / 2;
    let (l, r) = music(sr, n);
    let mut bad = Vec::new();
    let (dl, _) = run(&vals(), &l, &r, 256, sr);
    let c_def = click_score(&dl[9600..]);
    for p in PRESETS {
        let mut v = vals();
        preset_values(&TABLE, p, &mut v).unwrap();
        let (ol, or) = run(&v, &l, &r, 256, sr);
        let pk = peak(&ol).max(peak(&or));
        let c = click_score(&ol[9600..]).max(click_score(&or[9600..]));
        let (_, _, sw) = switch_clicks(&vals(), &v, 256);
        if !all_finite(&ol) || !(pk > 0.05 && pk < 1.6) || sw > 1.5 * c.max(c_def) + 0.01 {
            bad.push(format!("{}: peak {pk}, click on load {sw} vs {c} / {c_def}", p.name));
        }
        let _ = half;
    }
    assert!(bad.is_empty(), "{bad:?}");
    assert!(PRESETS.iter().filter(|p| p.start_here).count() >= 6);
}

#[test]
fn every_row_at_its_extremes_in_every_mode() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 9600);
    let mut bad = Vec::new();
    for mode in 0..3 {
        for (i, x) in extremes(&TABLE) {
            if i == idx::MODE {
                continue;
            }
            let mut v = with(&[(idx::MODE, mode as f32)]);
            v[i] = x;
            let (ol, or) = run(&v, &l, &r, 512, sr);
            let pk = peak(&ol).max(peak(&or));
            if !all_finite(&ol) || !all_finite(&or) || pk > 4.0 {
                bad.push(format!("mode {mode} {} = {x}: {pk}", TABLE[i].id));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn random_settings_stay_finite_and_bounded() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 512 * 2000);
    let mut c = crest(sr, &vals());
    c.set_params(&limit_block(3.0));
    let mut g = Lcg(11);
    let mut v = vals();
    let (mut bl, mut br) = (vec![0f32; 512], vec![0f32; 512]);
    for k in 0..2000 {
        random_values(&TABLE, &mut g, &mut v);
        c.set_values(&v);
        bl.copy_from_slice(&l[k * 512..(k + 1) * 512]);
        br.copy_from_slice(&r[k * 512..(k + 1) * 512]);
        c.process(&mut bl, &mut br, &ctx(sr, 0.0));
        assert!(all_finite(&bl) && all_finite(&br), "set {k}");
        assert!(peak(&bl).max(peak(&br)) <= 3.99, "set {k}");
    }
    assert_eq!(c.guard.faults, 0);
}

#[test]
fn assistant_hits_the_target_and_listens_to_the_drops() {
    let sr = 48_000.0;
    let n = 48_000 * 12;
    let (l, r) = music(sr, n);
    let o = assistant::AssistOptions { style: 0, target_lufs: -9.0, ceiling_db: -0.5, ..Default::default() };
    let a = assistant::assist(&l, &r, sr, &vals(), &o).unwrap();
    assert!((a.lufs + 9.0).abs() <= 0.1, "{} after {} renders", a.lufs, a.renders);
    let (ol, or) = assistant::render(&a.values, &l, &r, sr);
    let m = mastering::measure(&ol, &or, sr).unwrap();
    assert!((m.0 + 9.0).abs() <= 0.1 && m.1 <= -0.4, "{m:?}");
    assert!(!a.explain.is_empty());
    // a quiet intro, then the drop: drop-aware aims the drop at the target
    let half = n / 2;
    let ql: Vec<f32> = l.iter().enumerate().map(|(i, x)| if i < half { x * 0.3 } else { *x }).collect();
    let qr: Vec<f32> = r.iter().enumerate().map(|(i, x)| if i < half { x * 0.3 } else { *x }).collect();
    let o = assistant::AssistOptions { drop_aware: true, drops: vec![(half, n)], ..o };
    let a = assistant::assist(&ql, &qr, sr, &vals(), &o).unwrap();
    let (ol, or) = assistant::render(&a.values, &ql, &qr, sr);
    let drop = mastering::measure(&ol[half..], &or[half..], sr).unwrap().0;
    let whole = mastering::measure(&ol, &or, sr).unwrap().0;
    assert!((drop + 9.0).abs() <= 0.15, "drop {drop}");
    assert!(whole < drop - 0.5, "whole {whole} drop {drop}");
}

#[test]
fn punch_lifts_or_softens_attacks_above_the_low_end_and_passes_the_audio_at_zero() {
    use super::chain::{GripPunch, PunchStage};
    let sr = 48_000.0f32;
    // a click every 1/4 s: a sharp 3 kHz burst that decays over 30 ms
    let hit = |i: usize| {
        let t = (i % 12_000) as f32 / sr;
        0.5 * (std::f32::consts::TAU * 3000.0 * t).sin() * (-t / 0.03).exp()
    };
    let run = |amount: f32| {
        let mut p = GripPunch::default();
        p.prepare(sr);
        p.set(amount, 120.0);
        let mut out = Vec::with_capacity(96_000);
        for i in 0..96_000 {
            let x = hit(i) as f64;
            out.push(p.tick(x, x).0 as f32);
        }
        out
    };
    // the attacks' energy: the first 5 ms of every hit in the second second
    let peak = |v: &[f32]| (48_000..96_000).filter(|i| i % 12_000 < 240).map(|i| v[i] * v[i]).sum::<f32>().sqrt();
    let flat = run(0.0);
    assert!((0..96_000).all(|i| flat[i] == hit(i)), "at 0 the audio passes untouched");
    let dry = peak(&flat);
    let more = peak(&run(1.0));
    let less = peak(&run(-1.0));
    assert!(more > dry * 1.05, "Punch up lifts the attacks: {more} vs {dry}");
    assert!(less < dry * 0.95, "Punch down softens them: {less} vs {dry}");
    assert!(more < dry * 2.0, "at most a few dB: {more} vs {dry}");
}
