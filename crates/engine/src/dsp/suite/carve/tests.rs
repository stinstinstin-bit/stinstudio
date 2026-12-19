//! Carve's tests: the table and presets, extremes and fuzz, clicks on every structural switch,
//! determinism and block-size / rate independence, Legacy bit for bit (and the move to EQ),
//! shapes and Natural near Nyquist, the phase modes, dynamic / keyed / Beat bands, spectral
//! taming, Match, Sketch, the resonance finder, Split and the value paths (design section 10).

use super::fit::{self, FitBand, GRID};
use super::*;
use crate::dsp::shared::eqband::EqBand;
use crate::dsp::suite::kit::{check_table, index_of, preset_values, to_normalized};
use crate::dsp::suite::testkit::*;
use crate::processor::BandParams;

type V = Vec<f32>;

fn vals() -> V {
    let mut v = vec![0.0; SLOTS];
    kit::defaults_into(PARAMS, &mut v);
    v
}

fn carve(sr: f32, v: &V) -> Carve {
    let mut c = Carve::new();
    c.set_values(v);
    c.prepare(sr, 2048);
    c
}

fn run(v: &V, l: &[f32], r: &[f32], bs: usize, sr: f32) -> (V, V) {
    let mut c = carve(sr, v);
    render_fx(&mut c, l, r, bs, sr)
}

fn music(sr: f32, n: usize) -> (V, V) {
    let k = beat_loop(sr, n);
    let nz = noise(5, n, 0.05);
    let l: V = (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            0.4 * k[i] + 0.2 * (std::f32::consts::TAU * 55.0 * t).sin() + 0.1 * (std::f32::consts::TAU * 880.0 * t).sin() + nz[i]
        })
        .collect();
    let r: V = (0..n).map(|i| 0.9 * l[i] + 0.05 * nz[(i + 17) % n]).collect();
    (l, r)
}

fn tones(sr: f32, n: usize) -> (V, V) {
    let a = sine(220.0, sr, n, 0.3);
    let b = sine(3000.0, sr, n, 0.1);
    let l: V = a.iter().zip(&b).map(|(x, y)| x + y).collect();
    (l.clone(), l)
}

/// Steady gain (dB) of a sine at `f` through `c`.
fn gain_at(c: &mut Carve, f: f32, sr: f32) -> f32 {
    let n = (sr * 0.6) as usize;
    let x = sine(f, sr, n, 0.1);
    let (y, _) = render_fx(c, &x, &x, 512, sr);
    let lat = c.latency_samples();
    let a = n / 2;
    db(rms(&y[a..n]) / rms(&x[a - lat.min(a)..n - lat.min(a)]))
}

fn band_set(v: &mut V, b: usize, shape: Shape, f: f32, g: f32, q: f32, slope: f32) {
    v[row(b, F_ON)] = 1.0;
    v[row(b, F_SHAPE)] = shape.index() as f32;
    v[row(b, F_FREQ)] = f;
    v[row(b, F_GAIN)] = g;
    v[row(b, F_Q)] = q;
    v[row(b, F_SLOPE)] = slope;
}

// ------------------------------------------------------------------ table, presets, ranges

#[test]
fn table_is_valid_and_the_face_is_in_place() {
    check_table(PARAMS).unwrap();
    assert_eq!(PARAMS.len(), SLOTS);
    let face: Vec<&str> = PARAMS[..8].iter().map(|d| d.label).collect();
    assert_eq!(face, ["FREQ", "GAIN", "WIDTH", "SHAPE", "MOVE", "WHERE", "CHARACTER", "OUTPUT"]);
    assert_eq!(PARAMS[idx::MODE].options.unwrap(), &MODES);
    let mut seen = std::collections::HashSet::new();
    for b in 0..BANDS {
        for f in 0..NF {
            assert!(seen.insert(row(b, f)), "row clash at band {b} field {f}");
            assert!(PARAMS[row(b, f)].id.starts_with(&format!("b{}_", b + 1)));
        }
    }
    assert_eq!(index_of(PARAMS, "b24_follow"), Some(SLOTS - 1));
}

#[test]
fn presets_load_and_render_clean() {
    let sr = SR;
    let (l, r) = music(sr, 48_000);
    let dry_click = click_score(&l).max(click_score(&r));
    assert!(presets::PRESETS.iter().filter(|p| p.start_here).count() >= 19);
    for p in presets::PRESETS {
        let mut v = vals();
        preset_values(PARAMS, p, &mut v).unwrap();
        let (a, b) = run(&v, &l, &r, 512, sr);
        assert!(all_finite(&a) && all_finite(&b), "{}", p.name);
        let pk = peak(&a).max(peak(&b));
        assert!(pk < 4.0, "{} peak {pk}", p.name);
        let c = click_score(&a).max(click_score(&b));
        assert!(c < dry_click * 3.0 + 0.05, "{} click {c} vs dry {dry_click}", p.name);
    }
}

#[test]
fn every_row_at_its_extremes_is_finite_and_bounded() {
    let sr = SR;
    let (l, r) = music(sr, 6000);
    for (i, x) in extremes(PARAMS) {
        let mut v = vals();
        v[i] = x;
        for b in 0..BANDS {
            if (0..NF).any(|f| row(b, f) == i) && i != row(b, F_ON) {
                v[row(b, F_ON)] = 1.0;
            }
        }
        let (a, b) = run(&v, &l, &r, 256, sr);
        assert!(all_finite(&a) && all_finite(&b), "row {} = {x}", PARAMS[i].id);
        assert!(peak(&a).max(peak(&b)) <= 3.982, "row {} = {x}", PARAMS[i].id);
    }
}

#[test]
fn fuzzed_settings_never_nan_or_inf() {
    let sr = SR;
    let mut g = Lcg(0xCA4E);
    let mut c = carve(sr, &vals());
    let n = 256;
    let srcs: Vec<V> = vec![noise(1, n, 0.5), vec![0.5; n], vec![0.0; n], sine(1000.0, sr, n, 1.0)];
    let mut v = vals();
    for k in 0..2400 {
        random_values(PARAMS, &mut g, &mut v);
        if k % 3 == 0 {
            v[idx::MODE] = (k % 4) as f32; // keep Legacy rarer
        }
        c.set_values(&v);
        let x = &srcs[k % srcs.len()];
        let (mut a, mut b) = (x.clone(), x.clone());
        let key = noise(k as u64, n, 0.7);
        c.process_keyed(&mut a, &mut b, &key, &ctx(sr, k as f64 * 0.1));
        assert!(all_finite(&a) && all_finite(&b), "set {k}");
        assert!(peak(&a).max(peak(&b)) <= 63.1, "set {k}");
    }
}

// ------------------------------------------------------------------ clicks

fn switch_click(base: &V, change: &[(usize, f32)], sr: f32) -> (f32, f32) {
    let n = (sr * 0.6) as usize;
    let (l, r) = tones(sr, n);
    let mut c = carve(sr, base);
    let half = n / 2;
    let (mut a, mut b) = (l.clone(), r.clone());
    let mut at = 0;
    while at < n {
        let end = (at + 128).min(n);
        if at == half - half % 128 {
            for &(i, x) in change {
                c.set_plugin_param(i as u32, to_normalized(&PARAMS[i], x));
            }
        }
        c.process(&mut a[at..end], &mut b[at..end], &ctx(sr, 0.0));
        at = end;
    }
    let (ref_a, _) = run(base, &l, &r, 128, sr);
    let tail = (sr * 0.05) as usize;
    (click_score(&a[tail..]), click_score(&ref_a[tail..]))
}

#[test]
fn mode_and_structure_switches_do_not_click() {
    let sr = SR;
    let mut base = vals();
    band_set(&mut base, 1, Shape::Bell, 800.0, 4.0, 1.0, 12.0);
    let cases: Vec<(&str, Vec<(usize, f32)>)> = vec![
        ("to split", vec![(idx::MODE, MODE_SPLIT as f32)]),
        ("to legacy", vec![(idx::MODE, MODE_LEGACY as f32)]),
        ("to match", vec![(idx::MODE, MODE_MATCH as f32)]),
        ("to natural", vec![(idx::PHASE, PHASE_NATURAL as f32)]),
        ("to linear", vec![(idx::PHASE, PHASE_LINEAR as f32)]),
        ("character", vec![(idx::CHARACTER, 2.0)]),
        ("quality", vec![(idx::QUALITY, 0.0)]),
        ("spectral band", vec![(row(1, F_MOVE), MOVE_SPECTRAL as f32)]),
        ("shape", vec![(row(1, F_SHAPE), Shape::HighShelf.index() as f32)]),
        ("slope", vec![(row(1, F_SHAPE), Shape::LowCut.index() as f32), (row(1, F_SLOPE), 48.0)]),
        ("band off", vec![(row(1, F_ON), 0.0)]),
        ("place", vec![(row(1, F_PLACE), 4.0)]),
        ("solo", vec![(idx::SOLO, 2.0)]),
        ("split type", vec![(idx::MODE, MODE_SPLIT as f32), (idx::SPLIT_TYPE, SPLIT_TRANSIENT as f32)]),
        ("gain jump", vec![(row(1, F_GAIN), -18.0), (row(1, F_FREQ), 5000.0)]),
    ];
    for (name, ch) in cases {
        let (sw, plain) = switch_click(&base, &ch, sr);
        assert!(sw <= plain * 2.0 + 0.004, "{name}: {sw} vs {plain}");
    }
}

// ------------------------------------------------------------------ determinism, blocks, rates

fn rich() -> V {
    let mut v = vals();
    band_set(&mut v, 0, Shape::LowCut, 40.0, 0.0, 0.707, 30.0);
    band_set(&mut v, 1, Shape::Bell, 300.0, -3.0, 1.4, 12.0);
    band_set(&mut v, 2, Shape::Bell, 900.0, 2.0, 1.0, 12.0);
    v[row(2, F_MOVE)] = MOVE_DYNAMIC as f32;
    v[row(2, F_THR)] = -30.0;
    band_set(&mut v, 3, Shape::Bell, 3000.0, 0.0, 1.0, 12.0);
    v[row(3, F_MOVE)] = MOVE_SPECTRAL as f32;
    v[row(3, F_THR)] = -80.0;
    band_set(&mut v, 4, Shape::HighShelf, 9000.0, 2.0, 0.707, 18.0);
    v[row(4, F_PLACE)] = 4.0;
    band_set(&mut v, 5, Shape::FlatTilt, 1000.0, -3.0, 0.707, 12.0);
    v
}

#[test]
fn same_input_same_output_and_block_size_independent() {
    let sr = SR;
    let (l, r) = music(sr, 30_000);
    for (name, mut v) in [("rich", rich()), ("split", rich()), ("linear", rich()), ("natural", rich())] {
        match name {
            "split" => {
                v[idx::MODE] = MODE_SPLIT as f32;
                v[idx::BANDS_ON] = 1.0;
                v[idx::SPLIT_TYPE] = SPLIT_TRANSIENT as f32;
            }
            "linear" => v[idx::PHASE] = PHASE_LINEAR as f32,
            "natural" => v[idx::PHASE] = PHASE_NATURAL as f32,
            _ => {}
        }
        let (a0, b0) = run(&v, &l, &r, 128, sr);
        let (a1, b1) = run(&v, &l, &r, 128, sr);
        assert!(a0 == a1 && b0 == b1, "{name}: not deterministic");
        for bs in BLOCKS {
            let (a, b) = run(&v, &l, &r, bs, sr);
            assert!(a == a0 && b == b0, "{name} at block {bs}: diff {}", max_diff(&a, &a0).max(max_diff(&b, &b0)));
        }
    }
    // character runs through the saturator's own 16-sample blocks: within a hair
    let mut v = rich();
    v[idx::CHARACTER] = 1.0;
    let (a0, _) = run(&v, &l, &r, 128, sr);
    for bs in BLOCKS {
        let (a, _) = run(&v, &l, &r, bs, sr);
        assert!(max_diff(&a, &a0) < 1e-4, "character at {bs}: {}", max_diff(&a, &a0));
    }
}

#[test]
fn every_rate_runs_and_defaults_are_a_wire() {
    for sr in RATES {
        let (l, r) = music(sr, (sr * 0.3) as usize);
        let (a, b) = run(&vals(), &l, &r, 512, sr);
        assert!(a == l && b == r, "defaults at {sr} are not a wire");
        let (a, b) = run(&rich(), &l, &r, 512, sr);
        assert!(all_finite(&a) && all_finite(&b) && peak(&a) < 4.0, "rich at {sr}");
        let mut v = vals();
        band_set(&mut v, 0, Shape::Bell, 2000.0, 6.0, 1.0, 12.0);
        let mut c = carve(sr, &v);
        let g = gain_at(&mut c, 2000.0, sr);
        assert!((g - 6.0).abs() < 0.1, "bell at {sr}: {g}");
    }
}

// ------------------------------------------------------------------ Legacy

fn eq_fixtures() -> Vec<(String, ParamBlock)> {
    let mut out = Vec::new();
    let kind = crate::model::FxKind::Eq;
    for p in crate::catalog::presets(kind) {
        let mut fx = crate::catalog::new_fx(1, kind, 120.0);
        fx.params = p.params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        fx.bands = p.bands.clone();
        out.push((format!("preset {}", p.name), crate::catalog::param_block(&fx)));
    }
    let mut pb = ParamBlock::default();
    pb.values[0] = -1.5;
    let shapes = [
        (0u8, 40.0, 0.0, 0.8, 3u8),
        (1, 120.0, 3.0, 0.7, 1),
        (2, 400.0, -4.0, 2.0, 1),
        (3, 8000.0, 2.5, 0.7, 1),
        (4, 15_000.0, 0.0, 0.7, 2),
        (5, 1000.0, 0.0, 6.0, 1),
        (6, 2500.0, 0.0, 1.5, 1),
        (7, 1500.0, 3.0, 0.5, 1),
    ];
    for (i, &(kind, f, g, q, st)) in shapes.iter().enumerate() {
        pb.bands[i] = BandParams { on: true, kind, f, g, q, stages: st, place: (i % 5) as u8, dynamic: false, range: 0.0, thr: 0.0 };
    }
    out.push(("all shapes".into(), pb));
    let mut dynb = pb;
    dynb.bands[1].dynamic = true;
    dynb.bands[1].range = -6.0;
    dynb.bands[1].thr = -30.0;
    dynb.bands[2].dynamic = true;
    dynb.bands[2].range = 4.0;
    dynb.bands[2].thr = -20.0;
    out.push(("dynamic".into(), dynb));
    out
}

#[test]
fn legacy_is_bit_identical_to_the_old_eq() {
    for sr in [44_100.0f32, 96_000.0] {
        let n = (sr * 0.5) as usize;
        let (l, r) = music(sr, n);
        let key = beat_loop(sr, n);
        let mut v = vals();
        v[idx::MODE] = MODE_LEGACY as f32;
        for (name, pb) in eq_fixtures() {
            for bs in [64usize, 256, 1024] {
                for keyed in [false, true] {
                    let mut old = crate::dsp::Eq::default();
                    old.prepare(sr, 1024);
                    old.set_params(&pb);
                    let mut c = Carve::new();
                    c.set_values(&v);
                    c.prepare(sr, 1024);
                    c.set_params(&pb);
                    let (mut al, mut ar) = (l.clone(), r.clone());
                    let (mut bl, mut br) = (l.clone(), r.clone());
                    let mut at = 0;
                    while at < n {
                        let e = (at + bs).min(n);
                        let cx = ctx(sr, 0.0);
                        if keyed {
                            old.process_keyed(&mut al[at..e], &mut ar[at..e], &key[at..e], &cx);
                            c.process_keyed(&mut bl[at..e], &mut br[at..e], &key[at..e], &cx);
                        } else {
                            old.process(&mut al[at..e], &mut ar[at..e], &cx);
                            c.process(&mut bl[at..e], &mut br[at..e], &cx);
                        }
                        at = e;
                    }
                    let same = al.iter().zip(&bl).all(|(x, y)| x.to_bits() == y.to_bits())
                        && ar.iter().zip(&br).all(|(x, y)| x.to_bits() == y.to_bits());
                    assert!(same, "{name} at {sr} block {bs} keyed {keyed}: {}", max_diff(&al, &bl));
                    assert_eq!(c.latency_samples(), 0);
                    assert_eq!(c.tail_samples(), old.tail_samples(), "{name}");
                }
            }
        }
    }
}

#[test]
fn legacy_moves_to_eq_without_a_change() {
    for sr in [44_100.0f32, 96_000.0] {
        let n = (sr * 0.4) as usize;
        let (l, r) = music(sr, n);
        for (name, pb) in eq_fixtures() {
            if pb.bands.iter().any(|b| b.on && b.dynamic) {
                continue; // dynamic bands move to Carve's detector (documented)
            }
            let mut old = crate::dsp::Eq::default();
            old.prepare(sr, 512);
            old.set_params(&pb);
            let (al, ar) = render_fx(&mut old, &l, &r, 512, sr);
            let mut v = vec![0.0; SLOTS];
            legacy_to_values(&pb, &mut v);
            let (bl, br) = run(&v, &l, &r, 512, sr);
            let d = max_diff(&al, &bl).max(max_diff(&ar, &br));
            assert!(db(d) < -100.0, "{name} at {sr}: {} dB", db(d));
        }
    }
}

// ------------------------------------------------------------------ shapes and phase modes

#[test]
fn shapes_measure_as_designed_and_natural_keeps_its_shape_near_nyquist() {
    let sr = 48_000.0;
    for (shape, slope) in
        [(Shape::Bell, 12.0), (Shape::LowShelf, 24.0), (Shape::HighCut, 36.0), (Shape::Notch, 12.0), (Shape::FlatTilt, 12.0)]
    {
        let mut v = vals();
        band_set(&mut v, 0, shape, 1000.0, 5.0, 1.0, slope);
        let mut c = carve(sr, &v);
        let want = EqBand::new(&BandSpec::new(shape, 1000.0, 5.0, 1.0, slope), sr);
        for f in [200.0, 700.0, 1500.0, 4000.0] {
            let w = want.response_db(f);
            if w < -40.0 {
                continue;
            }
            let g = gain_at(&mut c, f, sr);
            assert!((g - w).abs() < 0.1, "{shape:?} at {f}: {g} vs {w}");
            c.reset();
        }
    }
    let spec = BandSpec::new(Shape::Bell, 16_000.0, 8.0, 1.0, 12.0);
    let d = Design::new(&spec, sr);
    let nat = natural::NatCoefs::new(&d, sr, true);
    let zdf = Coefs::new(&d, sr);
    let mut worst_nat = 0.0f32;
    let mut worst_zdf = 0.0f32;
    for f in [8000.0, 12_000.0, 14_000.0, 16_000.0, 18_000.0, 20_000.0] {
        let a = d.analog_db(f);
        worst_nat = worst_nat.max((nat.response_db(f, sr) - a).abs());
        worst_zdf = worst_zdf.max((zdf.digital_db(&d, f, sr) - a).abs());
    }
    assert!(worst_nat < 0.3, "natural off by {worst_nat}");
    assert!(worst_zdf > worst_nat, "zero latency {worst_zdf} should cramp more than natural {worst_nat}");
    let mut v = vals();
    band_set(&mut v, 0, Shape::Bell, 16_000.0, 8.0, 1.0, 12.0);
    v[idx::PHASE] = PHASE_NATURAL as f32;
    let mut c = carve(sr, &v);
    let g = gain_at(&mut c, 12_000.0, sr);
    assert!((g - nat.response_db(12_000.0, sr)).abs() < 0.1, "natural in the plugin {g}");
}

fn with_kernel(c: &mut Carve) {
    let req = c.linear_request().expect("a linear request");
    let k = linear::design(&req);
    let back = c.swap_data(k);
    assert!(back.is_none());
    assert!(c.linear_request().is_none(), "the kernel held is for this curve");
}

#[test]
fn linear_phase_is_symmetric_and_its_latency_is_exact() {
    let sr = 48_000.0;
    for res in 0..3 {
        let mut v = vals();
        band_set(&mut v, 0, Shape::Bell, 1000.0, 6.0, 2.0, 12.0);
        band_set(&mut v, 1, Shape::LowCut, 60.0, 0.0, 0.707, 48.0);
        v[idx::PHASE] = PHASE_LINEAR as f32;
        v[idx::LIN_RES] = res as f32;
        let mut c = carve(sr, &v);
        with_kernel(&mut c);
        let lat = c.latency_samples();
        assert_eq!(lat, linear::latency_for(res));
        let taps = linear::taps_for(res);
        let n = 8000 + lat + taps;
        let mut x = vec![0.0f32; n];
        x[4000] = 1.0;
        let (y, _) = render_fx(&mut c, &x, &x, 333, sr);
        let peak_at = (0..n).max_by(|&a, &b| y[a].abs().partial_cmp(&y[b].abs()).unwrap()).unwrap();
        assert_eq!(peak_at, 4000 + lat, "res {res}");
        let c0 = 4000 + lat;
        let mut asym = 0.0f32;
        for k in 1..taps / 2 - 1 {
            asym = asym.max((y[c0 + k] - y[c0 - k]).abs());
        }
        assert!(asym < 1e-4, "res {res}: asymmetry {asym}");
    }
}

#[test]
fn a_flat_curve_is_a_delayed_wire_in_every_mode() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 40_000);
    for phase in 0..3 {
        let mut v = vals();
        v[idx::PHASE] = phase as f32;
        let mut c = carve(sr, &v);
        if phase == PHASE_LINEAR {
            with_kernel(&mut c);
        }
        let lat = c.latency_samples();
        let (a, b) = render_fx(&mut c, &l, &r, 512, sr);
        let start = lat + 2000;
        let d = max_diff(&a[start..], &l[start - lat..l.len() - lat]).max(max_diff(&b[start..], &r[start - lat..r.len() - lat]));
        assert!(db(d) < -120.0, "phase {phase}: {} dB", db(d));
    }
}

// ------------------------------------------------------------------ dynamics

#[test]
fn dynamic_band_settles_on_the_expected_cut() {
    let sr = 48_000.0;
    let mut v = vals();
    band_set(&mut v, 0, Shape::Bell, 1000.0, 0.0, 1.0, 12.0);
    v[row(0, F_MOVE)] = MOVE_DYNAMIC as f32;
    v[row(0, F_THR)] = -20.0;
    v[row(0, F_RANGE)] = -6.0;
    v[row(0, F_RATIO)] = 100.0;
    v[row(0, F_KNEE)] = 0.0;
    let n = 96_000;
    let x: V = (0..n)
        .map(|i| {
            let a = if i < n / 2 { 10f32.powf(-30.0 / 20.0) } else { 10f32.powf(-10.0 / 20.0) };
            a * (std::f32::consts::TAU * 1000.0 * i as f32 / sr).sin()
        })
        .collect();
    let (y, _) = run(&v, &x, &x, 256, sr);
    let quiet = db(rms(&y[n / 4..n / 2]) / rms(&x[n / 4..n / 2]));
    let loud = db(rms(&y[n - 9600..]) / rms(&x[n - 9600..]));
    assert!(quiet.abs() < 0.1, "below threshold it stays put: {quiet}");
    assert!((loud + 6.0).abs() < 0.3, "above it cuts the range: {loud}");
    let early = db(rms(&y[n / 2 + 960..n / 2 + 1440]) / rms(&x[n / 2 + 960..n / 2 + 1440]));
    assert!(early < -4.0, "attack {early}");
}

#[test]
fn keyed_band_moves_only_on_the_keys_hits_and_beat_lands_every_beat() {
    let sr = 48_000.0;
    let n = 96_000;
    let bass = sine(60.0, sr, n, 0.3);
    let mut key = vec![0.0f32; n];
    for hit in (0..n).step_by(24_000) {
        for j in 0..2400.min(n - hit) {
            key[hit + j] = 0.8 * (std::f32::consts::TAU * 55.0 * j as f32 / sr).sin() * (-(j as f32) / 600.0).exp();
        }
    }
    let mut v = vals();
    band_set(&mut v, 0, Shape::Bell, 60.0, 0.0, 1.0, 12.0);
    v[row(0, F_MOVE)] = MOVE_DYNAMIC as f32;
    v[row(0, F_SOURCE)] = SRC_KEY as f32;
    v[row(0, F_THR)] = -30.0;
    v[row(0, F_RANGE)] = -8.0;
    v[row(0, F_RATIO)] = 100.0;
    v[row(0, F_ATT)] = 1.0;
    v[row(0, F_REL)] = 40.0;
    let mut c = carve(sr, &v);
    let (mut a, mut b) = (bass.clone(), bass.clone());
    for at in (0..n).step_by(512) {
        let e = (at + 512).min(n);
        c.process_keyed(&mut a[at..e], &mut b[at..e], &key[at..e], &ctx(sr, 0.0));
    }
    let hit = db(rms(&a[24_000 + 300..24_000 + 1500]) / rms(&bass[24_000 + 300..24_000 + 1500]));
    let between = db(rms(&a[24_000 + 14_000..24_000 + 20_000]) / rms(&bass[24_000 + 14_000..24_000 + 20_000]));
    assert!(hit < -5.0, "dips on the key's hit: {hit}");
    assert!(between.abs() < 0.3, "leaves it alone between hits: {between}");
    // Beat: the same dip on the same samples every beat (120 BPM at 48 kHz: 24,000 samples)
    let mut v = vals();
    band_set(&mut v, 0, Shape::Bell, 192.0, 0.0, 1.0, 12.0);
    v[row(0, F_MOVE)] = MOVE_DYNAMIC as f32;
    v[row(0, F_SOURCE)] = SRC_BEAT as f32;
    v[row(0, F_RANGE)] = -9.0;
    v[row(0, F_ATT)] = 3.0;
    v[row(0, F_REL)] = 100.0;
    let mut c = carve(sr, &v);
    let x = sine(192.0, sr, n, 0.3);
    let (mut a, mut b) = (x.clone(), x.clone());
    for at in (0..n).step_by(500) {
        let e = (at + 500).min(n);
        let cx = ProcessCtx { sample_rate: sr, bpm: 120.0, beat: at as f64 / 24_000.0, playing: true };
        c.process(&mut a[at..e], &mut b[at..e], &cx);
    }
    let d = max_diff(&a[48_000..72_000], &a[72_000..96_000]);
    assert!(d < 1e-3, "beat-to-beat difference {d}");
    let dip = db(rms(&a[48_000 + 200..48_000 + 1400]) / rms(&x[48_000 + 200..48_000 + 1400]));
    assert!(dip < -5.0, "the beat dip {dip}");
}

#[test]
fn parallel_dynamic_bands_sum_their_changes() {
    let sr = 48_000.0;
    let mut v = vals();
    band_set(&mut v, 0, Shape::Bell, 500.0, 0.0, 1.0, 12.0);
    band_set(&mut v, 1, Shape::Bell, 2000.0, 0.0, 1.0, 12.0);
    for b in 0..2 {
        v[row(b, F_MOVE)] = MOVE_DYNAMIC as f32;
        v[row(b, F_THR)] = -60.0;
        v[row(b, F_RANGE)] = -6.0;
        v[row(b, F_RATIO)] = 100.0;
    }
    v[idx::PARALLEL] = 1.0;
    let (l, r) = music(sr, 30_000);
    let (a, _) = run(&v, &l, &r, 256, sr);
    assert!(all_finite(&a) && rms(&a) < rms(&l));
}

// ------------------------------------------------------------------ spectral

fn spectrum_db(x: &[f32], sr: f32) -> (Vec<f32>, f32) {
    use realfft::RealFftPlanner;
    let n = 16_384;
    let mut acc = vec![0.0f64; n / 2 + 1];
    let mut planner = RealFftPlanner::<f32>::new();
    let f = planner.plan_fft_forward(n);
    let mut frames = 0;
    let mut start = 0;
    while start + n <= x.len() {
        let mut buf: Vec<f32> = (0..n).map(|i| x[start + i] * crate::dsp::shared::spectrum::blackman_harris(i, n)).collect();
        let mut out = f.make_output_vec();
        f.process(&mut buf, &mut out).unwrap();
        for (a, c) in acc.iter_mut().zip(&out) {
            *a += c.norm_sqr() as f64;
        }
        frames += 1;
        start += n / 2;
    }
    (acc.iter().map(|p| (10.0 * (p / frames as f64).max(1e-30).log10()) as f32).collect(), sr / n as f32)
}

fn band_power(s: &[f32], bin: f32, lo: f32, hi: f32, skip: Option<(f32, f32)>) -> f32 {
    let mut p = 0.0f64;
    for (k, v) in s.iter().enumerate() {
        let f = k as f32 * bin;
        if f < lo || f > hi {
            continue;
        }
        if let Some((a, b)) = skip {
            if f >= a && f <= b {
                continue;
            }
        }
        p += 10f64.powf(*v as f64 / 10.0);
    }
    (10.0 * p.log10()) as f32
}

#[test]
fn spectral_band_tames_a_resonance_and_leaves_the_rest() {
    let sr = 48_000.0;
    let n = 96_000;
    let pink = crate::dsp::saturator::pink_noise(n, -30.0, 3);
    let tone = sine(2500.0, sr, n, 0.1);
    let x: V = pink.iter().zip(&tone).map(|(a, b)| a + b).collect();
    let mut v = vals();
    band_set(&mut v, 0, Shape::Bell, 2500.0, 0.0, 1.0, 12.0);
    v[row(0, F_MOVE)] = MOVE_SPECTRAL as f32;
    v[row(0, F_RANGE)] = -18.0;
    v[row(0, F_RATIO)] = 100.0;
    v[row(0, F_KNEE)] = 6.0;
    v[row(0, F_THR)] = -80.0;
    v[row(0, F_DENSITY)] = 0.0;
    assert_eq!(carve(sr, &v).latency_samples(), 4096, "Quality: 4,096 points");
    v[idx::QUALITY] = 0.0;
    let mut c = carve(sr, &v);
    let lat = c.latency_samples();
    assert_eq!(lat, 2048, "Eco: 2,048 points");
    let (y, _) = render_fx(&mut c, &x, &x, 512, sr);
    let (sx, bin) = spectrum_db(&x[8000..n - lat], sr);
    let (sy, _) = spectrum_db(&y[8000 + lat..], sr);
    let tone_x = band_power(&sx, bin, 2470.0, 2530.0, None);
    let tone_y = band_power(&sy, bin, 2470.0, 2530.0, None);
    assert!(tone_x - tone_y >= 8.0, "the resonance drops {} dB", tone_x - tone_y);
    let nz_x = band_power(&sx, bin, 2000.0, 3100.0, Some((2400.0, 2600.0)));
    let nz_y = band_power(&sy, bin, 2000.0, 3100.0, Some((2400.0, 2600.0)));
    assert!((nz_x - nz_y).abs() < 1.0, "the noise around it moves {} dB", nz_x - nz_y);
    let low = sine(200.0, sr, 48_000, 0.5);
    let mut c = carve(sr, &v);
    let (y, _) = render_fx(&mut c, &low, &low, 512, sr);
    let d = max_diff(&y[4000 + lat..], &low[4000..48_000 - lat]);
    assert!(db(d) < -100.0, "outside the band: {} dB", db(d));
}

// ------------------------------------------------------------------ Match, Sketch, resonance

#[test]
fn match_brings_pink_noise_to_a_tilted_reference() {
    let sr = 48_000.0;
    let n = 480_000;
    let pink = crate::dsp::saturator::pink_noise(n, -20.0, 11);
    let mut tilt = EqBand::new(&BandSpec::new(Shape::FlatTilt, 1000.0, 8.0, 0.707, 12.0), sr);
    let mut shelf = EqBand::new(&BandSpec::new(Shape::LowShelf, 150.0, 3.0, 0.707, 12.0), sr);
    let reference: V = pink.iter().map(|x| shelf.tick(0, tilt.tick(0, *x))).collect();
    let mut v = vals();
    v[idx::MODE] = MODE_MATCH as f32;
    v[idx::MATCH_LEARN] = 1.0;
    v[idx::MATCH_BANDS] = 12.0;
    v[row(0, F_ON)] = 0.0;
    let mut c = carve(sr, &v);
    let (mut a, mut b) = (pink.clone(), pink.clone());
    for at in (0..n).step_by(1024) {
        let e = (at + 1024).min(n);
        c.process_keyed(&mut a[at..e], &mut b[at..e], &reference[at..e], &ctx(sr, 0.0));
    }
    let bands = c.match_bands().expect("learned");
    assert!(!bands.is_empty() && bands.len() <= 12);
    let mut w = vals();
    w[row(0, F_ON)] = 0.0;
    fit::write_bands(&mut w, &bands);
    let (y, _) = run(&w, &pink, &pink, 1024, sr);
    let (sy, bin) = spectrum_db(&y, sr);
    let (sr_, _) = spectrum_db(&reference, sr);
    let gy = fit::to_grid(&sy.iter().map(|d| 10f64.powf(*d as f64 / 10.0)).collect::<Vec<_>>(), bin as f64, 1.0 / 6.0);
    let gr = fit::to_grid(&sr_.iter().map(|d| 10f64.powf(*d as f64 / 10.0)).collect::<Vec<_>>(), bin as f64, 1.0 / 6.0);
    let t = fit::match_target(&gy, &gr, 1.0);
    let mut worst = 0.0f32;
    for i in 0..GRID {
        let f = fit::grid_hz(i);
        if (40.0..=16_000.0).contains(&f) {
            worst = worst.max(t[i].abs());
        }
    }
    assert!(worst <= 0.5, "long-term difference up to {worst} dB with {} bands", bands.len());
}

#[test]
fn sketch_fits_a_drawn_curve_and_the_finder_finds_the_ring() {
    let stroke = [(60.0, 3.0), (200.0, 0.0), (1000.0, -4.0), (3000.0, 0.0), (10_000.0, 2.0), (16_000.0, 2.0)];
    let (target, lo, hi) = fit::sketch_target(&stroke);
    let bands = fit::fit(&target, 8, lo, hi);
    let curve = fit::curve_of(&bands);
    let worst = (lo..=hi).map(|i| (curve[i] - target[i]).abs()).fold(0.0f32, f32::max);
    assert!(worst < 1.0, "sketch fit off by {worst} dB with {} bands", bands.len());
    let mut v = vals();
    let placed = fit::write_bands(&mut v, &bands);
    assert_eq!(placed, bands.len());
    let sr = 48_000.0;
    let n = 96_000;
    let pink = crate::dsp::saturator::pink_noise(n, -20.0, 5);
    let mut ring = EqBand::new(&BandSpec::new(Shape::Bell, 1700.0, 12.0, 10.0, 12.0), sr);
    let x: V = pink.iter().map(|s| ring.tick(0, *s)).collect();
    let (s, bin) = spectrum_db(&x, sr);
    let p: Vec<f64> = s.iter().map(|d| 10f64.powf(*d as f64 / 10.0)).collect();
    let r: FitBand = fit::find_resonance(&p, bin as f64).expect("a ring");
    assert!((r.freq / 1700.0).log2().abs() < 1.0 / 12.0, "found {}", r.freq);
    assert!(r.gain < -3.0 && r.q >= 2.0);
}

// ------------------------------------------------------------------ Split

#[test]
fn split_parts_sum_to_the_input() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 30_000);
    for kind in 0..SPLITS.len() {
        for pre in [0.0, 1.0] {
            let mut v = vals();
            v[idx::MODE] = MODE_SPLIT as f32;
            v[idx::SPLIT_TYPE] = kind as f32;
            v[idx::LISTEN] = 2.0;
            v[idx::BANDS_ON] = pre;
            let mut c = carve(sr, &v);
            let lat = c.latency_samples();
            let (a, b) = render_fx(&mut c, &l, &r, 256, sr);
            let d = max_diff(&a[lat..], &l[..l.len() - lat]).max(max_diff(&b[lat..], &r[..r.len() - lat]));
            assert!(db(d) < -120.0, "split {} pre {pre}: {} dB", SPLITS[kind], db(d));
        }
    }
    let mono = music(sr, 20_000).0;
    let mut v = vals();
    v[idx::MODE] = MODE_SPLIT as f32;
    v[idx::SPLIT_TYPE] = SPLIT_MS as f32;
    v[idx::LISTEN] = 1.0;
    let (a, _) = run(&v, &mono, &mono, 256, sr);
    assert!(peak(&a) < 1e-6, "side of mono {}", peak(&a));
    let mut c = carve(sr, &v);
    let (mut a, mut b) = (mono.clone(), mono.clone());
    c.process(&mut a[..256], &mut b[..256], &ctx(sr, 0.0));
    let (pb, _) = c.part_b(256);
    assert!(peak(pb) < 1e-6);
    let mut v = vals();
    v[idx::MODE] = MODE_SPLIT as f32;
    v[idx::SPLIT_FREQ] = 200.0;
    let mut c = carve(sr, &v);
    let lo = gain_at(&mut c, 50.0, sr);
    c.reset();
    let hi = gain_at(&mut c, 3000.0, sr);
    assert!(lo.abs() < 0.5 && hi < -30.0, "A: lows {lo} highs {hi}");
}

// ------------------------------------------------------------------ values

#[test]
fn values_arrive_by_swap_and_by_row_and_auto_gain_levels() {
    let sr = 48_000.0;
    let mut c = carve(sr, &vals());
    let mut v = vals();
    band_set(&mut v, 0, Shape::Bell, 1000.0, 9.0, 1.0, 12.0);
    let mut b = Box::new([0.0f32; SLOTS]);
    b.copy_from_slice(&v);
    let back = c.swap_data(b);
    assert!(back.is_some());
    assert_eq!(c.values()[idx::B1_GAIN], 9.0);
    c.set_plugin_param(idx::B1_GAIN as u32, to_normalized(&PARAMS[idx::B1_GAIN], -3.0));
    assert!((c.values()[idx::B1_GAIN] + 3.0).abs() < 1e-3);
    let other: FxData = Box::new(7u32);
    assert!(c.swap_data(other).unwrap().downcast::<u32>().is_ok());
    let mut v = vals();
    band_set(&mut v, 0, Shape::Bell, 1000.0, 9.0, 0.7, 12.0);
    v[idx::AUTO_GAIN] = 1.0;
    let n = (sr * 12.0) as usize;
    let x = crate::dsp::saturator::pink_noise(n, -20.0, 9);
    let (y, _) = run(&v, &x, &x, 1024, sr);
    let off = db(rms(&y[n - 48_000..]) / rms(&x[n - 48_000..]));
    v[idx::AUTO_GAIN] = 0.0;
    let (y0, _) = run(&v, &x, &x, 1024, sr);
    let raw = db(rms(&y0[n - 48_000..]) / rms(&x[n - 48_000..]));
    assert!(raw > 2.0 && off.abs() < 1.0, "auto gain {off} vs raw {raw}");
}

#[test]
fn eco_and_depth_and_follow() {
    let sr = 48_000.0;
    let mut v = vals();
    band_set(&mut v, 0, Shape::Bell, 1000.0, 6.0, 1.0, 12.0);
    v[idx::DEPTH] = 50.0;
    let mut c = carve(sr, &v);
    assert!((gain_at(&mut c, 1000.0, sr) - 3.0).abs() < 0.1);
    v[idx::DEPTH] = -100.0;
    let mut c = carve(sr, &v);
    assert!((gain_at(&mut c, 1000.0, sr) + 6.0).abs() < 0.1);
    v[idx::DEPTH] = 100.0;
    v[row(0, F_FOLLOW)] = 1.0;
    let mut c = carve(sr, &v);
    c.set_root_ratio(2.0);
    c.reset();
    assert!((gain_at(&mut c, 2000.0, sr) - 6.0).abs() < 0.1, "follow moves the band with the root");
    v[idx::QUALITY] = 0.0;
    let (l, r) = music(sr, 20_000);
    let (a, _) = run(&v, &l, &r, 100, sr);
    assert!(all_finite(&a));
}
