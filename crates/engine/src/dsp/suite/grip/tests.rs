//! Grip's tests: the suite's quality bar (table, presets, extremes, fuzz, switches, determinism,
//! block size, rates; allocation-free in `tests/suite_grip_rt.rs`), the design's named checks
//! (section 10) where they are DSP, and the Legacy flavours' bit-identical compat.

use super::models::{fet_gain, fet_ratio, model};
use super::params::*;
use super::presets::PRESETS;
use super::*;
use crate::catalog;
use crate::dsp::shared::detector::{bus_ratio, hinge, vari_mu_gain};
use crate::dsp::suite::kit::{check_table, preset_values};
use crate::dsp::suite::testkit::db as to_db;
use crate::dsp::suite::testkit::*;
use crate::model::FxKind;
use crate::processor::{ParamBlock, ProcessCtx, Processor, Sidechain};

type V = Box<[f32; N]>;

fn vals() -> V {
    kit::values_box::<N>(table())
}

fn grip(sr: f32, v: &V) -> Grip {
    let mut g = Grip::new();
    g.set_values(&v[..]);
    g.prepare(sr, 2048);
    g
}

fn run(v: &V, l: &[f32], r: &[f32], bs: usize, sr: f32) -> (Vec<f32>, Vec<f32>) {
    let mut g = grip(sr, v);
    render_fx(&mut g, l, r, bs, sr)
}

/// Renders with a sidechain key (stereo = the same signal) and optional note-ons (frame
/// offsets).
fn run_key(p: &mut dyn Processor, l: &[f32], r: &[f32], key: &[f32], notes: &[usize], bs: usize, sr: f32) -> (Vec<f32>, Vec<f32>) {
    let mut ol = l.to_vec();
    let mut or = r.to_vec();
    let mut at = 0;
    let mut offs = Vec::with_capacity(64);
    while at < ol.len() {
        let end = (at + bs).min(ol.len());
        offs.clear();
        offs.extend(notes.iter().filter(|n| **n >= at && **n < end).map(|n| (*n - at) as u32));
        p.note_ons(&offs);
        let beat = at as f64 / sr as f64 * BPM / 60.0;
        let sc = Sidechain { mono: &key[at..end], l: &key[at..end], r: &key[at..end] };
        p.process_sidechain(&mut ol[at..end], &mut or[at..end], sc, &ctx(sr, beat));
        at = end;
    }
    (ol, or)
}

fn music(sr: f32, n: usize) -> (Vec<f32>, Vec<f32>) {
    let b = beat_loop(sr, n);
    let s = sine(55.0, sr, n, 0.3);
    let t = sine(440.0, sr, n, 0.15);
    let l: Vec<f32> = (0..n).map(|i| b[i] * 0.5 + s[i] + t[i]).collect();
    let r: Vec<f32> = (0..n).map(|i| b[i] * 0.5 + s[i] - t[i] * 0.5).collect();
    (l, r)
}

/// The mode a row is heard in, and extra rows to set.
fn setup_for_row(i: usize, v: &mut V) {
    match i {
        _ if (U_THR..G_THR).contains(&i) => v[MODE] = MODE_UP as f32,
        _ if (G_THR..DS_THR).contains(&i) => v[MODE] = MODE_GATE as f32,
        _ if (DS_THR..T_ATTACK).contains(&i) => v[MODE] = MODE_DEESS as f32,
        _ if (T_ATTACK..XO).contains(&i) => v[MODE] = MODE_TRANS as f32,
        _ if (XO..LEG).contains(&i) => v[BANDS] = 5.0,
        _ if i >= LEG => {
            v[MODE] = MODE_LEGACY as f32;
            v[LEG] = if i >= L_DEESS {
                3.0
            } else if i >= L_GATE {
                2.0
            } else if i >= L_FET {
                1.0
            } else if i >= L_COMP {
                0.0
            } else {
                v[LEG]
            };
        }
        _ => {}
    }
}

// ------------------------------------------------------------------ table and presets

#[test]
fn table_is_valid_and_faces_are_in_place() {
    let t = table();
    check_table(t).unwrap();
    assert_eq!(t.len(), N);
    for (slot, row) in FACE[MODE_COMP].iter().enumerate() {
        assert_eq!(*row, slot);
    }
    for face in FACE {
        assert_eq!(face[7], MIX);
    }
    assert_eq!(t[MODE].options.map(|o| o.len()), Some(6));
    assert_eq!(t[MODEL].options.map(|o| o.len()), Some(14));
    assert_eq!(t[brow(5, B_SRC)].id, "b6.src");
    assert_eq!(t[XO].id, "xo1");
    assert_eq!(t[LEG].id, "legacy");
    // the Legacy rows are the catalog's own rows, in its order
    for (kind, at, n, pre) in [
        (FxKind::Comp, L_COMP, L_COMP_N, "comp"),
        (FxKind::Fet, L_FET, L_FET_N, "fet"),
        (FxKind::Gate, L_GATE, L_GATE_N, "gate"),
        (FxKind::Deess, L_DEESS, L_DEESS_N, "deess"),
    ] {
        let c = catalog::params(kind);
        assert_eq!(c.len(), n, "{pre}");
        for (k, d) in c.iter().enumerate() {
            let g = &t[at + k];
            assert_eq!(g.id, format!("{pre}.{}", d.id));
            assert_eq!((g.min, g.max, g.def, g.log), (d.min, d.max, d.def, d.log));
        }
    }
}

#[test]
fn presets_load_and_render_clean() {
    assert!(PRESETS.len() >= 19);
    assert!(PRESETS.iter().filter(|p| p.start_here).count() >= 19);
    let names: std::collections::HashSet<_> = PRESETS.iter().map(|p| p.name).collect();
    assert_eq!(names.len(), PRESETS.len(), "preset names are unique");
    let sr = 48_000.0;
    let n = 24_000;
    let (l, r) = music(sr, n);
    let key = beat_loop(sr, n);
    let c_in = click_score(&l[4800..]).max(click_score(&r[4800..]));
    for p in PRESETS {
        let mut v = vals();
        preset_values(table(), p, &mut v[..]).unwrap();
        let mut g = grip(sr, &v);
        let (ol, or) = run_key(&mut g, &l, &r, &key, &[], 256, sr);
        assert!(all_finite(&ol) && all_finite(&or), "{}", p.name);
        assert!(peak(&ol).max(peak(&or)) < 3.0, "{} peak {}", p.name, peak(&ol));
        let c = click_score(&ol[4800..]).max(click_score(&or[4800..]));
        assert!(c < c_in * 3.0 + 0.05, "{}: click {c} vs input {c_in}", p.name);
    }
}

#[test]
fn every_row_at_its_extremes_renders_bounded() {
    let sr = 48_000.0;
    let n = 9_600;
    let (l, r) = music(sr, n);
    for (i, x) in extremes(table()) {
        let mut v = vals();
        setup_for_row(i, &mut v);
        v[i] = x;
        let (ol, or) = run(&v, &l, &r, 512, sr);
        assert!(all_finite(&ol) && all_finite(&or), "row {} = {x}", table()[i].id);
        // Legacy runs the old code as it was (its own levels, the guard's backstop at +24 dB)
        let cap = if v[MODE] == MODE_LEGACY as f32 { 16.0 } else { 3.99 };
        assert!(peak(&ol).max(peak(&or)) <= cap, "row {} = {x}: {}", table()[i].id, peak(&ol));
    }
}

#[test]
fn random_settings_never_blow_up() {
    let sr = 48_000.0;
    let n = 2_048;
    let (l, r) = music(sr, n);
    let dc = vec![0.5f32; n];
    let sq: Vec<f32> = (0..n).map(|i| if (i / 40) % 2 == 0 { 1.0 } else { -1.0 }).collect();
    let silence = vec![0.0f32; n];
    let mut g = Lcg(99);
    let mut v = vals();
    for k in 0..2_200 {
        random_values(table(), &mut g, &mut v[..]);
        let (il, ir) = match k % 4 {
            0 => (&l, &r),
            1 => (&dc, &dc),
            2 => (&sq, &sq),
            _ => (&silence, &silence),
        };
        let (ol, or) = run(&v, il, ir, 512, sr);
        assert!(all_finite(&ol) && all_finite(&or), "set {k}");
        let cap = if v[MODE] == MODE_LEGACY as f32 { 16.0 } else { 3.99 };
        assert!(peak(&ol).max(peak(&or)) <= cap, "set {k}: mode {} peak {}", v[MODE], peak(&ol).max(peak(&or)));
        if k % 4 == 3 && v[MODE] != MODE_LEGACY as f32 {
            // silence in, silence out: nothing lifted from nothing
            assert!(peak(&ol).max(peak(&or)) < 1e-3, "set {k} made noise from silence");
        }
    }
}

#[test]
fn rows_jumping_every_block_stay_bounded() {
    let sr = 48_000.0;
    let n = 48_000;
    let (l, r) = music(sr, n);
    let key = beat_loop(sr, n);
    let mut gen = Lcg(5);
    for run_i in 0..12 {
        let mut gr = grip(sr, &vals());
        let mut ol = l.clone();
        let mut or = r.clone();
        let bs = 256;
        let mut at = 0;
        while at < n {
            let end = (at + bs).min(n);
            for _ in 0..3 {
                let row = (gen.next_u32() as usize) % N;
                gr.set_plugin_param(row as u32, gen.unit());
            }
            let sc = Sidechain { mono: &key[at..end], l: &key[at..end], r: &key[at..end] };
            gr.process_sidechain(&mut ol[at..end], &mut or[at..end], sc, &ctx(sr, at as f64 / sr as f64 * BPM / 60.0));
            at = end;
        }
        assert!(all_finite(&ol) && all_finite(&or), "run {run_i}");
        assert!(peak(&ol).max(peak(&or)) <= 16.0);
    }
}

// ------------------------------------------------------------------ switches, determinism, blocks, rates

#[test]
fn mode_switch_mid_play_does_not_click() {
    let sr = 48_000.0;
    let n = 24_000;
    let (l, r) = music(sr, n);
    let switches: Vec<(usize, f32)> = vec![
        (MODE, MODE_UP as f32),
        (MODE, MODE_GATE as f32),
        (MODE, MODE_DEESS as f32),
        (MODE, MODE_TRANS as f32),
        (MODE, MODE_LEGACY as f32),
        (BANDS, 3.0),
        (MODEL, 13.0),
        (MODEL, 6.0),
        (LOOK, 10.0),
        (CHAR, 2.0),
        (OS, 2.0),
        (STEREO, 1.0),
    ];
    let half = n / 2;
    for (row, x) in switches {
        let mut v = vals();
        v[CHAR] = if row == OS { 2.0 } else { v[CHAR] };
        let mut g = grip(sr, &v);
        let (mut ol, mut or) = (l.clone(), r.clone());
        let bs = 256;
        let mut at = 0;
        while at < n {
            let end = (at + bs).min(n);
            if at <= half && half < end {
                g.set_plugin_param(row as u32, kit::to_normalized(&table()[row], x));
            }
            g.process(&mut ol[at..end], &mut or[at..end], &ctx(sr, at as f64 / sr as f64 * BPM / 60.0));
            at = end;
        }
        // references: either setting held throughout
        let (al, _) = run(&v, &l, &r, bs, sr);
        let mut w = v.clone();
        w[row] = x;
        let (bl, _) = run(&w, &l, &r, bs, sr);
        let reference = click_score(&al[4800..]).max(click_score(&bl[4800..]));
        let c = click_score(&ol[half - 2000..half + 4000]);
        assert!(c <= reference * 1.5 + 0.01, "{} → {x}: click {c} vs {reference}", table()[row].id);
    }
}

#[test]
fn same_input_same_output() {
    let sr = 48_000.0;
    let (l, r) = music(sr, 12_000);
    for p in PRESETS.iter().take(8) {
        let mut v = vals();
        preset_values(table(), p, &mut v[..]).unwrap();
        let a = run(&v, &l, &r, 256, sr);
        let b = run(&v, &l, &r, 256, sr);
        assert_eq!(a, b, "{}", p.name);
    }
}

#[test]
fn output_does_not_depend_on_block_size() {
    let sr = 48_000.0;
    let n = 20_000;
    let (l, r) = music(sr, n);
    let mut sets: Vec<(&str, V, f32)> = Vec::new();
    let mut add = |name, f: &dyn Fn(&mut V), tol: f32| {
        let mut v = vals();
        f(&mut v);
        sets.push((name, v, tol));
    };
    add("compress", &|_| {}, 0.0);
    add("glow", &|v| v[MODEL] = 4.0, 0.0);
    add("upward", &|v| v[MODE] = 1.0, 0.0);
    add("gate", &|v| v[MODE] = 2.0, 0.0);
    add("deess", &|v| v[MODE] = 3.0, 0.0);
    add(
        "transient",
        &|v| {
            v[MODE] = 4.0;
            v[T_ATTACK] = 50.0
        },
        0.0,
    );
    add("4 bands", &|v| v[BANDS] = 3.0, 0.0);
    add(
        "valve 4x",
        &|v| {
            v[MODEL] = 6.0;
            v[OS] = 2.0;
            v[LOOK] = 5.0;
            v[AUTO_GAIN] = 1.0;
        },
        0.0,
    );
    // the playhead's per-block beat differs in the last bits: allow a hair
    add("beat", &|v| v[TRIG] = 3.0, 1e-4);
    add(
        "legacy gate",
        &|v| {
            v[MODE] = 5.0;
            v[LEG] = 2.0
        },
        0.0,
    );
    for (name, v, tol) in &sets {
        let (rl, rr) = run(v, &l, &r, 64, sr);
        for bs in BLOCKS {
            let (ol, or) = run(v, &l, &r, bs, sr);
            let d = max_diff(&ol, &rl).max(max_diff(&or, &rr));
            assert!(d <= *tol, "{name} block {bs}: {d}");
        }
    }
}

#[test]
fn every_rate_runs_and_compresses_alike() {
    // a steady 1 kHz tone at −6 dBFS into Glass (thr −18, 4:1, knee 0): 12 dB over → −9 dB
    for sr in RATES {
        let n = (sr * 0.6) as usize;
        let x = sine(1000.0, sr, n, 0.5);
        let mut v = vals();
        v[MODEL] = 0.0;
        v[KNEE] = 0.0;
        v[REL] = 50.0;
        let (ol, _) = run(&v, &x, &x, 512, sr);
        let tail = (sr * 0.2) as usize;
        let g = to_db(peak(&ol[n - tail..])) - to_db(0.5);
        assert!((g + 9.0).abs() < 0.6, "{sr}: {g}");
        for mode in 1..5 {
            let mut w = vals();
            w[MODE] = mode as f32;
            let (a, b) = run(&w, &x, &x, 512, sr);
            assert!(all_finite(&a) && all_finite(&b) && peak(&a) < 2.0);
        }
    }
}

// ------------------------------------------------------------------ static curves (grip_static_curves)

/// Steady gain (dB) of `v` on a DC level `x_db`.
fn dc_gain(v: &V, x_db: f32) -> f32 {
    let sr = 48_000.0;
    let n = 48_000;
    let a = 10f32.powf(x_db / 20.0);
    let x = vec![a; n];
    let (ol, _) = run(v, &x, &x, 512, sr);
    to_db(ol[n - 1].abs()) - x_db
}

#[test]
fn models_settle_onto_their_curves() {
    for (m, name) in MODEL_NAMES.iter().enumerate() {
        let md = model(m);
        if md.tri {
            continue;
        }
        let mut v = vals();
        v[MODEL] = m as f32;
        v[THR] = -30.0;
        v[RATIO] = 4.0;
        v[KNEE] = 0.0;
        v[CHAR] = 1.0; // Off: the curve alone
        v[ATT] = 1.0;
        v[REL] = 50.0;
        let knee = md.knee_add;
        for x in [-60.0f32, -40.0, -30.0, -20.0, -10.0, 0.0] {
            let g = dc_gain(&v, x);
            let curve = |xin: f32| match md.law {
                models::Law::Soft => hinge(xin + 30.0, 1.0 / 4.0 - 1.0, knee),
                models::Law::VariMu => vari_mu_gain(xin, -30.0, 4.0, knee),
                models::Law::Fet => fet_gain(xin, -30.0, fet_ratio(4.0), false),
                models::Law::Bus => hinge(xin + 30.0, 1.0 / bus_ratio(4.0) - 1.0, knee),
                models::Law::Blend => 0.5 * (hinge(xin + 30.0, -0.75, knee) + vari_mu_gain(xin, -30.0, 4.0, knee)),
            };
            let want = if md.feedback {
                // feedback: the detector hears the output, so g = curve(x + g)
                let mut gg = 0.0f32;
                for _ in 0..200 {
                    gg = 0.5 * gg + 0.5 * curve(x + gg);
                }
                gg
            } else {
                curve(x)
            };
            assert!((g - want).abs() < 0.2, "{name} at {x} dB: {g} vs {want}");
        }
    }
}

#[test]
fn valve_ratio_rises_with_depth_and_upward_respects_its_floor() {
    let mut v = vals();
    v[MODEL] = 6.0;
    v[TOPO] = 1.0; // feed-forward, to read the law itself
    v[CHAR] = 1.0;
    v[THR] = -40.0;
    v[KNEE] = 0.0;
    let slope = |x: f32| (dc_gain(&v, x + 1.0) - dc_gain(&v, x - 1.0)) / 2.0;
    assert!(slope(-30.0) > slope(-15.0) + 0.05 && slope(-15.0) > slope(0.0) - 0.01, "{} {} {}", slope(-30.0), slope(-15.0), slope(0.0));
    let mut u = vals();
    u[MODE] = 1.0;
    u[U_THR] = -20.0;
    u[U_LIFT] = 6.0;
    u[U_RATIO] = 10.0;
    u[U_FLOOR] = -60.0;
    u[KNEE] = 0.0;
    assert!((dc_gain(&u, -40.0) - 6.0).abs() < 0.2);
    assert!(dc_gain(&u, -80.0).abs() < 0.01);
    assert!(dc_gain(&u, -10.0).abs() < 0.01);
}

// ------------------------------------------------------------------ timing (grip_timing)

#[test]
fn attack_and_release_times_are_as_set() {
    let sr = 48_000.0;
    let n = 48_000;
    // a 20 dB step over the threshold, Glass, knee 0, 10:1
    let mut v = vals();
    v[MODEL] = 0.0;
    v[KNEE] = 0.0;
    v[RATIO] = 10.0;
    v[THR] = -30.0;
    v[ATT] = 10.0;
    v[REL] = 100.0;
    v[CHAR] = 1.0;
    let lo = 10f32.powf(-40.0 / 20.0);
    let hi = 10f32.powf(-10.0 / 20.0);
    let x: Vec<f32> = (0..n).map(|i| if (12_000..30_000).contains(&i) { hi } else { lo }).collect();
    let (ol, _) = run(&v, &x, &x, 128, sr);
    let g: Vec<f32> = ol.iter().zip(&x).map(|(o, i)| to_db(o.abs()) - to_db(*i)).collect();
    let full = g[29_999];
    // time to 63 % of the final reduction
    let t_att = (12_000..30_000).find(|&i| g[i] <= 0.632 * full).unwrap() - 12_000;
    let want = (0.010 * sr) as usize;
    assert!((t_att as f32 - want as f32).abs() < 0.1 * want as f32, "attack {t_att} vs {want}");
    let t_rel = (30_000..n).find(|&i| g[i] >= 0.368 * full).unwrap() - 30_000;
    let want = (0.100 * sr) as usize;
    assert!((t_rel as f32 - want as f32).abs() < 0.1 * want as f32, "release {t_rel} vs {want}");
}

#[test]
fn release_to_the_beat_lands_on_the_grid() {
    for bpm in [124.0f64, 140.0] {
        let sr = 48_000.0;
        let n = 48_000;
        let grid = (0.5 * 60.0 / bpm * sr as f64) as usize; // 1/8
        let mut v = vals();
        v[MODEL] = 0.0;
        v[KNEE] = 0.0;
        v[THR] = -30.0;
        v[RATIO] = 10.0;
        v[ATT] = 0.5;
        v[REL_BEAT] = 2.0;
        v[CHAR] = 1.0;
        let hit_end = 10_000;
        let x: Vec<f32> = (0..n).map(|i| if (5_000..hit_end).contains(&i) { 0.5 } else { 0.01 }).collect();
        let mut g = grip(sr, &v);
        let mut ol = x.clone();
        let mut or = x.clone();
        let bs = 128;
        let mut at = 0;
        while at < n {
            let end = (at + bs).min(n);
            let c = ProcessCtx { sample_rate: sr, bpm, beat: at as f64 / sr as f64 * bpm / 60.0, playing: true };
            g.process(&mut ol[at..end], &mut or[at..end], &c);
            at = end;
        }
        let gain = |i: usize| to_db(ol[i].abs()) - to_db(x[i]);
        // back within 0.2 dB one grid after the hit ends (within a block), still working halfway
        assert!(gain(hit_end + grid + bs) > -0.2, "{bpm}: {}", gain(hit_end + grid + bs));
        assert!(gain(hit_end + grid / 4) < -2.0, "{bpm}: {}", gain(hit_end + grid / 4));
    }
}

// ------------------------------------------------------------------ sidechain (grip_sidechain)

fn bass(sr: f32, n: usize) -> Vec<f32> {
    sine(55.0, sr, n, 0.5)
}

/// Reduction (dB) of the bass around `at` (rms over 10 ms after it) against the bass alone.
fn duck_at(out: &[f32], inp: &[f32], at: usize, sr: f32) -> f32 {
    let w = (0.010 * sr) as usize;
    to_db(rms(&out[at..at + w])) - to_db(rms(&inp[at..at + w]))
}

#[test]
fn key_notes_and_beat_each_duck_the_bass() {
    let sr = 48_000.0;
    let n = 48_000;
    let b = bass(sr, n);
    let spb = (60.0 / BPM * sr as f64) as usize;
    let mut base = vals();
    base[MODEL] = 0.0;
    base[THR] = -30.0;
    base[RATIO] = 20.0;
    base[ATT] = 0.2;
    base[REL] = 60.0;
    base[KNEE] = 0.0;
    base[CHAR] = 1.0;
    // Key: kick bursts on each beat
    let key: Vec<f32> = (0..n).map(|i| if i % spb < 2000 { 0.9 * (i as f32 * 0.02).sin().signum() } else { 0.0 }).collect();
    let mut v = base.clone();
    v[TRIG] = TRIG_KEY as f32;
    let mut g = grip(sr, &v);
    let (ol, _) = run_key(&mut g, &b, &b, &key, &[], 256, sr);
    assert!(duck_at(&ol, &b, spb + 200, sr) < -10.0, "key {}", duck_at(&ol, &b, spb + 200, sr));
    assert!(duck_at(&ol, &b, spb + spb - 1200, sr) > -1.0, "key recovers");
    // Notes
    let mut v = base.clone();
    v[TRIG] = TRIG_NOTES as f32;
    v[NOTE_LEN] = 40.0;
    let notes: Vec<usize> = (0..4).map(|k| k * spb + 100).collect();
    let silent = vec![0.0f32; n];
    let mut g = grip(sr, &v);
    let (ol, _) = run_key(&mut g, &b, &b, &silent, &notes, 256, sr);
    assert!(duck_at(&ol, &b, spb + 300, sr) < -10.0, "notes {}", duck_at(&ol, &b, spb + 300, sr));
    assert!(duck_at(&ol, &b, spb + spb - 1500, sr) > -1.0, "notes recover");
    // Beat (no key at all)
    let mut v = base.clone();
    v[TRIG] = TRIG_BEAT as f32;
    let (ol, _) = run(&v, &b, &b, 256, sr);
    assert!(duck_at(&ol, &b, spb + 200, sr) < -10.0, "beat {}", duck_at(&ol, &b, spb + 200, sr));
    assert!(duck_at(&ol, &b, spb + spb - 1000, sr) > -1.0, "beat recovers {}", duck_at(&ol, &b, spb + spb - 1000, sr));
}

#[test]
fn sidechain_eq_removes_a_low_key() {
    let sr = 48_000.0;
    let n = 48_000;
    let b = bass(sr, n);
    let key = sine(50.0, sr, n, 0.5);
    let mut v = vals();
    v[TRIG] = TRIG_KEY as f32;
    v[MODEL] = 0.0;
    v[THR] = -18.0;
    v[KNEE] = 0.0;
    v[CHAR] = 1.0;
    let mut g = grip(sr, &v);
    let (ol, _) = run_key(&mut g, &b, &b, &key, &[], 256, sr);
    let without = duck_at(&ol, &b, n - 2000, sr);
    v[SC_HP] = 120.0;
    let mut g = grip(sr, &v);
    let (ol, _) = run_key(&mut g, &b, &b, &key, &[], 256, sr);
    let with = duck_at(&ol, &b, n - 2000, sr);
    assert!(without < -6.0 && with > -0.5, "{without} {with}");
}

// ------------------------------------------------------------------ gate (grip_gate)

#[test]
fn gate_hysteresis_look_ahead_and_duck() {
    let sr = 48_000.0;
    let n = 48_000;
    // a decaying tom with a wobble that crosses the threshold several times on the way down
    let tom: Vec<f32> = (0..n)
        .map(|i| {
            let t = (i % 24_000) as f32 / sr;
            let env = (-t * 6.0).exp() * (1.0 + 0.25 * (t * 70.0).sin());
            0.8 * env * (std::f32::consts::TAU * 90.0 * t).sin()
        })
        .collect();
    let transitions = |hyst: f32| {
        let mut v = vals();
        v[MODE] = 2.0;
        v[G_CHAR] = 1.0;
        v[G_THR] = -24.0;
        v[G_HYST] = hyst;
        v[G_HOLD] = 0.0;
        v[G_ATT] = 0.1;
        v[G_REL] = 5.0;
        let mut g = grip(sr, &v);
        let mut out = tom.clone();
        let mut o2 = tom.clone();
        let mut count = 0;
        let mut was = false;
        let mut at = 0;
        while at < n {
            let end = (at + 64).min(n);
            g.process(&mut out[at..end], &mut o2[at..end], &ctx(sr, 0.0));
            let open = g.gain_reduction_db() > -10.0;
            if open != was {
                count += 1;
                was = open;
            }
            at = end;
        }
        count
    };
    let chatter = transitions(0.0);
    let calm = transitions(6.0);
    assert!(calm <= 4 && calm < chatter, "with hysteresis {calm}, without {chatter}");

    // look-ahead: the gate is open when the (delayed) hit arrives
    let mut v = vals();
    v[MODE] = 2.0;
    v[G_THR] = -30.0;
    v[G_RANGE] = 60.0;
    v[G_ATT] = 1.0;
    v[LOOK] = 5.0;
    let x: Vec<f32> = (0..n).map(|i| if i >= 20_000 { 0.5 * (i as f32 * 0.05).sin() } else { 0.0 }).collect();
    let mut g = grip(sr, &v);
    let lat = g.latency_samples();
    assert_eq!(lat, (0.005 * sr) as usize);
    let (ol, _) = render_fx(&mut g, &x, &x, 128, sr);
    let at = 20_000 + lat;
    let w = 48;
    assert!(to_db(rms(&ol[at..at + w])) > to_db(rms(&x[20_000..20_000 + w])) - 1.0);

    // Duck mirrors: loud key turns the signal down by the range
    let mut v = vals();
    v[MODE] = 2.0;
    v[G_CHAR] = 6.0;
    v[TRIG] = TRIG_KEY as f32;
    v[G_THR] = -30.0;
    v[G_RANGE] = 12.0;
    v[G_REL] = 50.0;
    let b = bass(sr, n);
    let key: Vec<f32> = (0..n).map(|i| if i < 24_000 { 0.5 } else { 0.0 }).collect();
    let mut g = grip(sr, &v);
    let (ol, _) = run_key(&mut g, &b, &b, &key, &[], 256, sr);
    let d_on = duck_at(&ol, &b, 20_000, sr);
    let d_off = duck_at(&ol, &b, 45_000, sr);
    assert!((d_on + 12.0).abs() < 0.5 && d_off.abs() < 0.3, "{d_on} {d_off}");
}

// ------------------------------------------------------------------ de-ess (grip_deess)

/// A synthetic singer: a sung vowel (220 Hz, harmonics falling off to 3 kHz) with "s" bursts
/// (noise above 5 kHz) between 0.25–0.35 s and 0.75–0.85 s. Returns (mix, vowel, s).
fn singer(sr: f32, n: usize) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let mut vowel = vec![0.0f32; n];
    for h in 1..14 {
        let a = 0.25 / h as f32;
        for (i, v) in vowel.iter_mut().enumerate() {
            *v += a * (std::f32::consts::TAU * 220.0 * h as f32 * i as f32 / sr).sin();
        }
    }
    let mut hp = crate::dsp::shared::bands::Bq::new(crate::dsp::shared::bands::Ft::Highpass, 5000.0, 0.707, 0.0, sr as f64);
    let mut hp2 = crate::dsp::shared::bands::Bq::new(crate::dsp::shared::bands::Ft::Highpass, 5000.0, 0.707, 0.0, sr as f64);
    let nz = noise(3, n, 1.0);
    let s: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / sr;
            let on = (0.25..0.35).contains(&t) || (0.75..0.85).contains(&t);
            let y = hp2.tick(hp.tick(nz[i] as f64)) as f32 * 0.6;
            if on {
                y
            } else {
                0.0
            }
        })
        .collect();
    let mix = (0..n).map(|i| vowel[i] + s[i]).collect();
    (mix, vowel, s)
}

#[test]
fn deesser_takes_the_s_and_leaves_the_vowel() {
    let sr = 48_000.0;
    let n = 48_000;
    let (x, vowel, s) = singer(sr, n);
    for band in [0.0f32, 1.0] {
        let mut v = vals();
        v[MODE] = 3.0;
        v[DS_BAND] = band;
        v[DS_THR] = -40.0;
        v[DS_RANGE] = 18.0;
        // the split sits under the "s" band (its noise starts rolling in from about 4 kHz)
        v[DS_FREQ] = 4000.0;
        v[DS_LOOK] = 0.0;
        let (ol, _) = run(&v, &x, &x, 256, sr);
        // energy in the s windows (output vs input), and in a vowel-only window
        let sw = (0.27 * sr) as usize..(0.33 * sr) as usize;
        let vw = (0.6 * sr) as usize..(0.74 * sr) as usize;
        // sibilant energy: what lies above 5 kHz (the vowel has nothing there)
        let hp = |y: &[f32]| {
            let mut a = crate::dsp::shared::bands::Bq::new(crate::dsp::shared::bands::Ft::Highpass, 5000.0, 0.707, 0.0, sr as f64);
            let mut b = a;
            y.iter().map(|s| b.tick(a.tick(*s as f64)) as f32).collect::<Vec<f32>>()
        };
        let ds = to_db(rms(&hp(&ol)[sw.clone()])) - to_db(rms(&hp(&x)[sw.clone()]));
        let dv = to_db(rms(&ol[vw.clone()])) - to_db(rms(&x[vw.clone()]));
        assert!(ds < -6.0, "band {band}: s only {ds} dB");
        assert!(dv.abs() < 0.5, "band {band}: vowel moved {dv} dB");
        let _ = (&vowel, &s);
    }
    // Highs: with nothing to take, it sums back to the input
    let mut v = vals();
    v[MODE] = 3.0;
    v[DS_LOOK] = 0.0;
    v[DS_THR] = 0.0;
    let mut g = grip(sr, &v);
    let lat = g.latency_samples();
    assert_eq!(lat, DeEss::fir_latency(sr));
    let (ol, _) = render_fx(&mut g, &vowel, &vowel, 256, sr);
    assert!(max_diff(&ol[lat..], &vowel[..n - lat]) < 1e-5);
    // during reduction, a tone well below the frequency is left within −80 dB
    let low = sine(150.0, sr, n, 0.5);
    let xs: Vec<f32> = (0..n).map(|i| low[i] + s[i] * 3.0).collect();
    let mut v = vals();
    v[MODE] = 3.0;
    v[DS_LOOK] = 0.0;
    v[DS_DETECT] = 1.0;
    v[DS_THR] = -40.0;
    v[DS_RANGE] = 24.0;
    v[DS_FREQ] = 6000.0;
    let mut g = grip(sr, &v);
    let lat = g.latency_samples();
    let (ol, _) = render_fx(&mut g, &xs, &xs, 256, sr);
    let ol: Vec<f32> = (0..n).map(|i| if i + lat < n { ol[i + lat] } else { 0.0 }).collect();
    let mut lp = crate::dsp::shared::bands::Bq::new(crate::dsp::shared::bands::Ft::Lowpass, 400.0, 0.707, 0.0, sr as f64);
    let mut lp2 = lp;
    let d: Vec<f32> = (0..n).map(|i| ol[i] - xs[i]).collect();
    let dl: Vec<f32> = d.iter().map(|x| lp.tick(*x as f64) as f32).collect();
    let dl: Vec<f32> = dl.iter().map(|x| lp2.tick(*x as f64) as f32).collect();
    let sw = (0.27 * sr) as usize..(0.33 * sr) as usize;
    let err = to_db(rms(&dl[sw.clone()])) - to_db(rms(&low[sw]));
    assert!(err < -80.0, "low tone disturbed: {err} dB");
}

// ------------------------------------------------------------------ transient (grip_transient)

#[test]
fn transient_shapes_onsets_and_is_a_wire_at_zero() {
    let sr = 48_000.0;
    let n = 48_000;
    let x = beat_loop(sr, n);
    let mut v = vals();
    v[MODE] = 4.0;
    // 0 attack, 0 sustain: a wire
    let (ol, or) = run(&v, &x, &x, 256, sr);
    assert_eq!(ol, x);
    assert_eq!(or, x);
    // +attack raises the onset crest factor
    v[T_ATTACK] = 80.0;
    v[T_GUARD] = 0.0;
    let (ol, _) = run(&v, &x, &x, 256, sr);
    let spb = (60.0 / BPM * sr as f64) as usize;
    let crest = |y: &[f32]| {
        let seg = &y[spb..spb + 4800];
        to_db(peak(&seg[..480])) - to_db(rms(seg))
    };
    assert!(crest(&ol) > crest(&x) + 1.5, "{} vs {}", crest(&ol), crest(&x));
    // −sustain shortens the tail
    v[T_ATTACK] = 0.0;
    v[T_SUSTAIN] = -80.0;
    let (ol, _) = run(&v, &x, &x, 256, sr);
    let tail = |y: &[f32]| rms(&y[spb + 4000..spb + 9000]);
    assert!(to_db(tail(&ol)) < to_db(tail(&x)) - 3.0);
}

// ------------------------------------------------------------------ bands (grip_bands_flat)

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

#[test]
fn idle_bands_sum_flat_and_dynamic_phase_is_the_input() {
    let sr = 48_000.0;
    let n = 16_384;
    let mut imp = vec![0.0f32; n];
    imp[0] = 0.25;
    for bands in 1..=6 {
        for phase in [0.0f32, 1.0] {
            let mut v = vals();
            v[BANDS] = (bands - 1) as f32;
            v[PHASE] = phase;
            v[THR] = 0.0; // nothing reaches it: zero reduction
            v[SLOPE] = 3.0;
            let (ol, _) = run(&v, &imp, &imp, 256, sr);
            for f in [30.0f32, 100.0, 450.0, 1000.0, 3000.0, 9000.0, 15000.0] {
                let d = dft_db(&ol, f, sr) - dft_db(&imp, f, sr);
                assert!(d.abs() < 0.05, "{bands} bands, phase {phase}, {f} Hz: {d}");
            }
            if phase == 1.0 {
                // dynamic phase: idle bands give back the input itself
                assert!(max_diff(&ol, &imp) < 1e-6, "{bands}");
            }
        }
    }
}

#[test]
fn bands_compress_only_where_the_energy_is() {
    let sr = 48_000.0;
    let n = 48_000;
    let lo = sine(60.0, sr, n, 0.7);
    let hi = sine(5000.0, sr, n, 0.05);
    let x: Vec<f32> = (0..n).map(|i| lo[i] + hi[i]).collect();
    let mut v = vals();
    v[BANDS] = 1.0;
    v[XO] = 400.0;
    v[THR] = -20.0;
    v[MODEL] = 0.0;
    v[KNEE] = 0.0;
    let (ol, _) = run(&v, &x, &x, 256, sr);
    let tail = n - 9600..n;
    // the low band is turned down, the quiet high band is left alone
    let mut lp = crate::dsp::shared::bands::Bq::new(crate::dsp::shared::bands::Ft::Highpass, 2000.0, 0.707, 0.0, sr as f64);
    let hp_out: Vec<f32> = ol.iter().map(|s| lp.tick(*s as f64) as f32).collect();
    let mut lp2 = crate::dsp::shared::bands::Bq::new(crate::dsp::shared::bands::Ft::Highpass, 2000.0, 0.707, 0.0, sr as f64);
    let hp_in: Vec<f32> = x.iter().map(|s| lp2.tick(*s as f64) as f32).collect();
    let dh = to_db(rms(&hp_out[tail.clone()])) - to_db(rms(&hp_in[tail.clone()]));
    let dt = to_db(rms(&ol[tail.clone()])) - to_db(rms(&x[tail]));
    assert!(dh.abs() < 0.3 && dt < -6.0, "high {dh}, total {dt}");
}

// ------------------------------------------------------------------ stereo, latency, auto gain

#[test]
fn mid_only_leaves_the_side_alone() {
    let sr = 48_000.0;
    let n = 24_000;
    let m = sine(200.0, sr, n, 0.6);
    let s = sine(700.0, sr, n, 0.1);
    let l: Vec<f32> = (0..n).map(|i| m[i] + s[i]).collect();
    let r: Vec<f32> = (0..n).map(|i| m[i] - s[i]).collect();
    let mut v = vals();
    v[STEREO] = 1.0;
    v[THR] = -30.0;
    let (ol, or) = run(&v, &l, &r, 256, sr);
    let side: Vec<f32> = (0..n).map(|i| 0.5 * (ol[i] - or[i])).collect();
    let mid: Vec<f32> = (0..n).map(|i| 0.5 * (ol[i] + or[i])).collect();
    assert!(max_diff(&side[1000..], &s[1000..]) < 1e-5);
    assert!(to_db(rms(&mid[12_000..])) < to_db(rms(&m[12_000..])) - 6.0);
}

#[test]
fn reported_latency_aligns_wet_and_dry() {
    let sr = 48_000.0;
    let n = 8_192;
    let x = noise(11, n, 0.02);
    let mut imp = vec![0.0f32; n];
    imp[100] = 0.02;
    for (look, os, ch) in [(5.0f32, 0.0f32, 1.0f32), (0.0, 2.0, 2.0), (10.0, 3.0, 2.0), (3.0, 4.0, 2.0)] {
        let mut v = vals();
        v[LOOK] = look;
        v[OS] = os;
        v[CHAR] = ch;
        v[DRIVE] = 0.0;
        v[THR] = 0.0;
        let g = grip(sr, &v);
        let lat = g.latency_samples();
        // the impulse comes out at the reported latency (dry and wet alike)
        for mix in [0.0f32, 100.0] {
            v[MIX] = mix;
            let (ol, _) = run(&v, &imp, &imp, 256, sr);
            let at = (0..n).max_by(|a, b| ol[*a].abs().total_cmp(&ol[*b].abs())).unwrap();
            assert!((at as i64 - (100 + lat) as i64).abs() <= 1, "look {look}, os {os}, mix {mix}: peak at {at}, latency {lat}");
        }
        // half dry, half wet, nothing done: the same as all dry (no comb)
        v[MIX] = 0.0;
        let (dl, _) = run(&v, &x, &x, 256, sr);
        v[MIX] = 50.0;
        let (ml, _) = run(&v, &x, &x, 256, sr);
        let d = max_diff(&dl[200..], &ml[200..]);
        assert!(d < 0.02 * peak(&x), "look {look}, os {os}: diff {d}");
        if os == 0.0 {
            assert!(max_diff(&ml[lat..], &x[..n - lat]) < 1e-6);
        }
    }
}

#[test]
fn auto_gain_matches_loudness_and_never_jumps() {
    let sr = 48_000.0;
    let n = (sr * 8.0) as usize;
    // 4 s of loud music, 2 s of near silence (a breakdown), 2 s of music again
    let (l, _) = music(sr, n);
    let x: Vec<f32> = (0..n).map(|i| if (4 * 48_000..6 * 48_000).contains(&i) { l[i] * 0.001 } else { l[i] }).collect();
    let mut v = vals();
    v[THR] = -30.0;
    v[RATIO] = 4.0;
    v[AUTO_GAIN] = 1.0;
    let mut g = grip(sr, &v);
    let mut ol = x.clone();
    let mut or = x.clone();
    let mut makeup = Vec::new();
    let mut at = 0;
    while at < n {
        let end = (at + 480).min(n);
        g.process(&mut ol[at..end], &mut or[at..end], &ctx(sr, 0.0));
        let mut m = [0.0f32; METERS];
        g.meters(&mut m);
        makeup.push(m[4]);
        at = end;
    }
    // per 10 ms block, never more than 6 dB/s
    for w in makeup.windows(2) {
        assert!((w[1] - w[0]).abs() <= 0.061, "{} → {}", w[0], w[1]);
    }
    // it found the level by 4 s, held through the breakdown
    let at4 = makeup[399];
    assert!(at4 > 3.0, "makeup {at4}");
    assert!((makeup[590] - at4).abs() < 1.0, "breakdown moved it: {} vs {at4}", makeup[590]);
    let loud_in = to_db(rms(&x[3 * 48_000..4 * 48_000]));
    let loud_out = to_db(rms(&ol[3 * 48_000..4 * 48_000]));
    assert!((loud_out - loud_in).abs() < 2.0, "in {loud_in}, out {loud_out}");
}

// ------------------------------------------------------------------ legacy (grip_legacy_bit_identical)

/// The old processor for `kind`, with values `p` (catalog order) pushed as the engine does.
fn old_proc(kind: FxKind, p: &[f32], sr: f32) -> Box<dyn Processor> {
    let mut b = crate::dsp::create(kind).unwrap();
    b.prepare(sr, 2048);
    let mut pb = ParamBlock::default();
    pb.values[..p.len()].copy_from_slice(p);
    b.set_params(&pb);
    b
}

#[test]
fn legacy_flavours_are_bit_identical_to_the_old_effects() {
    // (flavour, kind, parameter sets in catalog order)
    let sets: Vec<(usize, FxKind, Vec<Vec<f32>>)> = vec![
        (
            0,
            FxKind::Comp,
            vec![
                vec![-18.0, 4.0, 10.0, 150.0, 0.0, 0.0],
                vec![-30.0, 12.0, 0.5, 60.0, 12.0, 0.0],
                vec![-20.0, 3.0, 5.0, 120.0, 4.0, 1.0],
                vec![-35.0, 20.0, 0.1, 1000.0, 24.0, 1.0],
            ],
        ),
        (
            1,
            FxKind::Fet,
            (0..5)
                .map(|r| vec![8.0 + 3.0 * r as f32, -2.0 - r as f32, r as f32, 400.0 - 60.0 * r as f32, 250.0, 100.0 - 10.0 * r as f32])
                .collect(),
        ),
        (
            2,
            FxKind::Gate,
            vec![
                vec![-40.0, 4.0, 100.0, -80.0, 1.0, 40.0, 120.0, 0.0, 0.0, 20.0, 20000.0, 0.0, 0.0],
                vec![-30.0, 6.0, 4.0, -40.0, 0.5, 10.0, 300.0, 3.0, 1.0, 100.0, 8000.0, 1.0, 0.0],
                vec![-50.0, 2.0, 100.0, -60.0, 5.0, 100.0, 80.0, 4.0, 0.0, 60.0, 12000.0, 0.0, 1.0],
            ],
        ),
        (
            3,
            FxKind::Deess,
            vec![
                vec![-32.0, 8.0, 6000.0, 0.0, 5.0, 0.0, 0.0],
                vec![-30.0, 6.0, 7000.0, 1.0, 8.0, 0.0, 1.0],
                vec![-36.0, 12.0, 5000.0, 0.0, 0.0, 1.0, 0.0],
            ],
        ),
    ];
    let mut checked = 0;
    for sr in [44_100.0f32, 96_000.0] {
        let n = (sr * 0.5) as usize;
        let (x, _, _) = singer(sr, n);
        let (ml, mr) = music(sr, n);
        let l: Vec<f32> = (0..n).map(|i| ml[i] + x[i] * 0.5).collect();
        let r: Vec<f32> = (0..n).map(|i| mr[i] + x[i] * 0.4).collect();
        let key = beat_loop(sr, n);
        for (flavour, kind, ps) in &sets {
            for p in ps {
                for bs in [64usize, 333, 1024] {
                    for keyed in [false, true] {
                        let mut old = old_proc(*kind, p, sr);
                        let mut v = vals();
                        v[MODE] = MODE_LEGACY as f32;
                        v[LEG] = *flavour as f32;
                        let (at, cnt) = legacy_rows(*flavour);
                        v[at..at + cnt].copy_from_slice(p);
                        let mut g = grip(sr, &v);
                        assert_eq!(g.latency_samples(), {
                            let mut f = catalog::new_fx(1, *kind, 128.0);
                            for (k, d) in catalog::params(*kind).iter().enumerate() {
                                f.params.insert(d.id.to_string(), p[k] as f64);
                            }
                            catalog::latency(&f, sr)
                        });
                        let (a, b) = if keyed {
                            (run_key(old.as_mut(), &l, &r, &key, &[], bs, sr), run_key(&mut g, &l, &r, &key, &[], bs, sr))
                        } else {
                            (render_fx(old.as_mut(), &l, &r, bs, sr), render_fx(&mut g, &l, &r, bs, sr))
                        };
                        assert!(a.0 == b.0 && a.1 == b.1, "{kind:?} {p:?} at {sr}, block {bs}, keyed {keyed}");
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked >= 180);
}

#[test]
fn plain_words_say_what_happens() {
    let mut m = [0.0f32; METERS];
    assert_eq!(plain_words(&m), "Not touching it");
    m[0] = -6.0;
    m[13] = -2.0;
    assert_eq!(plain_words(&m), "Squeezing 6 dB on the loudest hits, 2.0 dB on average");
    m[0] = 4.0;
    assert_eq!(plain_words(&m), "Lifting 4 dB");
}

#[test]
fn beat_ring_records_reduction_on_the_beat() {
    let sr = 48_000.0;
    let n = (sr * 4.0) as usize;
    let x = beat_loop(sr, n);
    let mut v = vals();
    v[THR] = -30.0;
    let mut g = grip(sr, &v);
    let _ = render_fx(&mut g, &x, &x, 256, sr);
    let ring = g.ring();
    // cells on the beat (every 16th cell) reduce more than the cells just before the next beat
    let on: f32 = (0..16).map(|k| ring[k * 16 + 1][1]).sum::<f32>() / 16.0;
    let off: f32 = (0..16).map(|k| ring[k * 16 + 12][1]).sum::<f32>() / 16.0;
    assert!(on < off - 3.0, "on {on}, off {off}");
}

#[test]
fn match_the_vibe_lands_the_average_reduction() {
    let sr = 48_000.0;
    let n = (sr * 16.0) as usize; // 8 bars at 128 BPM is 15 s
    let (l, r) = music(sr, n);
    for (role, want) in [(vibe::Role::Bus, 2.0f32), (vibe::Role::Vocal, 4.0)] {
        let mut g = grip(sr, &vals());
        g.vibe_start();
        let _ = render_fx(&mut g, &l, &r, 512, sr);
        let heard = *g.vibe_heard();
        assert!(heard.done);
        let mut v = vals();
        for (row, x) in vibe::suggest(&heard, role) {
            v[row] = x;
        }
        v[CHAR] = 1.0;
        // the average reduction the picked settings give on the same music
        let mut g = grip(sr, &v);
        let mut ol = l.clone();
        let mut or = r.clone();
        let mut sum = 0.0f64;
        let mut cnt = 0;
        let mut at = 0;
        while at < n {
            let end = (at + 480).min(n);
            g.process(&mut ol[at..end], &mut or[at..end], &ctx(sr, at as f64 / sr as f64 * BPM / 60.0));
            if at > 48_000 {
                let mut m = [0.0f32; METERS];
                g.meters(&mut m);
                sum += m[0] as f64;
                cnt += 1;
            }
            at = end;
        }
        let avg = -(sum / cnt as f64) as f32;
        assert!((avg - want).abs() < 1.5, "{role:?}: average reduction {avg} dB, wanted {want}");
    }
}

/// One timing case: name, the setting it applies, its budget in µs per 128-sample block.
type CpuCase<'a> = (&'a str, &'a dyn Fn(&mut V), f64);

#[test]
#[ignore = "timing benchmark: run on the MacBook with --ignored (shared CI machines are too noisy)"]
fn cpu_stays_within_a_generous_multiple_of_the_budget() {
    // the design's budgets (48 kHz, 128-sample blocks, one Apple Silicon core) checked at 4×,
    // so a shared, slower test machine does not flake; prints the measured figures
    let sr = 48_000.0;
    let n = 48_000;
    let (l, r) = music(sr, n);
    let cases: [CpuCase; 6] = [
        ("compress", &|_| {}, 6.0),
        (
            "compress + character 4x",
            &|v| {
                v[CHAR] = 2.0;
                v[OS] = 2.0
            },
            30.0,
        ),
        (
            "gate, look-ahead 10 ms",
            &|v| {
                v[MODE] = 2.0;
                v[LOOK] = 10.0
            },
            6.0,
        ),
        ("de-ess highs", &|v| v[MODE] = 3.0, 35.0),
        ("transient", &|v| v[MODE] = 4.0, 5.0),
        ("6 bands", &|v| v[BANDS] = 5.0, 70.0),
    ];
    for (name, f, budget) in cases {
        let mut v = vals();
        f(&mut v);
        let mut g = grip(sr, &v);
        let (mut a, mut b) = (l.clone(), r.clone());
        let t = std::time::Instant::now();
        let mut at = 0;
        while at < n {
            let end = (at + 128).min(n);
            g.process(&mut a[at..end], &mut b[at..end], &ctx(sr, 0.0));
            at = end;
        }
        let per_block = t.elapsed().as_secs_f64() * 1e6 / (n as f64 / 128.0);
        println!("cpu {name}: {per_block:.1} µs per 128-sample block (budget {budget} µs)");
        assert!(per_block < budget * 4.0, "{name}: {per_block} µs");
    }
}
