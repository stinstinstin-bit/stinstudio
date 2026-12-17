//! Forge's tests: the suite's quality bar (table, presets, extremes, fuzz, switches, determinism,
//! block size, rates; allocation-free in `tests/suite_forge_rt.rs`) and the design's named
//! checks (section 10), plus the Classic voices' bit-identical compat.

use super::params::db;
use super::params::*;
use super::presets::PRESETS;
use super::*;
use crate::catalog;
use crate::dsp::shared::bands::{Bq, Ft};
use crate::dsp::suite::kit::{check_table, preset_values};
use crate::dsp::suite::testkit::db as to_db;
use crate::dsp::suite::testkit::*;
use crate::processor::{ParamBlock, ProcessCtx, Processor};

type V = Box<[f32; N]>;

fn vals() -> V {
    defaults()
}

fn forge(sr: f32, v: &V) -> Forge {
    let mut f = Forge::new();
    f.set_values(&v[..]);
    f.prepare(sr, 2048);
    f
}

fn run(v: &V, l: &[f32], r: &[f32], bs: usize, sr: f32) -> (Vec<f32>, Vec<f32>) {
    let mut f = forge(sr, v);
    render_fx(&mut f, l, r, bs, sr)
}

/// A clean pass in `mode`: nothing driven, squashed or coloured, Match off.
fn clean(mode: usize) -> V {
    let mut v = vals();
    v[MODE] = mode as f32;
    v[FIN_MATCH] = 0.0;
    v[BASS_DRIVE] = 0.0;
    v[BASS_SQUASH] = 0.0;
    v[B_DRV + 2] = 0.0;
    v[D_DRIVE] = 0.0;
    v[S_AMOUNT] = 0.0;
    v[T_CONSOLE] = 0.0;
    v[T_COMP] = 0.0;
    v[T_BUMP] = 0.0;
    v[T_FLUTTER] = 0.0;
    v[W_WANDER] = 0.0;
    v
}

/// The mode (and Classic voice row) a row is heard in.
fn mode_for_row(i: usize) -> (usize, Option<usize>) {
    match i {
        _ if (B_XOVER..D_SHAPE).contains(&i) => (MODE_BASS, None),
        _ if (D_SHAPE..S_DEPTH).contains(&i) => (MODE_DRIVE, None),
        _ if (S_DEPTH..W_MAG).contains(&i) => (MODE_SQUASH, None),
        _ if (W_MAG..T_INPUT).contains(&i) => (MODE_WEAR, None),
        _ if (T_INPUT..M_LFO0).contains(&i) => (MODE_TAPE, None),
        _ if (C_SAT..C_MB).contains(&i) => (MODE_DRIVE, Some(D_VOICE)),
        _ if (C_MB..C_PAT).contains(&i) => (MODE_SQUASH, Some(S_VOICE)),
        _ if i >= C_PAT => (MODE_WEAR, Some(W_VOICE)),
        _ => (MODE_BASS, None),
    }
}

fn music(sr: f32, n: usize) -> (Vec<f32>, Vec<f32>) {
    let b = beat_loop(sr, n);
    let s = sine(55.0, sr, n, 0.3);
    let t = sine(440.0, sr, n, 0.15);
    let l: Vec<f32> = (0..n).map(|i| b[i] * 0.5 + s[i] + t[i]).collect();
    let r: Vec<f32> = (0..n).map(|i| b[i] * 0.5 + s[i] - t[i] * 0.5).collect();
    (l, r)
}

/// Magnitude (dB) of the DFT of `h` at `f`.
fn dft_db(h: &[f32], f: f32, sr: f32) -> f32 {
    let w = std::f64::consts::TAU * f as f64 / sr as f64;
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (n, x) in h.iter().enumerate() {
        re += *x as f64 * (w * n as f64).cos();
        im -= *x as f64 * (w * n as f64).sin();
    }
    (10.0 * (re * re + im * im).max(1e-30).log10()) as f32
}

fn rms_db(x: &[f32]) -> f32 {
    to_db(rms(x))
}

// ------------------------------------------------------------------ table and presets

#[test]
fn table_is_valid_and_faces_are_in_place() {
    let t = table();
    check_table(t).unwrap();
    assert_eq!(t.len(), N);
    // rows 0..8 are the default mode's main face, in the design's order
    for (slot, row) in FACE[MODE_BASS].iter().enumerate() {
        assert_eq!(*row, slot);
    }
    assert_eq!(t[MIX].id, "mix");
    for face in FACE {
        assert_eq!(face[7], MIX);
    }
    assert_eq!(t[MODE].options.map(|o| o.len()), Some(5));
    for (i, row) in dest_rows().iter().enumerate().skip(1) {
        assert!(continuous()[*row], "{}", DEST_IDS[i]);
    }
    // the Classic rows carry the old effects' own ids
    assert_eq!(t[C_SAT].id, "sat.style");
    assert_eq!(t[C_MB].id, "mb.depth");
    assert_eq!(t[C_PAT].id, "pat.amount");
    assert_eq!(index("drive.b3.fb"), Some(db(2, DB_FB)));
    assert_eq!(index("sq.b6.mute"), Some(sb(5, SB_MUTE)));
}

#[test]
fn presets_load_and_render_clean() {
    assert!(PRESETS.len() >= 31);
    let names: std::collections::HashSet<_> = PRESETS.iter().map(|p| p.name).collect();
    assert_eq!(names.len(), PRESETS.len(), "preset names are unique");
    let sr = 48_000.0;
    let n = 24_000;
    let half = n / 2;
    let (l, r) = music(sr, n);
    let (dl, _) = run(&vals(), &l, &r, 256, sr);
    let c_def = click_score(&dl[4800..]);
    let mut bad = Vec::new();
    for p in PRESETS {
        let mut v = vals();
        preset_values(table(), p, &mut v[..]).unwrap();
        let (ol, or) = run(&v, &l, &r, 256, sr);
        assert!(all_finite(&ol) && all_finite(&or), "{}", p.name);
        let pk = peak(&ol).max(peak(&or));
        let c = click_score(&ol[4800..]).max(click_score(&or[4800..]));
        // loading it while the music plays: no click beyond what either sound has itself
        let mut f = forge(sr, &vals());
        let (mut sl, mut sr_) = (l.clone(), r.clone());
        let cx = ctx(sr, 0.0);
        for (bl, br) in sl[..half].chunks_mut(256).zip(sr_[..half].chunks_mut(256)) {
            f.process(bl, br, &cx);
        }
        f.set_values(&v[..]);
        for (bl, br) in sl[half..].chunks_mut(256).zip(sr_[half..].chunks_mut(256)) {
            f.process(bl, br, &cx);
        }
        let c_sw = click_score(&sl[half - 1000..]).max(click_score(&sr_[half - 1000..]));
        if !(pk < 3.0 && pk > 1e-3) || c_sw > 1.5 * c.max(c_def) + 0.02 {
            bad.push(format!("{}: peak {pk}, click on load {c_sw} vs {c} / {c_def}", p.name));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
    for f in [
        "Rolling tech house",
        "Bass house",
        "UKG and speed garage",
        "Bassline",
        "Dubstep",
        "Melodic house",
        "Acid",
        "Hard techno",
        "Utility",
    ] {
        assert!(PRESETS.iter().any(|p| p.tags[0] == f && p.start_here), "{f} has a Start here");
    }
}

// ------------------------------------------------------------------ ranges and fuzz

#[test]
fn every_row_at_its_extremes_is_finite_and_bounded() {
    let sr = 48_000.0;
    let n = 1536;
    let (l, r) = music(sr, n);
    let t = table();
    for (i, x) in extremes(t) {
        let mut v = vals();
        let (mode, voice) = mode_for_row(i);
        v[MODE] = mode as f32;
        if let Some(vr) = voice {
            v[vr] = 1.0;
        }
        v[i] = x;
        let (ol, or) = run(&v, &l, &r, 512, sr);
        assert!(all_finite(&ol) && all_finite(&or), "{} = {x}", t[i].id);
        assert!(peak(&ol).max(peak(&or)) <= 3.99, "{} = {x}", t[i].id);
    }
}

#[test]
fn fuzzed_settings_never_nan_or_inf() {
    // 2,000 random settings per mode, a new one every block, on noise, a 30 Hz full-scale
    // sine, DC and silence (keyed, so the key paths run too)
    let sr = 48_000.0;
    let t = table();
    let mut g = Lcg(7);
    let bs = 192;
    let sources: [Vec<f32>; 4] = [noise(3, bs, 1.0), sine(30.0, sr, bs, 1.0), vec![1.0; bs], vec![0.0; bs]];
    let mut v = vals();
    for mode in 0..5 {
        let mut f = forge(sr, &vals());
        for k in 0..2000 {
            random_values(t, &mut g, &mut v[..]);
            v[MODE] = mode as f32;
            // the heaviest qualities in a share of the runs (debug builds are slow)
            if k % 4 != 0 {
                v[OS] = v[OS].min(2.0);
            }
            f.set_values(&v[..]);
            let src = &sources[k % 4];
            let mut l = src.clone();
            let mut r: Vec<f32> = src.iter().map(|x| -0.5 * x).collect();
            let key = noise(k as u64, bs, 0.5);
            f.process_keyed(&mut l, &mut r, &key, &ctx(sr, k as f64 * 0.1));
            assert!(all_finite(&l) && all_finite(&r), "mode {mode}, run {k}");
            let pk = peak(&l).max(peak(&r));
            assert!(pk <= 3.99, "mode {mode}, run {k}: peak {pk}");
        }
    }
}

#[test]
fn finish_clip_holds_the_ceiling() {
    let sr = 48_000.0;
    let n = 24_000;
    let x = noise(2, n, 1.0);
    let mut g = Lcg(99);
    for k in 0..40 {
        let mut v = vals();
        v[MODE] = (k % 5) as f32;
        v[FIN_CLIP] = 10.0 + 90.0 * g.unit();
        v[FIN_CEIL] = -6.0 * g.unit();
        v[D_DRIVE] = 100.0 * g.unit();
        v[T_INPUT] = 24.0 * g.unit();
        let (ol, or) = run(&v, &x, &x, 512, sr);
        let c = util::db(v[FIN_CEIL]);
        let pk = peak(&ol[4800..]).max(peak(&or[4800..]));
        assert!(pk <= c + 1e-6 && pk <= 1.0, "run {k}: {pk} over {c}");
    }
}

// ------------------------------------------------------------------ switches, determinism, block size, rates

fn kind_values(k: (usize, Option<usize>)) -> V {
    let mut v = vals();
    v[MODE] = k.0 as f32;
    if let Some(r) = k.1 {
        v[r] = 1.0;
    }
    v
}

#[test]
fn mode_and_voice_switches_do_not_click() {
    let sr = 48_000.0;
    let n = 24_000;
    let s = sine(220.0, sr, n, 0.25);
    let kinds: [(usize, Option<usize>); 8] = [
        (MODE_BASS, None),
        (MODE_DRIVE, None),
        (MODE_SQUASH, None),
        (MODE_WEAR, None),
        (MODE_TAPE, None),
        (MODE_DRIVE, Some(D_VOICE)),
        (MODE_SQUASH, Some(S_VOICE)),
        (MODE_WEAR, Some(W_VOICE)),
    ];
    let steady: Vec<f32> = kinds
        .iter()
        .map(|k| {
            let (ol, _) = run(&kind_values(*k), &s, &s, 256, sr);
            click_score(&ol[4800..])
        })
        .collect();
    for a in 0..kinds.len() {
        for b in [(a + 1) % kinds.len(), (a + 3) % kinds.len()] {
            let mut f = forge(sr, &kind_values(kinds[a]));
            let (mut l, mut r) = (s.clone(), s.clone());
            let half = n / 2;
            let c = ctx(sr, 0.0);
            for (bl, br) in l[..half].chunks_mut(256).zip(r[..half].chunks_mut(256)) {
                f.process(bl, br, &c);
            }
            f.set_values(&kind_values(kinds[b])[..]);
            for (bl, br) in l[half..].chunks_mut(256).zip(r[half..].chunks_mut(256)) {
                f.process(bl, br, &c);
            }
            assert!(all_finite(&l));
            let sw = click_score(&l[half - 2000..half + 6000]);
            let lim = 1.5 * steady[a].max(steady[b]) + 0.005;
            assert!(sw <= lim, "{a} → {b}: click {sw} vs steady {} / {}", steady[a], steady[b]);
        }
    }
}

#[test]
fn shape_band_quality_and_structure_changes_do_not_click() {
    let sr = 48_000.0;
    let n = 19_200;
    let s = sine(150.0, sr, n, 0.3);
    let mut base = vals();
    base[MODE] = MODE_DRIVE as f32;
    let (ref_l, _) = run(&base, &s, &s, 256, sr);
    let steady = click_score(&ref_l[4800..]);
    let changes: [(usize, f32); 8] =
        [(D_SHAPE, 29.0), (D_BANDS, 3.0), (OS, 4.0), (OS, 0.0), (D_SLOPE, 7.0), (db(0, DB_STEREO), 1.0), (D_DRIVE, 90.0), (MIX, 0.0)];
    for (row, x) in changes {
        let mut f = forge(sr, &base);
        let (mut l, mut r) = (s.clone(), s.clone());
        let c = ctx(sr, 0.0);
        let half = n / 2;
        for (bl, br) in l[..half].chunks_mut(128).zip(r[..half].chunks_mut(128)) {
            f.process(bl, br, &c);
        }
        let mut v = base.clone();
        v[row] = x;
        f.set_values(&v[..]);
        for (bl, br) in l[half..].chunks_mut(128).zip(r[half..].chunks_mut(128)) {
            f.process(bl, br, &c);
        }
        let sw = click_score(&l[half..]);
        assert!(sw <= 2.0 * steady + 0.005, "{} → {x}: {sw} vs {steady}", table()[row].id);
    }
}

#[test]
fn same_input_same_output_and_block_size_independent() {
    let sr = 48_000.0;
    let n = 9600;
    let (l, r) = music(sr, n);
    for mode in 0..5 {
        let mut v = vals();
        v[MODE] = mode as f32;
        // modulation on, too
        v[route(0, R_SRC)] = 1.0;
        v[route(0, R_DST)] = 7.0;
        v[route(0, R_AMT)] = -30.0;
        let (a, _) = run(&v, &l, &r, 512, sr);
        let (b, _) = run(&v, &l, &r, 512, sr);
        assert_eq!(a, b, "mode {mode}: reruns are bit-identical");
        for bs in BLOCKS {
            let (c, d) = run(&v, &l, &r, bs, sr);
            assert_eq!(max_diff(&a, &c), 0.0, "mode {mode}, block {bs}");
            assert!(all_finite(&d));
        }
    }
}

#[test]
fn every_rate_runs_and_a_clean_pass_keeps_its_level() {
    for sr in RATES {
        let n = (sr * 0.25) as usize;
        let x = sine(1000.0, sr, n, 0.1);
        for mode in 0..5 {
            let v = clean(mode);
            let (ol, or) = run(&v, &x, &x, 333, sr);
            assert!(all_finite(&ol) && all_finite(&or));
            let g = rms_db(&ol[n / 2..]) - rms_db(&x[n / 2..]);
            assert!(g.abs() < 0.3, "{sr} Hz, mode {mode}: clean gain {g} dB");
        }
        // and driven: finite, bounded, louder than nothing
        let (l, r) = music(sr, n);
        for p in PRESETS.iter().filter(|p| p.start_here) {
            let mut v = vals();
            preset_values(table(), p, &mut v[..]).unwrap();
            let (ol, _) = run(&v, &l, &r, 512, sr);
            assert!(all_finite(&ol) && peak(&ol) < 3.0 && rms(&ol) > 1e-4, "{sr} Hz {}", p.name);
        }
    }
}

#[test]
fn reported_latency_matches_the_signal() {
    let sr = 48_000.0;
    let n = 12_000;
    let x = noise(11, n, 0.05);
    let cases: Vec<(usize, Vec<(usize, f32)>)> = vec![
        (MODE_DRIVE, vec![]),
        (MODE_DRIVE, vec![(OS, 0.0)]),
        (MODE_DRIVE, vec![(OS, 1.0)]),
        (MODE_DRIVE, vec![(OS, 3.0)]),
        (MODE_DRIVE, vec![(OS, 4.0)]),
        (MODE_SQUASH, vec![(S_PHASE, 0.0)]),
        (MODE_SQUASH, vec![(S_PHASE, 0.0), (S_LOOK, 5.0)]),
        (MODE_SQUASH, vec![(S_PHASE, 2.0)]),
        (MODE_SQUASH, vec![(S_PHASE, 2.0), (S_LOOK, 10.0)]),
        (MODE_WEAR, vec![]),
        (MODE_TAPE, vec![]),
        (MODE_TAPE, vec![(OS, 1.0)]),
        (MODE_TAPE, vec![(OS, 3.0)]),
    ];
    for (mode, rows) in cases {
        let mut v = clean(mode);
        v[D_BANDS] = 0.0;
        v[S_BANDS] = 0.0;
        // the fastest tape speed: its HF-loss low-pass (a minimum-phase filter's group
        // delay, not latency) sits highest
        v[T_SPEED] = 3.0;
        for (r, x) in &rows {
            v[*r] = *x;
        }
        let mut f = forge(sr, &v);
        let lat = f.latency_samples();
        let mut l = vec![0.0; n + 6000];
        l[..n].copy_from_slice(&x);
        let mut r = l.clone();
        for (bl, br) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
            f.process(bl, br, &ctx(sr, 0.0));
        }
        let mut best = (0usize, f64::MIN);
        for lag in 0..6000 {
            let c: f64 = (0..n - 6000).step_by(2).map(|i| x[i] as f64 * l[i + lag] as f64).sum();
            if c > best.1 {
                best = (lag, c);
            }
        }
        assert!((best.0 as i64 - lat as i64).abs() <= 1, "mode {mode} {rows:?}: reported {lat}, measured {}", best.0);
    }
}

// ------------------------------------------------------------------ the design's checks

#[test]
fn bands_sum_flat_when_clean() {
    let sr = 48_000.0;
    let freqs = [20.0, 40.0, 80.0, 150.0, 300.0, 700.0, 1500.0, 3000.0, 6000.0, 10_000.0, 15_000.0, 19_000.0];
    let n = 16_384 + 4096;
    let mut imp = vec![0.0f32; n];
    imp[0] = 1e-3;
    let check = |v: &V, what: &str| {
        let (h, _) = run(v, &imp, &imp, 512, sr);
        for f in freqs {
            let g = dft_db(&h, f, sr) + 60.0;
            assert!(g.abs() < 0.1, "{what}: {f} Hz at {g:+.3} dB");
        }
    };
    for bands in 1..=6 {
        let mut v = clean(MODE_DRIVE);
        v[D_BANDS] = (bands - 1) as f32;
        check(&v, &format!("Drive, {bands} bands"));
        for phase in 0..3 {
            let mut v = clean(MODE_SQUASH);
            v[S_BANDS] = (bands - 1) as f32;
            v[S_PHASE] = phase as f32;
            check(&v, &format!("Squash, {bands} bands, phase {phase}"));
        }
    }
    // the Bass split too, with a shape that has no voicing of its own (Tape, its default,
    // carries a high-shelf colour even undriven)
    let mut v = clean(MODE_BASS);
    v[BASS_SHAPE] = 22.0;
    check(&v, "Bass");
}

#[test]
fn sub_is_mono_and_phase_true() {
    let sr = 48_000.0;
    let n = 38_400;
    // the same low end in both channels, very different tops
    let lo = sine(45.0, sr, n, 0.4);
    let a = sine(330.0, sr, n, 0.3);
    let b = sine(523.0, sr, n, 0.3);
    let w = noise(5, n, 0.1);
    let l: Vec<f32> = (0..n).map(|i| lo[i] + a[i] + w[i]).collect();
    let r: Vec<f32> = (0..n).map(|i| lo[i] + b[i] - w[i]).collect();
    for (width, drive, shape) in [(0.0, 0.0, 6.0), (100.0, 60.0, 6.0), (200.0, 100.0, 29.0), (200.0, 80.0, 14.0), (150.0, 50.0, 33.0)] {
        let mut v = vals();
        v[MODE] = 0.0;
        v[BASS_WIDTH] = width;
        v[BASS_DRIVE] = drive;
        v[BASS_SHAPE] = shape;
        v[BASS_THROAT] = 50.0;
        let (ol, or) = run(&v, &l, &r, 256, sr);
        // below the crossover (110 Hz): L−R and L+R low-passed at 70 Hz, 48 dB/oct
        let mk = || [Bq::new(Ft::Lowpass, 70.0, 0.541, 0.0, sr as f64), Bq::new(Ft::Lowpass, 70.0, 1.307, 0.0, sr as f64)];
        let (mut fd, mut fs) = ([mk(), mk()], [mk(), mk()]);
        let (mut d, mut s) = (Vec::new(), Vec::new());
        for i in 0..n {
            let mut x = (ol[i] - or[i]) as f64;
            let mut y = (ol[i] + or[i]) as f64;
            for k in 0..2 {
                x = fd[k][0].tick(x);
                x = fd[k][1].tick(x);
                y = fs[k][0].tick(y);
                y = fs[k][1].tick(y);
            }
            d.push(x as f32);
            s.push(y as f32);
        }
        let ratio = rms_db(&d[9600..]) - rms_db(&s[9600..]);
        assert!(ratio < -80.0, "width {width}, drive {drive}, shape {shape}: L−R at {ratio:.1} dB of L+R");
    }
}

#[test]
fn feedback_at_most_stays_bounded_and_decays() {
    // the design's ten minutes, shortened for debug builds: a loud burst, then the whole tail
    let sr = 48_000.0;
    let mut cases = Vec::new();
    let mut v = vals();
    v[MODE] = MODE_DRIVE as f32;
    v[OS] = 1.0;
    v[D_SHAPE] = 30.0; // Double Fold
    v[D_DRIVE] = 100.0;
    v[D_FEEDBACK] = 95.0;
    v[db(0, DB_FBHZ)] = 60.0;
    cases.push(v.clone());
    let mut v = vals();
    v[MODE] = MODE_BASS as f32;
    v[OS] = 1.0;
    v[BASS_SHAPE] = 30.0;
    v[BASS_DRIVE] = 100.0;
    v[BASS_THROAT] = 100.0;
    v[B_TH_MODE] = 1.0;
    v[B_TH_FB] = 95.0;
    v[B_TH_HZ] = 30.0;
    cases.push(v);
    for v in cases {
        let mut f = forge(sr, &v);
        let burst = noise(9, 24_000, 1.0);
        let mut bl = vec![0.0f32; 512];
        let mut br = vec![0.0f32; 512];
        let mut pos = 0usize;
        let tail = f.tail_samples().expect("a tail");
        let end = 24_000 + tail + tail / 10;
        let mut last = 0.0f32;
        while pos < end {
            for i in 0..512 {
                bl[i] = burst.get(pos + i).copied().unwrap_or(0.0);
                br[i] = bl[i];
            }
            f.process(&mut bl, &mut br, &ctx(sr, 0.0));
            assert!(all_finite(&bl) && peak(&bl) <= 3.99);
            if pos + 512 >= end - 48_000 {
                last = last.max(peak(&bl));
            }
            pos += 512;
        }
        assert!(last < 1e-5, "still {} dB at the end of the tail", to_db(last));
    }
}

thread_local!(static WORST_HZ: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) });

/// Largest spectral line away from the harmonics of `f0`, relative to the fundamental, dB.
fn off_harmonics_db(x: &[f32], f0: f32, sr: f32) -> f32 {
    use realfft::RealFftPlanner;
    let n = x.len();
    let mut buf: Vec<f32> = x
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let p = std::f32::consts::TAU * i as f32 / n as f32;
            v * (0.35875 - 0.48829 * p.cos() + 0.14128 * (2.0 * p).cos() - 0.01168 * (3.0 * p).cos())
        })
        .collect();
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(n);
    let mut spec = fft.make_output_vec();
    fft.process(&mut buf, &mut spec).unwrap();
    let mag: Vec<f32> = spec.iter().map(|c| c.norm()).collect();
    let bin = sr / n as f32;
    // against the strongest harmonic (a full-wave rectifier has no fundamental left)
    let mut fund = 0.0f32;
    let mut h = 1.0;
    while h * f0 < 20_000.0 {
        let k0 = (h * f0 / bin).round() as usize;
        fund = mag[k0 - 4..k0 + 5].iter().cloned().fold(fund, f32::max);
        h += 1.0;
    }
    let mut worst = 0.0f32;
    for (k, m) in mag.iter().enumerate().skip(8) {
        let f = k as f32 * bin;
        if f > 20_000.0 {
            break;
        }
        let h = (f / f0).round();
        if (f - h * f0).abs() < 6.0 * bin {
            continue;
        }
        if *m > worst {
            worst = *m;
            WORST_HZ.with(|w| w.set(f));
        }
    }
    to_db(worst / fund)
}

/// The wide-band shapes: at full drive their folds and kinks reach past 16× (see the report);
/// the floor holds for them up to 75 % drive.
const WIDE: [&str; 4] = ["Fold", "Double Fold", "Rectify Half", "Rectify Full"];

#[test]
fn aliasing_below_floor() {
    let sr = 48_000.0;
    let n = 8192;
    let x = sine(5000.0, sr, n + 4096, 0.5);
    let mut report = Vec::new();
    for (os, limit) in [(1.0, -35.0), (2.0, -50.0)] {
        for (id, s) in shapes::SHAPES.iter().enumerate() {
            if s.family == 6 {
                continue;
            }
            let mut v = vals();
            v[MODE] = MODE_DRIVE as f32;
            v[FIN_MATCH] = 0.0;
            v[OS] = os;
            v[D_SHAPE] = id as f32;
            v[D_DRIVE] = if WIDE.contains(&s.name) { 75.0 } else { 100.0 };
            let (ol, _) = run(&v, &x, &x, 512, sr);
            let a = off_harmonics_db(&ol[4096..], 5000.0, sr);
            if a > limit {
                report.push(format!("{} at {}×: {a:.1} dB at {} Hz", s.name, [1, 2, 4][os as usize], WORST_HZ.with(|w| w.get())));
            }
        }
    }
    assert!(report.is_empty(), "off-harmonics over the floor: {report:?}");
}

#[test]
fn squash_matches_reference_curves() {
    let sr = 48_000.0;
    let n = 24_000;
    let mut report = Vec::new();
    for ty in 0..6 {
        for amp_db in [-50.0f32, -30.0, -18.0, -6.0] {
            let mut v = clean(MODE_SQUASH);
            v[S_BANDS] = 0.0;
            v[S_PHASE] = 0.0;
            v[S_AMOUNT] = 100.0;
            v[sb(0, SB_TYPE)] = ty as f32;
            v[sb(0, SB_THR)] = -24.0;
            v[sb(0, SB_UTHR)] = -40.0;
            v[sb(0, SB_ATT)] = 5.0;
            v[sb(0, SB_REL)] = 50.0;
            let a = 10f32.powf(amp_db / 20.0);
            let x = sine(1000.0, sr, n, a);
            let (ol, _) = run(&v, &x, &x, 256, sr);
            let got = rms_db(&ol[n / 2..]) - rms_db(&x[n / 2..]);
            let lvl = 20.0 * (a / 2f32.sqrt()).log10();
            let set = squash::BandSet {
                ty,
                slot: 1,
                thr: -24.0,
                uthr: -40.0,
                ratio: 4.0,
                knee: 6.0,
                range: 24.0,
                up: 1.0,
                down: 1.0,
                amount: 1.0,
                floor: -60.0,
            };
            let want = squash::static_gain(&set, lvl);
            if (got - want).abs() >= 0.5 {
                report.push(format!("{} at {amp_db} dB: {got:.2} vs {want:.2}", SQ_TYPES[ty]));
            }
        }
    }
    assert!(report.is_empty(), "{report:?}");
}

#[test]
fn upward_never_lifts_silence() {
    let sr = 48_000.0;
    let n = 48_000;
    let x = noise(21, n, 10f32.powf(-70.0 / 20.0) * 1.7);
    let mut v = vals();
    v[MODE] = MODE_SQUASH as f32;
    v[FIN_MATCH] = 0.0;
    let (ol, or) = run(&v, &x, &x, 256, sr);
    let g = rms_db(&ol[n / 2..]) - rms_db(&x[n / 2..]);
    assert!(g.abs() < 1.0, "−70 dBFS noise moved {g:.2} dB");
    assert!(all_finite(&or));
}

#[test]
fn kick_room_ducks_the_sub_only() {
    let sr = 48_000.0;
    let n = 48_000;
    let sub = sine(50.0, sr, n, 0.3);
    let top = sine(1200.0, sr, n, 0.2);
    let x: Vec<f32> = (0..n).map(|i| sub[i] + top[i]).collect();
    // the key: a kick every half second, 80 ms long
    let key: Vec<f32> = (0..n).map(|i| if i % 24_000 < 3840 { 0.8 * (i as f32 * 0.02).sin() } else { 0.0 }).collect();
    let mut v = clean(MODE_BASS);
    v[BASS_KICK] = 100.0;
    v[B_K_SRC] = 0.0;
    v[B_K_REL] = 60.0;
    let measure = |keyed: bool| {
        let mut f = forge(sr, &v);
        let (mut l, mut r) = (x.clone(), x.clone());
        for ((bl, br), k) in l.chunks_mut(256).zip(r.chunks_mut(256)).zip(key.chunks(256)) {
            if keyed {
                f.process_keyed(bl, br, k, &ctx(sr, 0.0));
            } else {
                f.process(bl, br, &ctx(sr, 0.0));
            }
        }
        let mut lp = [Bq::new(Ft::Lowpass, 100.0, 0.7, 0.0, sr as f64), Bq::new(Ft::Lowpass, 100.0, 0.7, 0.0, sr as f64)];
        let mut hp = [Bq::new(Ft::Highpass, 600.0, 0.7, 0.0, sr as f64), Bq::new(Ft::Highpass, 600.0, 0.7, 0.0, sr as f64)];
        let (mut s, mut t) = (Vec::new(), Vec::new());
        for (i, x) in l.iter().enumerate() {
            let a = lp[0].tick(*x as f64);
            let a = lp[1].tick(a) as f32;
            let b = hp[0].tick(*x as f64);
            let b = hp[1].tick(b) as f32;
            // during the second kick
            if (25_000..27_000).contains(&i) {
                s.push(a);
                t.push(b);
            }
        }
        (rms_db(&s), rms_db(&t))
    };
    let (s0, t0) = measure(false);
    let (s1, t1) = measure(true);
    assert!(s1 - s0 <= -10.0, "sub only {:.1} dB down", s1 - s0);
    assert!((t1 - t0).abs() < 0.5, "top moved {:.2} dB", t1 - t0);
}

#[test]
fn key_tuned_comb_hits_the_note() {
    use realfft::RealFftPlanner;
    let sr = 48_000.0;
    let n = 1 << 17;
    let mut v = clean(MODE_BASS);
    v[OS] = 0.0;
    v[BASS_THROAT] = 100.0;
    v[B_TH_MODE] = 1.0;
    v[B_TH_FB] = 90.0;
    v[B_TH_FOLLOW] = 1.0;
    v[B_TH_OCT] = 2.0;
    v[BASS_SUB] = -36.0;
    let x = noise(4, n + 8192, 0.1);
    let mut f = forge(sr, &v);
    f.set_song_key(Some(9)); // A: 220 Hz in the third octave
    let (mut l, mut r) = (x.clone(), x.clone());
    for (bl, br) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        f.process(bl, br, &ctx(sr, 0.0));
    }
    assert!((f.bass.comb_hz() - 220.0).abs() < 0.01);
    let mut buf: Vec<f32> = l[8192..].to_vec();
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(n);
    let mut spec = fft.make_output_vec();
    fft.process(&mut buf, &mut spec).unwrap();
    let bin = sr / n as f32;
    let mag: Vec<f32> = spec.iter().map(|c| c.norm_sqr()).collect();
    let sm: Vec<f32> = (0..mag.len()).map(|k| mag[k.saturating_sub(6)..(k + 7).min(mag.len())].iter().sum()).collect();
    let k = ((200.0 / bin) as usize..(240.0 / bin) as usize).max_by(|a, b| sm[*a].total_cmp(&sm[*b])).unwrap();
    let (mut s, mut w) = (0.0f64, 0.0f64);
    for j in k - 12..=k + 12 {
        s += j as f64 * mag[j] as f64;
        w += mag[j] as f64;
    }
    let f_peak = (s / w) as f32 * bin;
    let cents = 1200.0 * (f_peak / 220.0).log2();
    assert!(cents.abs() < 3.0, "comb peak {f_peak:.2} Hz, {cents:.2} cents off");
}

#[test]
fn loudness_match_within_1db() {
    let sr = 48_000.0;
    let n = 4 * 48_000;
    let x = noise(8, n, 0.2);
    for (shape, drive) in [(0.0, 70.0), (28.0, 100.0), (22.0, 40.0)] {
        let mut v = vals();
        v[MODE] = MODE_DRIVE as f32;
        v[D_SHAPE] = shape;
        v[D_DRIVE] = drive;
        v[FIN_MATCH] = 1.0;
        v[OS] = 1.0;
        let (ol, _) = run(&v, &x, &x, 512, sr);
        let g = rms_db(&ol[n - 48_000..]) - rms_db(&x[n - 48_000..]);
        assert!(g.abs() < 1.0, "shape {shape}, drive {drive}: {g:.2} dB off");
    }
}

// ------------------------------------------------------------------ morph and value delivery

#[test]
fn morph_lands_on_each_snapshot() {
    let sr = 48_000.0;
    let n = 9600;
    let x = sine(300.0, sr, n, 0.3);
    let mut a = vals();
    a[MODE] = MODE_DRIVE as f32;
    a[D_DRIVE] = 0.0;
    a[FIN_MATCH] = 0.0;
    let mut b = a.clone();
    b[D_DRIVE] = 100.0;
    b[OUT] = -6.0;
    let (ra, _) = run(&a, &x, &x, 256, sr);
    let (rb, _) = run(&b, &x, &x, 256, sr);
    for (m, want) in [(0.0, &ra), (100.0, &rb)] {
        let mut v = a.clone();
        v[MORPH_ON] = 1.0;
        v[MORPH] = m;
        let mut f = forge(sr, &v);
        assert!(f.swap_data(Box::new(MorphB(b.clone()))).is_none());
        let (ol, _) = render_fx(&mut f, &x, &x, 256, sr);
        assert!(max_diff(&ol[4800..], &want[4800..]) < 1e-3, "morph {m}");
    }
}

#[test]
fn values_arrive_by_swap_and_by_row() {
    let sr = 48_000.0;
    let mut f = forge(sr, &vals());
    let mut v = vals();
    v[MIX] = 40.0;
    assert!(f.swap_data(v).is_some());
    assert_eq!(f.values()[MIX], 40.0);
    f.set_plugin_param(OUT as u32, 1.0);
    assert_eq!(f.values()[OUT], 24.0);
    f.set_plugin_param(MODE as u32, 1.0);
    assert_eq!(f.values()[MODE], 4.0);
    // anything else goes straight back
    assert!(f.swap_data(Box::new(3u8)).is_some());
}

// ------------------------------------------------------------------ Classic voices

fn block_of(kind: crate::model::FxKind, p: &catalog::Preset) -> ParamBlock {
    let mut b = ParamBlock::default();
    for (i, d) in catalog::params(kind).iter().enumerate() {
        b.values[i] = p.params.get(d.id).copied().unwrap_or(d.def) as f32;
    }
    b
}

fn compat<P: Processor + Default>(kind: crate::model::FxKind, transport: bool) {
    let sr = 48_000.0;
    let n = 24_000;
    // a mix-level input (about −12 dBFS): Classic OTT adds up to +17 dB, and samples past the
    // Guard's +12 dBFS backstop are held, which the old effect never did
    let (l, r) = music(sr, n);
    let (l, r): (Vec<f32>, Vec<f32>) = (l.iter().map(|x| x * 0.25).collect(), r.iter().map(|x| x * 0.25).collect());
    let presets = catalog::presets(kind);
    assert!(!presets.is_empty());
    for p in presets {
        let b = block_of(kind, &p);
        let mut old = P::default();
        old.prepare(sr, 512);
        old.set_params(&b);
        let mut f = Forge::classic(kind);
        f.prepare(sr, 512);
        f.set_params(&b);
        let (mut al, mut ar) = (l.clone(), r.clone());
        let (mut bl, mut br) = (l.clone(), r.clone());
        let mut beat = 0.0;
        for (k, i) in (0..n).step_by(512).enumerate() {
            let j = (i + 512).min(n);
            let playing = !transport || (k / 10) % 2 == 0;
            let c = ProcessCtx { playing, ..ctx(sr, beat) };
            old.process(&mut al[i..j], &mut ar[i..j], &c);
            f.process(&mut bl[i..j], &mut br[i..j], &c);
            beat += (j - i) as f64 / sr as f64 * BPM / 60.0;
        }
        assert!(
            al == bl && ar == br,
            "{:?} preset {}: max diff {} (old peak {})",
            kind,
            p.name,
            max_diff(&al, &bl).max(max_diff(&ar, &br)),
            peak(&al).max(peak(&ar))
        );
        assert_eq!(old.latency_samples(), f.latency_samples());
    }
}

#[test]
fn saturator_presets_bit_identical() {
    compat::<crate::dsp::saturator::Saturator>(crate::model::FxKind::Sat, false);
}

#[test]
fn multiband_presets_bit_identical() {
    compat::<crate::dsp::multiband::Multiband>(crate::model::FxKind::Multiband, false);
}

#[test]
fn patina_presets_bit_identical_with_transport_stop_and_start() {
    compat::<crate::dsp::patina::Patina>(crate::model::FxKind::Patina, true);
}

#[test]
fn classic_rows_drive_the_old_effect_too() {
    // an old insert's parameters in the `sat.*` rows (automation by row) sound like the old
    // effect given the same block
    let sr = 48_000.0;
    let n = 9600;
    let (l, r) = music(sr, n);
    let kind = crate::model::FxKind::Sat;
    let p = &catalog::presets(kind)[1];
    let b = block_of(kind, p);
    let mut old = crate::dsp::saturator::Saturator::default();
    old.prepare(sr, 2048);
    old.set_params(&b);
    let (al, _) = render_fx(&mut old, &l, &r, 512, sr);
    let mut v = vals();
    v[MODE] = MODE_DRIVE as f32;
    v[D_VOICE] = 1.0;
    v[C_SAT..C_SAT + C_SAT_N].copy_from_slice(&b.values[..C_SAT_N]);
    let (bl, _) = run(&v, &l, &r, 512, sr);
    assert_eq!(al, bl);
}
