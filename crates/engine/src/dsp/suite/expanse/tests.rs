//! Expanse's tests: the suite's quality bar and the doc's §10 checks that are sound code.

use super::*;
use crate::dsp::suite::kit::{check_table, preset_values, to_normalized};
use crate::dsp::suite::testkit::*;
use crate::dsp::{Biquad, FilterType};

type Vals = Box<[f32; SLOTS]>;

fn vals(over: &[(usize, f32)]) -> Vals {
    let mut v = params::defaults();
    for &(i, x) in over {
        v[i] = x;
    }
    v
}

fn make_at(v: &[f32; SLOTS], sr: f32, max_block: usize) -> Expanse {
    let mut p = Expanse::new();
    p.set_values(&v[..]);
    p.set_tempo(BPM);
    p.prepare(sr, max_block);
    p
}

fn make(v: &[f32; SLOTS], sr: f32) -> Expanse {
    make_at(v, sr, 4096)
}

fn preset(name: &str) -> Vals {
    let p = presets::PRESETS.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("no preset {name}"));
    let mut v = params::defaults();
    preset_values(PARAMS, p, &mut v[..]).unwrap();
    v
}

/// A smooth chord (fades in over 10 ms): clicks stand out against it.
fn chord(sr: f32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let f = (t / 0.01).min(1.0);
            f * 0.2
                * ((std::f32::consts::TAU * 220.0 * t).sin()
                    + (std::f32::consts::TAU * 277.2 * t).sin()
                    + (std::f32::consts::TAU * 329.6 * t).sin())
        })
        .collect()
}

/// Renders in blocks of `bs`, calling `at(p, frame)` before each block.
fn render_with(p: &mut Expanse, l: &[f32], r: &[f32], bs: usize, sr: f32, mut at: impl FnMut(&mut Expanse, usize)) -> (Vec<f32>, Vec<f32>) {
    let mut ol = l.to_vec();
    let mut or = r.to_vec();
    let mut i = 0;
    while i < ol.len() {
        at(p, i);
        let end = (i + bs).min(ol.len());
        let beat = i as f64 / sr as f64 * BPM / 60.0;
        p.process(&mut ol[i..end], &mut or[i..end], &ctx(sr, beat));
        i = end;
    }
    (ol, or)
}

fn set(p: &mut Expanse, row: usize, value: f32) {
    p.set_plugin_param(row as u32, to_normalized(&PARAMS[row], value));
}

fn bounded(x: &[f32]) -> bool {
    all_finite(x) && peak(x) <= 4.0
}

/// RT60 (s) from a Schroeder decay curve, fitted between −5 and −25 dB.
fn rt60(ir: &[f32], sr: f32) -> f32 {
    let mut e = vec![0.0f64; ir.len() + 1];
    for i in (0..ir.len()).rev() {
        e[i] = e[i + 1] + (ir[i] as f64) * (ir[i] as f64);
    }
    let top = e[0].max(1e-30);
    let at = |db: f64| e.iter().position(|v| 10.0 * (v / top).log10() < db).unwrap_or(ir.len());
    let (a, b) = (at(-5.0), at(-25.0));
    (b - a) as f32 / sr * 3.0
}

fn band(x: &[f32], f: f32, sr: f32) -> Vec<f32> {
    let mut bq = Biquad::default();
    bq.set(FilterType::Bandpass, sr, f, 4.0, 0.0);
    x.iter().map(|s| bq.tick(*s)).collect()
}

/// A narrow band (two Q 8 sections): a band that decays faster than its neighbours is otherwise
/// read long, because their leakage outlasts it.
fn narrow(x: &[f32], f: f32, sr: f32) -> Vec<f32> {
    let mut bq = [Biquad::default(); 2];
    for b in bq.iter_mut() {
        b.set(FilterType::Bandpass, sr, f, 8.0, 0.0);
    }
    x.iter()
        .map(|s| {
            let y = bq[0].tick(*s);
            bq[1].tick(y)
        })
        .collect()
}

// ---------------------------------------------------------------- table and presets

#[test]
fn table_is_valid_and_faces_match_the_doc() {
    check_table(PARAMS).unwrap();
    assert!(params::COUNT <= SLOTS);
    // the first 8 rows are Space's face, in the doc's order
    assert_eq!(params::FACES[MODE_SPACE], [0, 1, 2, 3, 4, 5, 6, 7]);
    for f in params::FACES {
        assert_eq!(f[6], idx::DUCK);
        assert_eq!(f[7], idx::MIX);
        for r in f {
            assert!(r < params::COUNT);
        }
    }
    assert_eq!(idx::MODE, 8);
    assert_eq!(PARAMS[idx::MODE].options.unwrap().len(), 5);
    assert_eq!(params::MODE_CONVOLVE, 4);
    // every mod target is a continuous row
    for t in params::MOD_TARGETS {
        assert!(PARAMS[t].options.is_none(), "{}", PARAMS[t].id);
    }
}

#[test]
fn every_preset_loads_and_renders_clean() {
    let names: Vec<&str> = presets::PRESETS.iter().map(|p| p.name).collect();
    for (i, n) in names.iter().enumerate() {
        assert!(!names[..i].contains(n), "duplicate preset {n}");
    }
    // a "Start here" preset in every mode
    for m in 0..params::MODES.len() {
        assert!(
            presets::PRESETS.iter().any(|p| p.start_here && {
                let mut v = params::defaults();
                preset_values(PARAMS, p, &mut v[..]).unwrap();
                choice(v[idx::MODE], params::MODES.len()) == m
            }),
            "no Start here preset for mode {m}"
        );
    }
    let n = (SR * 2.5) as usize;
    let mut x = chord(SR, (SR * 1.5) as usize);
    x.resize(n, 0.0);
    for p in presets::PRESETS {
        let mut v = params::defaults();
        preset_values(PARAMS, p, &mut v[..]).unwrap();
        let mut fx = make(&v, SR);
        let (l, r) = render_fx(&mut fx, &x, &x, 512, SR);
        assert!(bounded(&l) && bounded(&r), "{}", p.name);
        let cs = click_score(&l).max(click_score(&r));
        assert!(cs < 0.25, "{}: click {cs}", p.name);
        assert!(rms(&l) > 1e-4, "{}: silent", p.name);
    }
}

#[test]
fn every_row_at_its_extremes_stays_finite_and_bounded() {
    let n = 6_000;
    let x = noise(3, n, 0.5);
    let mut fx = make(&vals(&[]), SR);
    for (k, (row, value)) in extremes(PARAMS).into_iter().enumerate() {
        let mode = row_owner(row).unwrap_or(k / 2 % 4);
        let mut v = vals(&[(idx::MODE, mode as f32)]);
        v[row] = value;
        fx.set_values(&v[..]);
        fx.reset();
        let (l, r) = render_fx(&mut fx, &x, &x, 256, SR);
        assert!(bounded(&l) && bounded(&r), "{} = {value}", PARAMS[row].id);
    }
}

#[test]
fn random_settings_never_nan_and_stay_bounded() {
    let bs = 128;
    let mut g = Lcg(0xE4A5);
    for mode in 0..4 {
        let mut fx = make(&vals(&[(idx::MODE, mode as f32)]), SR);
        let mut v = params::defaults();
        let mut l = vec![0.0f32; bs];
        let mut r = vec![0.0f32; bs];
        for b in 0..2_000 {
            random_values(PARAMS, &mut g, &mut v[..]);
            v[idx::MODE] = mode as f32;
            v[idx::SONG_DROP] = if b % 7 == 0 { (b / 8) as f32 } else { 0.0 };
            fx.set_values(&v[..]);
            // noise, impulses, DC and a full-scale square, in turn
            for (i, (a, c)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
                let t = b * bs + i;
                *a = match b % 4 {
                    0 => g.bi(),
                    1 => {
                        if t % 997 == 0 {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    2 => 0.9,
                    _ => {
                        if (t / 37) % 2 == 0 {
                            1.0
                        } else {
                            -1.0
                        }
                    }
                };
                *c = -*a;
            }
            let beat = (b * bs) as f64 / SR as f64 * BPM / 60.0;
            fx.process(&mut l, &mut r, &ctx(SR, beat));
            assert!(bounded(&l) && bounded(&r), "mode {mode}, setting {b}");
        }
    }
}

// ---------------------------------------------------------------- determinism and blocks

fn moving(mode: usize) -> Vals {
    // a live mod route and a groove so everything that moves is in play
    let mut v = vals(&[(idx::MODE, mode as f32), (idx::MIX, 60.0), (idx::DUCK, 6.0), (idx::ECHO_SWING, 20.0)]);
    let r = idx::ROUTE0;
    v[r] = 1.0; // LFO 1
    v[r + 1] = 2.0; // the third target
    v[r + 2] = 30.0;
    v[idx::LFO1_SYNC] = 5.0;
    v
}

#[test]
fn same_input_twice_gives_the_same_output() {
    let x = beat_loop(SR, SR as usize);
    for mode in 0..4 {
        let v = moving(mode);
        let a = render_fx(&mut make(&v, SR), &x, &x, 333, SR);
        let b = render_fx(&mut make(&v, SR), &x, &x, 333, SR);
        assert!(a == b, "mode {mode}");
        let mut fx = make(&v, SR);
        let c = render_fx(&mut fx, &x, &x, 333, SR);
        fx.reset();
        let d = render_fx(&mut fx, &x, &x, 333, SR);
        assert!(c.0 == d.0, "mode {mode} after reset");
    }
}

#[test]
fn output_does_not_depend_on_the_block_size() {
    let x = beat_loop(SR, (SR * 1.2) as usize);
    for mode in 0..4 {
        let v = moving(mode);
        let (rl, rr) = render_fx(&mut make(&v, SR), &x, &x, 64, SR);
        for bs in BLOCKS.iter().copied().chain([1, 4096]) {
            let (l, r) = render_fx(&mut make(&v, SR), &x, &x, bs, SR);
            let d = max_diff(&l, &rl).max(max_diff(&r, &rr));
            // −100 dBFS at most; in practice identical
            assert!(d <= 1e-5, "mode {mode}, block {bs}: {d}");
        }
    }
}

#[test]
fn every_rate_renders_every_mode() {
    for &sr in RATES.iter() {
        let x = chord(sr, (sr * 0.8) as usize);
        for name in ["Space Start", "Vocal Plate Classic", "Echo Start", "Reverse Start"] {
            let mut fx = make(&preset(name), sr);
            let (l, r) = render_fx(&mut fx, &x, &x, 512, sr);
            assert!(bounded(&l) && bounded(&r), "{name} at {sr}");
            assert!(click_score(&l) < 0.25, "{name} at {sr}");
            assert!(rms(&l[l.len() / 2..]) > 1e-3, "{name} at {sr}");
        }
    }
}

// ---------------------------------------------------------------- switches and dips

#[test]
fn mode_switches_mid_play_do_not_click() {
    let n = (SR * 1.6) as usize;
    let x = chord(SR, n);
    let at = (SR * 0.8) as usize / 512 * 512;
    let w = at - (SR * 0.05) as usize..at + (SR * 0.5) as usize;
    let base = |m: usize| {
        let mut fx = make(&vals(&[(idx::MODE, m as f32), (idx::MIX, 50.0)]), SR);
        render_fx(&mut fx, &x, &x, 512, SR).0
    };
    let alone: Vec<Vec<f32>> = (0..4).map(base).collect();
    for a in 0..4 {
        for b in 0..4 {
            if a == b {
                continue;
            }
            let mut fx = make(&vals(&[(idx::MODE, a as f32), (idx::MIX, 50.0)]), SR);
            let (l, _) = render_with(&mut fx, &x, &x, 512, SR, |p, i| {
                if i == at {
                    set(p, idx::MODE, b as f32);
                }
            });
            assert!(bounded(&l));
            let cs = click_score(&l[w.clone()]);
            let refc = click_score(&alone[a][w.clone()]).max(click_score(&alone[b][w.clone()]));
            assert!(cs <= refc * 1.5 + 1e-3, "{a} -> {b}: {cs} vs {refc}");
        }
    }
}

#[test]
fn choice_changes_inside_a_mode_dip_instead_of_clicking() {
    let n = (SR * 1.2) as usize;
    let x = chord(SR, n);
    let at = (SR * 0.6) as usize / 256 * 256;
    let w = at - 2000..at + (SR * 0.3) as usize;
    let cases: [(usize, usize, f32, f32); 12] = [
        (MODE_SPACE, idx::SPACE_SHAPE, 12.0, 3.0),
        (MODE_SPACE, idx::SPACE_SHAPE, 0.0, 7.0),
        (MODE_ROOM, idx::ROOM_ALGO, 0.0, 4.0),
        (MODE_ROOM, idx::ROOM_ALGO, 2.0, 1.0),
        (MODE_ROOM, idx::QUALITY, 0.0, 1.0),
        (MODE_SPACE, idx::QUALITY, 0.0, 1.0),
        (MODE_ROOM, idx::ROOM_ALGO, 1.0, 2.0),
        (MODE_ROOM, idx::ROOM_ERA, 0.0, 2.0),
        (MODE_ECHO, idx::ECHO_VOICE, 0.0, 3.0),
        (MODE_ECHO, idx::ECHO_LAYOUT, 0.0, 2.0),
        (MODE_REVERSE, idx::REV_STYLE, 1.0, 0.0),
        (MODE_SPACE, idx::IN_LO_SLOPE, 1.0, 3.0),
    ];
    for (mode, row, from, to) in cases {
        let v = vals(&[(idx::MODE, mode as f32), (idx::MIX, 50.0), (idx::IN_LO, 80.0), (row, from)]);
        let alone = |val: f32| {
            let mut v = v.clone();
            v[row] = val;
            render_fx(&mut make(&v, SR), &x, &x, 256, SR).0
        };
        let (a, b) = (alone(from), alone(to));
        let mut fx = make(&v, SR);
        let (l, _) = render_with(&mut fx, &x, &x, 256, SR, |p, i| {
            if i == at {
                set(p, row, to);
            }
        });
        let cs = click_score(&l[w.clone()]);
        let refc = click_score(&a[w.clone()]).max(click_score(&b[w.clone()]));
        assert!(cs <= refc * 1.5 + 1e-3, "{} {from} -> {to}: {cs} vs {refc}", PARAMS[row].id);
    }
}

#[test]
fn mode_switch_carries_the_tail() {
    // a long Space tail; the input stops and the mode switches to Echo at the same moment
    let n = (SR * 3.5) as usize;
    let stop = SR as usize / 256 * 256;
    let mut x = noise(5, stop, 0.3);
    x.resize(n, 0.0);
    let v = vals(&[(idx::SPACE_FB, 85.0), (idx::MIX, 100.0)]);
    let mut fx = make(&v, SR);
    let mut live = Vec::new();
    let (l, _) = render_with(&mut fx, &x, &x, 256, SR, |p, i| {
        if i == stop {
            set(p, idx::MODE, MODE_ECHO as f32);
        }
        if i == stop + 25_600 {
            live.push(p.live_engines());
        }
    });
    assert_eq!(live, [2], "the old engine still rings");
    let tail = &l[stop + (SR * 0.3) as usize..stop + (SR * 0.6) as usize];
    assert!(db(rms(tail)) > -50.0, "tail {}", db(rms(tail)));
    // parked within 2 s plus the fade
    assert_eq!(fx.live_engines(), 1);
    assert!(peak(&l[stop + (SR * 2.35) as usize..]) < 1e-6);
}

// ---------------------------------------------------------------- the doc's checks

#[test]
fn rt60_matches_at_every_rate() {
    for &sr in RATES.iter() {
        for t in [1.0f32, 5.0, 20.0] {
            let v = vals(&[
                (idx::MODE, 1.0),
                (idx::ROOM_ALGO, 1.0),
                (idx::ROOM_DECAY, t),
                (idx::MIX, 100.0),
                (idx::ROOM_MOTION, 0.0),
                (idx::ROOM_CHARACTER, 0.0),
                // the high crossover's shelf leans on 1 kHz when it sits at 4 kHz
                (idx::ROOM_HI_X, 16000.0),
            ]);
            let mut fx = make(&v, sr);
            let n = ((t * 0.55 + 0.6) * sr) as usize;
            let mut x = vec![0.0f32; n];
            x[64] = 1.0;
            let (l, _) = render_fx(&mut fx, &x, &x, 1024, sr);
            let got = rt60(&band(&l, 1000.0, sr), sr);
            let want = fx.room_rt60(1000.0);
            assert!((want / t - 1.0).abs() < 0.05, "{sr} Hz: designed {want} for {t}");
            assert!((got / t - 1.0).abs() < 0.05, "{sr} Hz: measured {got} for {t}");
        }
    }
}

#[test]
fn decay_eq_bands_hold_their_times() {
    let sr = SR;
    for (row, f, x) in [(idx::DEQ3, 800.0f32, 2.0f32), (idx::DEQ4, 2000.0, 0.5)] {
        let v = vals(&[
            (idx::MODE, 1.0),
            (idx::ROOM_ALGO, 1.0),
            (idx::ROOM_DECAY, 2.0),
            (idx::MIX, 100.0),
            (idx::ROOM_MOTION, 0.0),
            (idx::ROOM_CHARACTER, 0.0),
            (idx::ROOM_HI_X, 16000.0),
            (row, x),
        ]);
        let mut fx = make(&v, sr);
        let n = (sr * 3.5) as usize;
        let mut inp = vec![0.0f32; n];
        inp[64] = 1.0;
        let (l, _) = render_fx(&mut fx, &inp, &inp, 1024, sr);
        let got = rt60(&narrow(&l, f, sr), sr);
        let want = fx.room_rt60(f);
        assert!((got / want - 1.0).abs() < 0.10, "{} at {f} Hz: {got} vs designed {want}", PARAMS[row].id);
        // and the band really moved the way it was asked
        if x > 1.0 {
            assert!(want > 2.0 * 1.5, "{want}");
        } else {
            assert!(want < 2.0 * 0.75, "{want}");
        }
    }
}

#[test]
fn keyed_duck_follows_the_kick() {
    let n = (SR * 3.0) as usize;
    let x = noise(9, n, 0.3);
    let spb = (SR * 0.5) as usize;
    let burst = (SR * 0.12) as usize;
    let key: Vec<f32> =
        (0..n).map(|i| if i % spb < burst { 0.8 * (std::f32::consts::TAU * 60.0 * i as f32 / SR).sin() } else { 0.0 }).collect();
    let silent = vec![0.0f32; n];
    let v = vals(&[
        (idx::MODE, 1.0),
        (idx::ROOM_DECAY, 3.0),
        (idx::MIX, 100.0),
        (idx::DUCK, 20.0),
        (idx::DUCK_SRC, 1.0),
        (idx::DUCK_ATT, 1.0),
        (idx::DUCK_REL, 60.0),
    ]);
    let run = |k: &[f32]| {
        let mut fx = make(&v, SR);
        let mut l = x.clone();
        let mut r = x.clone();
        let bs = 256;
        let mut i = 0;
        while i < n {
            let e = (i + bs).min(n);
            let sc = Sidechain { mono: &k[i..e], l: &k[i..e], r: &k[i..e] };
            fx.process_sidechain(&mut l[i..e], &mut r[i..e], sc, &ctx(SR, i as f64 / SR as f64 * BPM / 60.0));
            i = e;
        }
        l
    };
    let keyed = run(&key);
    let plain = run(&silent);
    let mut a = 0.0f64;
    let mut b = 0.0f64;
    for beat in 2..6 {
        let s = beat * spb + (SR * 0.015) as usize;
        let e = beat * spb + burst;
        a += rms(&keyed[s..e]) as f64;
        b += rms(&plain[s..e]) as f64;
    }
    let down = db(b as f32) - db(a as f32);
    assert!(down >= 10.0, "wet only {down} dB down under the key");
}

#[test]
fn reverse_live_lands_on_the_hit() {
    for &sr in RATES.iter() {
        let v = vals(&[(idx::MODE, 3.0), (idx::REV_STYLE, 0.0), (idx::REV_LENGTH, 2.0), (idx::REV_GAP, 0.0), (idx::MIX, 100.0)]);
        let mut fx = make(&v, sr);
        let lat = fx.latency_samples();
        let swell = (2.0 * 60.0 / BPM * sr as f64).round() as usize;
        assert_eq!(lat, swell, "look-ahead = the swell");
        let t0 = (sr * 0.3) as usize;
        let n = t0 + lat + (sr * 0.5) as usize;
        let mut x = vec![0.0f32; n];
        x[t0] = 1.0;
        let (l, r) = render_fx(&mut fx, &x, &x, 512, sr);
        let hit = t0 + lat;
        for y in [&l, &r] {
            let at = y.iter().enumerate().fold((0, 0.0f32), |m, (i, s)| if s.abs() > m.1 { (i, s.abs()) } else { m }).0;
            let off = (at as f64 - hit as f64) / sr as f64 * 1000.0;
            assert!(off.abs() <= 1.0, "{sr} Hz: peak {off} ms from the hit");
            // it swells: quiet early on, loud near the end
            let early = rms(&y[t0 + 10..t0 + lat / 4]);
            let late = rms(&y[t0 + lat * 3 / 4..hit]);
            assert!(late > 2.0 * early, "{sr} Hz: no swell ({early} then {late})");
            // and stops at the hit
            assert!(peak(&y[hit + (sr * 0.001) as usize..]) < 1e-6);
        }
        // Backwards: no look-ahead
        let b = make(&vals(&[(idx::MODE, 3.0), (idx::REV_STYLE, 1.0)]), sr);
        assert_eq!(b.latency_samples(), 0);
    }
}

#[test]
fn clear_at_marker_is_dry() {
    let drop_beat = 8.0f64;
    let v = vals(&[
        (idx::SPACE_FB, 85.0),
        (idx::MIX, 100.0),
        (idx::AT_DROP, 1.0),
        (idx::DROP_DRY, 2.0),
        (idx::SONG_DROP, drop_beat as f32 + 1.0),
    ]);
    let n = (SR * 6.0) as usize;
    let x = beat_loop(SR, n);
    let mut fx = make(&v, SR);
    let (l, r) = render_fx(&mut fx, &x, &x, 333, SR);
    let d = (drop_beat * 60.0 / BPM * SR as f64) as usize;
    let before = rms(&l[d - 4800..d]);
    assert!(before > 1e-3, "wet before the drop");
    let s = d + (SR * 0.010) as usize;
    let e = ((drop_beat + 1.9) * 60.0 / BPM * SR as f64) as usize;
    let pk = peak(&l[s..e]).max(peak(&r[s..e]));
    assert!(db(pk) < -80.0, "wet {} dBFS after the drop", db(pk));
    // and back after the dry beats
    let back = ((drop_beat + 2.5) * 60.0 / BPM * SR as f64) as usize;
    assert!(rms(&l[back..back + 4800]) > 1e-4);
}

#[test]
fn duck_at_the_drop_lowers_the_wet() {
    let drop_beat = 4.0f64;
    let mk = |at: f32| {
        vals(&[
            (idx::SPACE_FB, 70.0),
            (idx::MIX, 100.0),
            (idx::AT_DROP, at),
            (idx::DROP_DRY, 2.0),
            (idx::SONG_DROP, drop_beat as f32 + 1.0),
        ])
    };
    let n = (SR * 3.5) as usize;
    let x = noise(2, n, 0.3);
    let plain = render_fx(&mut make(&mk(0.0), SR), &x, &x, 512, SR).0;
    let ducked = render_fx(&mut make(&mk(3.0), SR), &x, &x, 512, SR).0;
    let s = ((drop_beat + 0.2) * 60.0 / BPM * SR as f64) as usize;
    let e = ((drop_beat + 1.8) * 60.0 / BPM * SR as f64) as usize;
    let down = db(rms(&plain[s..e])) - db(rms(&ducked[s..e]));
    assert!(down > 18.0, "{down}");
}

fn freeze_level(mode: usize, secs: f32) -> (f32, f32) {
    let v = vals(&[(idx::MODE, mode as f32), (idx::MIX, 100.0)]);
    let mut fx = make(&v, SR);
    let n = (SR * secs) as usize;
    let mut x = noise(4, (SR * 2.0) as usize, 0.3);
    x.resize(n, 0.0);
    let on = (SR * 1.5) as usize / 512 * 512;
    let (l, r) = render_with(&mut fx, &x, &x, 512, SR, |p, i| {
        if i == on {
            set(p, idx::FREEZE, 1.0);
        }
    });
    assert!(bounded(&l) && bounded(&r));
    assert_eq!(fx.tail_samples(), None, "frozen: no tail estimate");
    let w = SR as usize;
    (db(rms(&l[3 * w..4 * w])), db(rms(&l[n - w..])))
}

#[test]
fn freeze_holds_level() {
    let (a, b) = freeze_level(MODE_SPACE, 60.0);
    assert!((a - b).abs() <= 1.5 && a > -40.0, "Space: {a} then {b} dB");
    for mode in [MODE_ROOM, MODE_ECHO] {
        let (a, b) = freeze_level(mode, 20.0);
        assert!((a - b).abs() <= 1.5 && a > -50.0, "mode {mode}: {a} then {b} dB");
    }
}

fn max_feedback(secs: f32) {
    let cases = [
        vals(&[(idx::SPACE_SHAPE, 14.0), (idx::SPACE_FB, 100.0), (idx::MIX, 100.0)]),
        vals(&[(idx::MODE, 2.0), (idx::ECHO_VOICE, 5.0), (idx::ECHO_FB, 125.0), (idx::MIX, 100.0)]),
    ];
    for v in cases {
        let mut fx = make(&v, SR);
        let n = (SR * secs) as usize;
        let mut x = noise(6, (SR * 2.0) as usize, 0.5);
        x.resize(n, 0.0);
        let (l, r) = render_fx(&mut fx, &x, &x, 1024, SR);
        assert!(bounded(&l) && bounded(&r));
        let w = (SR * 10.0) as usize;
        let first = db(rms(&l[(SR * 2.0) as usize..(SR * 2.0) as usize + w]));
        let last = db(rms(&l[n - w..]));
        assert!(last <= first + 1.0, "grew from {first} to {last} dB");
    }
}

#[test]
fn max_feedback_stays_bounded() {
    max_feedback(60.0);
}

#[test]
#[cfg_attr(debug_assertions, ignore)]
fn max_feedback_ten_minutes_stays_bounded() {
    max_feedback(600.0);
}

#[test]
fn tail_estimate_matches_measured() {
    let cases = [
        vals(&[(idx::MIX, 100.0)]),
        vals(&[(idx::SPACE_SHAPE, 2.0), (idx::SPACE_FB, 70.0), (idx::MIX, 100.0)]),
        vals(&[(idx::MODE, 1.0), (idx::ROOM_DECAY, 2.0), (idx::MIX, 100.0)]),
        vals(&[(idx::MODE, 1.0), (idx::ROOM_ALGO, 7.0), (idx::MIX, 100.0)]),
        vals(&[(idx::MODE, 2.0), (idx::ECHO_VOICE, 3.0), (idx::ECHO_WOBBLE, 0.0), (idx::MIX, 100.0)]),
        vals(&[(idx::MODE, 3.0), (idx::REV_STYLE, 1.0), (idx::MIX, 100.0)]),
    ];
    for (k, v) in cases.iter().enumerate() {
        let mut fx = make(v, SR);
        let burst = (SR * 0.5) as usize;
        let x = noise(8, burst, 0.5);
        let (bl, br) = render_fx(&mut fx, &x, &x, 500, SR);
        // the tail is counted 90 dB down from the level it starts at
        let start = peak(&bl[burst - burst / 5..]).max(peak(&br[burst - burst / 5..]));
        let est = fx.tail_samples().expect("finite tail");
        let n = est + (SR * 2.0) as usize;
        let mut l = vec![0.0f32; n];
        let mut r = vec![0.0f32; n];
        let mut i = 0;
        while i < n {
            let e = (i + 500).min(n);
            fx.process(&mut l[i..e], &mut r[i..e], &ctx(SR, (burst + i) as f64 / SR as f64 * BPM / 60.0));
            i = e;
        }
        let thr = start * 10f32.powf(-90.0 / 20.0);
        let measured = l.iter().zip(&r).rposition(|(a, b)| a.abs().max(b.abs()) > thr).map_or(0, |p| p + 1);
        eprintln!("tail case {k}: estimate {:.3} s, measured {:.3} s", est as f32 / SR, measured as f32 / SR);
        assert!(measured <= est, "case {k}: rings {measured} past the estimate {est}");
        // honest, not just safe: within 20 % plus 0.1 s. The estimate follows the longest band;
        // a full-range burst reaches −90 dB a little sooner than that band alone would
        assert!(est as f32 <= measured as f32 * 1.2 + 0.1 * SR, "case {k}: estimate {est} vs measured {measured}");
    }
}

#[test]
fn endless_settings_report_no_tail() {
    let mut a = make(&vals(&[(idx::SPACE_FB, 100.0)]), SR);
    render_fx(&mut a, &[0.0; 64], &[0.0; 64], 64, SR);
    assert_eq!(a.tail_samples(), None);
    let mut b = make(&vals(&[(idx::MODE, 2.0), (idx::ECHO_FB, 110.0)]), SR);
    render_fx(&mut b, &[0.0; 64], &[0.0; 64], 64, SR);
    assert_eq!(b.tail_samples(), None);
    let mut c = make(&vals(&[(idx::MODE, 1.0)]), SR);
    render_fx(&mut c, &[0.0; 64], &[0.0; 64], 64, SR);
    assert!(c.tail_samples().is_some());
}

// ---------------------------------------------------------------- echo timing and groove

fn echo_ir(over: &[(usize, f32)], n: usize) -> (Vec<f32>, Vec<f32>) {
    let mut base = vec![
        (idx::MODE, 2.0),
        (idx::ECHO_VOICE, 3.0),
        (idx::ECHO_SYNC, 0.0),
        (idx::ECHO_TIME, 250.0),
        (idx::ECHO_FB, 50.0),
        (idx::ECHO_WOBBLE, 0.0),
        (idx::MIX, 100.0),
    ];
    base.extend_from_slice(over);
    let mut fx = make(&vals(&base), SR);
    let mut x = vec![0.0f32; n];
    x[100] = 1.0;
    render_fx(&mut fx, &x, &x, 256, SR)
}

fn peak_near(y: &[f32], at: usize) -> (usize, f32) {
    let s = at.saturating_sub(200);
    let e = (at + 200).min(y.len());
    let (i, v) = y[s..e].iter().enumerate().fold((0, 0.0f32), |m, (i, v)| if v.abs() > m.1 { (i, v.abs()) } else { m });
    (s + i, v)
}

#[test]
fn echo_repeats_land_on_time_with_their_feedback() {
    let t = (0.25 * SR) as usize;
    let (l, _) = echo_ir(&[], 4 * t + 1000);
    let (p1, g1) = peak_near(&l, 100 + t);
    let (p2, g2) = peak_near(&l, 100 + 2 * t);
    let (p3, g3) = peak_near(&l, 100 + 3 * t);
    for (p, k) in [(p1, 1), (p2, 2), (p3, 3)] {
        assert!((p as i64 - (100 + k * t) as i64).abs() <= 2, "repeat {k} at {p}");
    }
    assert!((g2 / g1 - 0.5).abs() < 0.05 && (g3 / g2 - 0.5).abs() < 0.05, "{g1} {g2} {g3}");
}

#[test]
fn echo_groove_swings_the_odd_repeats() {
    let t = 0.25 * SR;
    let (l, _) = echo_ir(&[(idx::ECHO_SWING, 50.0)], (4.5 * t) as usize);
    let s = 0.25;
    let (p1, _) = peak_near(&l, 100 + (t * (1.0 + s)) as usize);
    let (p2, _) = peak_near(&l, 100 + (2.0 * t) as usize);
    assert!((p1 as f32 - (100.0 + t * (1.0 + s))).abs() <= 3.0, "{p1}");
    assert!((p2 as f32 - (100.0 + 2.0 * t)).abs() <= 3.0, "{p2}");
}

#[test]
fn ping_pong_alternates_sides() {
    let t = (0.25 * SR) as usize;
    let (l, r) = echo_ir(&[(idx::ECHO_LAYOUT, 2.0)], 3 * t + 1000);
    assert!(peak_near(&l, 100 + t).1 > 10.0 * peak_near(&r, 100 + t).1);
    assert!(peak_near(&r, 100 + 2 * t).1 > 10.0 * peak_near(&l, 100 + 2 * t).1);
}

#[test]
fn synced_echo_follows_the_tempo() {
    // 1/8 dotted at 128 BPM
    let mut fx =
        make(&vals(&[(idx::MODE, 2.0), (idx::ECHO_VOICE, 3.0), (idx::ECHO_SYNC, 8.0), (idx::ECHO_WOBBLE, 0.0), (idx::MIX, 100.0)]), SR);
    let t = (0.75 * 60.0 / BPM * SR as f64) as usize;
    let mut x = vec![0.0f32; 2 * t + 1000];
    x[100] = 1.0;
    let (l, _) = render_fx(&mut fx, &x, &x, 256, SR);
    let (p, _) = peak_near(&l, 100 + t);
    assert!((p as i64 - (100 + t) as i64).abs() <= 3, "{p} vs {}", 100 + t);
}

// ---------------------------------------------------------------- strip behaviour

#[test]
fn throw_only_sends_while_thrown() {
    let n = (SR * 1.5) as usize;
    let x = noise(1, n, 0.3);
    let v = vals(&[(idx::MODE, 1.0), (idx::MIX, 100.0), (idx::THROW_MODE, 1.0)]);
    let mut fx = make(&v, SR);
    let (l, _) = render_fx(&mut fx, &x, &x, 256, SR);
    assert!(peak(&l) < 1e-6, "nothing thrown, nothing heard");
    let mut fx = make(&v, SR);
    let (l, _) = render_with(&mut fx, &x, &x, 256, SR, |p, i| {
        if i == 256 * 40 {
            set(p, idx::THROW, 1.0);
        }
    });
    assert!(rms(&l[n / 2..]) > 1e-3);
}

#[test]
fn mix_lock_keeps_the_mix_through_a_preset() {
    let mut fx = make(&vals(&[(idx::MIX, 12.0), (idx::MIX_LOCK, 1.0)]), SR);
    let back = fx.swap_data(preset("Big Hall"));
    assert!(back.is_some());
    assert_eq!(fx.values()[idx::MIX], 12.0);
    assert_eq!(choice(fx.values()[idx::MODE], 4), MODE_ROOM);
    // unlocked: the preset's mix
    let mut fx = make(&vals(&[(idx::MIX, 12.0)]), SR);
    let _ = fx.swap_data(preset("Big Hall"));
    assert_eq!(fx.values()[idx::MIX], 25.0);
    // anything else goes straight back
    let other: FxData = Box::new(5u32);
    assert!(fx.swap_data(other).unwrap().downcast::<u32>().is_ok());
}

#[test]
fn plugin_params_map_onto_rows() {
    let mut fx = make(&vals(&[]), SR);
    fx.set_plugin_param(idx::ECHO_TIME as u32, 1.0);
    assert_eq!(fx.values()[idx::ECHO_TIME], 4000.0);
    fx.set_plugin_param(idx::MODE as u32, 1.0);
    assert_eq!(fx.values()[idx::MODE], MODE_CONVOLVE as f32);
    fx.set_plugin_param(9_999, 0.5);
    fx.set_plugin_param(idx::MIX as u32, f32::NAN);
    assert_eq!(fx.values()[idx::MIX], 30.0);
}

#[test]
fn bass_mono_makes_the_lows_mono() {
    let n = (SR * 1.5) as usize;
    let l = sine(60.0, SR, n, 0.5);
    let r: Vec<f32> = l.iter().map(|x| -x).collect();
    let mut fx = make(&vals(&[(idx::MODE, 1.0), (idx::MIX, 100.0), (idx::MONO, 1.0), (idx::MONO_HZ, 200.0)]), SR);
    let (ol, or) = render_fx(&mut fx, &l, &r, 256, SR);
    let side: Vec<f32> = ol.iter().zip(&or).map(|(a, b)| 0.5 * (a - b)).collect();
    let mid: Vec<f32> = ol.iter().zip(&or).map(|(a, b)| 0.5 * (a + b)).collect();
    let w = n / 2..n;
    assert!(db(rms(&side[w.clone()])) < db(rms(&mid[w.clone()])) - 20.0 || rms(&side[w]) < 1e-4);
}

// ---------------------------------------------------------------- compat voices

mod compat_voices {
    use super::*;
    use crate::catalog::{load_preset, new_fx, param_block, presets as cat_presets};
    use crate::dsp::delay::{self, Delay};
    use crate::dsp::reverb_v2::ReverbV2;
    use crate::model::FxKind;

    fn blocks(kind: FxKind) -> Vec<(String, ParamBlock)> {
        cat_presets(kind)
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut fx = new_fx(1, kind, BPM);
                load_preset(&mut fx, i, BPM);
                (p.name.to_string(), param_block(&fx))
            })
            .collect()
    }

    /// Renders with a tempo ramp (100 → 150 BPM) when `ramp`.
    fn run(p: &mut dyn Processor, x: &[f32], bs: usize, ramp: bool) -> (Vec<f32>, Vec<f32>) {
        let _ftz = NoDenormals::new();
        let mut l = x.to_vec();
        let mut r: Vec<f32> = x.iter().map(|s| -0.5 * s).collect();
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

    #[test]
    fn reverb_presets_bit_identical() {
        let x = beat_loop(SR, (SR * 2.0) as usize);
        let list = blocks(FxKind::Reverb);
        assert!(!list.is_empty());
        for (name, pb) in list {
            let mut old = ReverbV2::default();
            old.prepare(SR, 256);
            old.set_params(&pb);
            let mut new = Expanse::new();
            new.set_values(&vals(&[(idx::MODE, 1.0), (idx::ROOM_ALGO, ROOM_CLASSIC as f32)])[..]);
            new.set_classic_reverb(&pb);
            new.prepare(SR, 256);
            let a = run(&mut old, &x, 256, false);
            let b = run(&mut new, &x, 256, false);
            assert!(a == b, "Reverb preset {name} differs");
            assert_eq!(new.tail_samples(), old.tail_samples(), "{name}");
            assert_eq!(new.latency_samples(), 0);
        }
    }

    #[test]
    fn delay_presets_and_models_bit_identical_under_tempo_automation() {
        let x = beat_loop(SR, (SR * 2.0) as usize);
        let mut list = blocks(FxKind::Delay);
        assert!(!list.is_empty());
        let base = list[0].1;
        for (m, name) in delay::MODELS.iter().enumerate() {
            let mut pb = base;
            pb.values[delay::idx::MODEL] = m as f32;
            list.push((format!("model {name}"), pb));
        }
        for (name, pb) in list {
            for ramp in [false, true] {
                let mut old = Delay::default();
                old.prepare(SR, 256);
                old.set_params(&pb);
                let mut new = Expanse::new();
                new.set_values(&vals(&[(idx::MODE, 2.0), (idx::ECHO_VOICE, VOICE_CLASSIC as f32)])[..]);
                new.set_classic_delay(&pb);
                new.prepare(SR, 256);
                let a = run(&mut old, &x, 256, ramp);
                let b = run(&mut new, &x, 256, ramp);
                assert!(a == b, "Delay {name} (tempo ramp {ramp}) differs");
            }
        }
    }

    #[test]
    fn classic_voices_take_the_catalog_block_through_set_params() {
        let (_, pb) = blocks(FxKind::Reverb).remove(0);
        let mut new = Expanse::new();
        new.set_values(&vals(&[(idx::MODE, 1.0), (idx::ROOM_ALGO, ROOM_CLASSIC as f32)])[..]);
        new.prepare(SR, 256);
        new.set_params(&pb);
        let mut old = ReverbV2::default();
        old.prepare(SR, 256);
        old.set_params(&pb);
        let x = beat_loop(SR, 24_000);
        assert!(run(&mut old, &x, 256, false) == run(&mut new, &x, 256, false));
    }

    #[test]
    fn switching_into_and_out_of_a_classic_voice_crossfades() {
        let n = (SR * 1.6) as usize;
        let x = chord(SR, n);
        let (_, pb) = blocks(FxKind::Reverb).remove(0);
        let mut fx = make(&vals(&[(idx::MODE, 1.0), (idx::MIX, 50.0)]), SR);
        fx.set_classic_reverb(&pb);
        let a = (SR * 0.5) as usize / 256 * 256;
        let b = SR as usize / 256 * 256;
        let (l, _) = render_with(&mut fx, &x, &x, 256, SR, |p, i| {
            if i == a {
                set(p, idx::ROOM_ALGO, ROOM_CLASSIC as f32);
            }
            if i == b {
                set(p, idx::ROOM_ALGO, 1.0);
            }
        });
        assert!(bounded(&l));
        let cs = click_score(&l[a - 2000..]);
        assert!(cs < 0.02, "{cs}");
    }
}

// ---------------------------------------------------------------- Convolve

/// An Expanse in Convolve with values `v` and its kernel, as the studio makes it.
fn make_conv(v: &[f32; SLOTS], sr: f32, bs: usize) -> Expanse {
    let mut p = make_at(v, sr, bs);
    let req = convolve::request(&v[..], sr, None).expect("in Convolve");
    let back = p.swap_data(convolve::build(&req, true).unwrap());
    assert!(back.is_some(), "the pack comes back to be dropped");
    p
}

fn conv_vals(ir: usize, over: &[(usize, f32)]) -> Vals {
    let mut v = vals(&[(idx::MODE, MODE_CONVOLVE as f32), (idx::CONV_IR, ir as f32), (idx::MIX, 50.0)]);
    for &(i, x) in over {
        v[i] = x;
    }
    v
}

#[test]
fn convolve_matches_a_direct_fir_with_no_latency() {
    // the engine alone (the strip's filters left out): an impulse gives back the shaped response
    let sr = SR;
    let v = conv_vals(5, &[(idx::CONV_SIZE, 80.0), (idx::CONV_DECAY, 60.0), (idx::CONV_START, 3.0)]);
    let req = convolve::request(&v[..], sr, None).unwrap();
    let shaped = convolve::shape(&convolve::irs_raw(&req).unwrap(), &req);
    let mut c = convolve::Convolve::new(sr);
    c.control(&v, &Ctl { snap: true, ..Ctl::default() });
    assert!(c.take(convolve::build(&req, true).unwrap()).is_some());
    let n = shaped[0].2.len().min((sr * 0.4) as usize);
    let x = noise(3, n, 0.5);
    let mut y = [vec![0.0f32; n], vec![0.0f32; n]];
    for t in 0..n {
        let (a, b) = c.tick(x[t], 0.0);
        y[0][t] = a;
        y[1][t] = b;
    }
    // left in only: (L, L) and (L, R)
    for (o, path) in [(0usize, 0usize), (1, 2)] {
        let h = &shaped[path].2;
        assert_eq!((shaped[path].0, shaped[path].1), (0, o));
        let mut want = vec![0.0f64; n];
        for (t, w) in want.iter_mut().enumerate() {
            *w = (0..=t.min(h.len() - 1)).map(|k| f64::from(h[k]) * f64::from(x[t - k])).sum();
        }
        let pk = want.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let err = y[o].iter().zip(&want).fold(0.0f64, |m, (a, b)| m.max((f64::from(*a) - b).abs()));
        assert!(err / pk < 1e-5, "output {o}: {} dB", 20.0 * (err / pk).log10());
    }
    assert_eq!(Processor::latency_samples(&make_conv(&v, sr, 512)), 0);
}

#[test]
fn convolve_is_block_size_independent_and_deterministic_at_every_rate() {
    for &sr in RATES.iter() {
        let x = beat_loop(sr, (sr * 0.6) as usize);
        let v = conv_vals(1, &[(idx::DUCK, 6.0)]);
        let (rl, rr) = render_fx(&mut make_conv(&v, sr, 4096), &x, &x, 64, sr);
        assert!(bounded(&rl) && rms(&rl[rl.len() / 2..]) > 1e-3, "{sr}");
        for bs in [1usize, 37, 512, 4096] {
            let (l, r) = render_fx(&mut make_conv(&v, sr, 4096), &x, &x, bs, sr);
            let d = max_diff(&l, &rl).max(max_diff(&r, &rr));
            assert!(d <= 1e-5, "{sr} block {bs}: {d}");
        }
    }
}

#[test]
fn every_factory_response_plays_clean_and_levels_match_room() {
    let x = chord(SR, (SR * 1.2) as usize);
    let room = {
        let mut fx = make(&vals(&[(idx::MODE, MODE_ROOM as f32), (idx::MIX, 100.0)]), SR);
        rms(&render_fx(&mut fx, &x, &x, 256, SR).0)
    };
    for ir in 0..params::IR_FILE {
        let mut fx = make_conv(&conv_vals(ir, &[(idx::MIX, 100.0)]), SR, 4096);
        let (l, r) = render_fx(&mut fx, &x, &x, 256, SR);
        assert!(bounded(&l) && bounded(&r), "{}", params::IRS[ir]);
        assert!(click_score(&l) < 0.25, "{}", params::IRS[ir]);
        // within 9 dB of the Room mode's wet, so switching modes does not jump in level
        let d = db(rms(&l) / room);
        assert!(d.abs() < 9.0, "{}: {d} dB against Room", params::IRS[ir]);
    }
}

#[test]
fn reshaping_the_same_response_keeps_the_tail_and_does_not_click() {
    let n = (SR * 2.0) as usize;
    let mut x = chord(SR, (SR * 0.8) as usize);
    x.resize(n, 0.0);
    let v = conv_vals(9, &[]);
    let mut fx = make_conv(&v, SR, 512);
    let mut v2 = v.clone();
    v2[idx::CONV_SIZE] = 120.0;
    let req2 = convolve::request(&v2[..], SR, None).unwrap();
    // the studio sends a reshaped kernel without a state (it keeps the one it has)
    let mut pack = Some(convolve::build(&req2, false).unwrap());
    let at = (SR * 0.9) as usize / 512 * 512;
    let (l, _) = render_with(&mut fx, &x, &x, 512, SR, |p, i| {
        if i == at {
            if let Some(d) = pack.take() {
                assert!(p.swap_data(d).is_some());
            }
        }
    });
    let tail = rms(&l[at..at + (SR * 0.3) as usize]);
    let before = rms(&l[at - (SR * 0.1) as usize..at]);
    assert!(tail > before * 0.3, "the tail went on: {tail} vs {before}");
    assert!(click_score(&l[at - 2048..at + 8192]) < 0.25);
}

#[test]
fn another_response_rings_the_old_one_out_without_a_click() {
    let n = (SR * 3.0) as usize;
    let x = chord(SR, n);
    let v = conv_vals(4, &[]);
    let mut fx = make_conv(&v, SR, 512);
    let mut v2 = v.clone();
    v2[idx::CONV_IR] = 6.0;
    let req2 = convolve::request(&v2[..], SR, None).unwrap();
    let mut pack = Some(convolve::build(&req2, true).unwrap());
    let at = SR as usize / 512 * 512;
    let (l, r) = render_with(&mut fx, &x, &x, 512, SR, |p, i| {
        if i == at {
            if let Some(d) = pack.take() {
                assert!(p.swap_data(d).is_some());
            }
        }
    });
    assert!(bounded(&l) && bounded(&r));
    let w = at - 4096..at + (SR * 0.5) as usize;
    let alone = {
        let mut a = make_conv(&v, SR, 512);
        render_fx(&mut a, &x, &x, 512, SR).0
    };
    assert!(click_score(&l[w.clone()]) <= click_score(&alone[w]) * 1.5 + 1e-3);
    assert!(fx.tail_samples().is_some());
}

#[test]
fn convolve_rows_leave_older_values_alone() {
    // the rows came last, with defaults that change nothing in the other modes
    let first = idx::CONV_IR;
    assert!(first > idx::ROUTE0 && PARAMS[first..].iter().all(|d| d.id.starts_with("conv.")));
    let x = chord(SR, (SR * 0.5) as usize);
    for m in 0..MODE_CONVOLVE {
        let a = render_fx(&mut make(&vals(&[(idx::MODE, m as f32)]), SR), &x, &x, 256, SR);
        let mut v = vals(&[(idx::MODE, m as f32)]);
        for (i, d) in PARAMS.iter().enumerate().skip(first) {
            v[i] = d.max as f32;
        }
        let b = render_fx(&mut make(&v, SR), &x, &x, 256, SR);
        assert!(a == b, "mode {m}");
    }
}

#[test]
fn stretch_resamples_without_aliasing_or_shift() {
    let sr = 48_000.0;
    let x = sine(1000.0, sr, 4800, 0.5);
    let y = convolve::stretch(&x, 2.0);
    assert_eq!(y.len(), 9600);
    // 1 kHz stretched ×2 is 500 Hz at the same level
    let mid = &y[2000..7000];
    let z = mid.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f32;
    assert!((z / (5000.0 / sr) - 500.0).abs() < 15.0, "{}", z / (5000.0 / sr));
    assert!((rms(mid) - rms(&x[1000..3500])).abs() < 0.01);
}

/// Convolve's CPU (opt-in: `STIN_BENCH=1`, release): µs per 128-frame block at 48 kHz for a
/// 3 s and a 10 s true-stereo response (the doc's budget: 90 and 150 µs).
#[test]
#[ignore]
fn convolve_cpu_ceiling() {
    if std::env::var("STIN_BENCH").is_err() {
        return;
    }
    for (ir, budget) in [(9usize, 90.0f64), (10, 150.0)] {
        let v = conv_vals(ir, &[(idx::MIX, 50.0)]);
        let mut fx = make_conv(&v, SR, 128);
        let x = noise(1, 128, 0.3);
        let (mut l, mut r) = (x.clone(), x.clone());
        let blocks = 4000;
        let t = std::time::Instant::now();
        for b in 0..blocks {
            l.copy_from_slice(&x);
            r.copy_from_slice(&x);
            fx.process(&mut l, &mut r, &ctx(SR, b as f64 * 0.01));
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / blocks as f64;
        eprintln!("Convolve {}: {us:.1} µs per block (budget {budget})", params::IRS[ir]);
    }
}
