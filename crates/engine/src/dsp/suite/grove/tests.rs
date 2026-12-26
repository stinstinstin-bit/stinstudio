use super::macros::{haze_values, pump_gain, pump_tables, swell_values, Haze, Swell};
use super::morph::{morph_into, roll, variation, variation_morph, MorphSet, Variation};
use super::params::*;
use super::presets::PRESETS;
use super::sampler::{Basic, LayerSampler, PlaySpec};
use super::voice::field_gains;
use super::*;
use crate::dsp::suite::expanse::{params as xp, Expanse};
use crate::dsp::suite::forge::{params as fp, Forge};
use crate::dsp::suite::testkit::*;
use crate::model::FxKind;
use crate::processor::{InstMsg, ParamBlock, ProcessCtx, Processor, MAX_PARAMS};

fn preset(name: &str) -> Box<[f32; COUNT]> {
    let p = PRESETS.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("{name}"));
    let mut v = Box::new([0.0f32; COUNT]);
    kit::preset_values(table(), p, &mut v[..]).unwrap();
    v
}

fn grove(v: &[f32], sr: f32, block: usize) -> Grove {
    let mut g = Grove::new();
    g.set_values(v);
    g.prepare(sr, block);
    g
}

/// A chord (C3 G3 E4 by default), held `hold` s, then released; `frames` in all.
fn chord(keys: &[u8], sr: f32, hold: f32) -> Vec<(usize, InstMsg)> {
    let mut e = vec![];
    for (k, &key) in keys.iter().enumerate() {
        e.push((k * 7, note_on(key, 0.8, k as i32 + 1)));
        e.push(((hold * sr) as usize, note_off(key, k as i32 + 1)));
    }
    e
}

fn play(g: &mut Grove, ev: &[(usize, InstMsg)], frames: usize, bs: usize, sr: f32) -> (Vec<f32>, Vec<f32>) {
    render_inst(g, ev, frames, bs, sr)
}

fn chord_signal(sr: f32, n: usize) -> Vec<f32> {
    let c = sine(130.81, sr, n, 0.2);
    let e = sine(164.81, sr, n, 0.15);
    let g = sine(196.0, sr, n, 0.15);
    (0..n).map(|i| c[i] + e[i] + g[i]).collect()
}

const C3G3E4: [u8; 3] = [48, 55, 64];

#[test]
fn table_matches_its_enums() {
    let t = table();
    kit::check_table(t).unwrap();
    assert_eq!(t.len(), COUNT);
    let face = ["field_x", "field_y", "tone", "shape", "haze", "swell", "pump", "drift"];
    for (i, id) in face.iter().enumerate() {
        assert_eq!(t[i].id, *id);
    }
    assert_eq!(t[r(R::Mode)].id, "mode");
    assert_eq!(t[r(R::Out)].id, "out");
    assert_eq!(t[r(R::M7Amt)].id, "m8_amt");
    assert_eq!(t[r(R::AiLevel)].id, "ai_level");
    assert_eq!(t[l(0, L::Kind)].id, "a_kind");
    assert_eq!(t[l(3, L::GWidth)].id, "d_gwidth");
    assert_eq!(t[l(2, L::Src)].options.unwrap().len(), found::FOUND.len());
}

#[test]
fn every_preset_loads_and_plays_clean() {
    let sr = SR;
    let x = chord_signal(sr, (1.5 * sr) as usize);
    for p in PRESETS {
        let mut v = [0.0f32; COUNT];
        kit::preset_values(table(), p, &mut v).unwrap();
        let mut g = grove(&v, sr, 256);
        let audio_in = choice(v[r(R::Mode)], 3) == MODE_AUDIO_IN;
        let (l, rr) = if audio_in {
            render_fx(&mut g, &x, &x, 256, sr)
        } else {
            // six notes: the chord test of the doc (≤ −1 dBFS)
            play(&mut g, &chord(&[48, 55, 60, 64, 67, 71], sr, 1.0), (1.6 * sr) as usize, 256, sr)
        };
        assert!(all_finite(&l) && all_finite(&rr), "{}", p.name);
        let pk = peak(&l).max(peak(&rr));
        if audio_in {
            // level-matched to the input like Bloom (within ±4 dB), under the safety
            let d = db(rms(&l[(0.5 * sr) as usize..]) / rms(&x[(0.5 * sr) as usize..]));
            assert!(d.abs() < 4.0 && pk <= 1.0, "{}: {d:.1} dB vs the input, peak {pk}", p.name);
        } else {
            assert!(pk <= 0.8913, "{}: peak {pk}", p.name);
        }
        let lvl = rms(&l[..(1.0 * sr) as usize]);
        assert!(lvl > 3e-3, "{}: too quiet ({})", p.name, db(lvl));
        assert!(click_score(&l) < 0.5, "{}: click {}", p.name, click_score(&l));
        assert_eq!(g.guard.faults, 0, "{}", p.name);
    }
}

#[test]
fn every_row_at_its_extremes_stays_bounded() {
    let sr = SR;
    let defs = table();
    let base = kit::values_box::<COUNT>(defs);
    let mut g = grove(&base[..], sr, 128);
    let x = noise(3, 4096, 0.3);
    for (i, val) in extremes(defs) {
        let mut v = base.clone();
        v[i] = val;
        g.set_values(&v[..]);
        g.reset();
        let (l, rr) = play(&mut g, &chord(&C3G3E4, sr, 0.05), 6000, 128, sr);
        assert!(all_finite(&l) && all_finite(&rr) && peak(&l).max(peak(&rr)) <= 1.0, "{} = {val} (instrument)", defs[i].id);
        let (l, rr) = render_fx(&mut g, &x, &x, 128, sr);
        assert!(all_finite(&l) && all_finite(&rr) && peak(&l).max(peak(&rr)) <= 1.0, "{} = {val} (Audio in)", defs[i].id);
    }
    assert_eq!(g.guard.faults, 0);
}

#[test]
fn random_settings_never_break() {
    let sr = SR;
    let defs = table();
    let mut gen = Lcg(0x6E0E);
    let mut v = [0.0f32; COUNT];
    let mut g = grove(&kit::values_box::<COUNT>(defs)[..], sr, 512);
    let x = beat_loop(sr, 3000);
    for k in 0..2100 {
        random_values(defs, &mut gen, &mut v);
        g.set_values(&v);
        let (l, rr) = if k % 2 == 0 { play(&mut g, &chord(&C3G3E4, sr, 0.03), 3000, 512, sr) } else { render_fx(&mut g, &x, &x, 512, sr) };
        assert!(all_finite(&l) && all_finite(&rr), "set {k}");
        assert!(peak(&l).max(peak(&rr)) <= 1.0, "set {k}: {}", peak(&l).max(peak(&rr)));
    }
    assert_eq!(g.guard.faults, 0);
}

#[test]
fn same_input_same_output_and_any_block_size() {
    let sr = SR;
    for name in ["Kitchen Choir", "Late Bus Home", "Steel Breath"] {
        let v = preset(name);
        let ev = chord(&C3G3E4, sr, 0.8);
        let n = (1.2 * sr) as usize;
        let (a, _) = play(&mut grove(&v[..], sr, 16), &ev, n, 16, sr);
        let (a2, _) = play(&mut grove(&v[..], sr, 16), &ev, n, 16, sr);
        assert_eq!(a, a2, "{name}");
        for bs in BLOCKS {
            let (b, _) = play(&mut grove(&v[..], sr, bs), &ev, n, bs, sr);
            let d = max_diff(&a, &b);
            assert!(d < 1e-5, "{name} at block {bs}: {d}");
        }
    }
    let v = preset("Chords to Pad");
    let x = chord_signal(sr, sr as usize);
    let (a, _) = render_fx(&mut grove(&v[..], sr, 16), &x, &x, 16, sr);
    for bs in BLOCKS {
        let (b, _) = render_fx(&mut grove(&v[..], sr, bs), &x, &x, bs, sr);
        assert!(max_diff(&a, &b) < 1e-5, "Audio in at block {bs}: {}", max_diff(&a, &b));
    }
}

#[test]
fn plays_at_every_rate() {
    for sr in RATES {
        let v = preset("Kitchen Choir");
        let (l, _) = play(&mut grove(&v[..], sr, 512), &chord(&C3G3E4, sr, 0.5), (0.8 * sr) as usize, 512, sr);
        assert!(all_finite(&l) && peak(&l) <= 0.8913 && rms(&l) > 3e-3, "{sr}");
        let v = preset("Vocal to Choir");
        let x = chord_signal(sr, (0.8 * sr) as usize);
        let (l, _) = render_fx(&mut grove(&v[..], sr, 512), &x, &x, 512, sr);
        assert!(all_finite(&l) && peak(&l) <= 1.0 && rms(&l) > 3e-3, "{sr} Audio in");
    }
}

/// Renders a held chord with `change` applied at `at` frames (or not), returns the left channel.
fn with_change(v: &[f32], change: Option<&dyn Fn(&mut Grove)>, at: usize, n: usize, sr: f32) -> Vec<f32> {
    let mut g = grove(v, sr, 64);
    let ev = chord(&C3G3E4, sr, 10.0);
    let mut l = vec![0.0; n];
    let mut r = vec![0.0; n];
    let mut buf = vec![];
    let mut k = 0;
    let mut i = 0;
    while i < n {
        if i == at {
            if let Some(f) = change {
                f(&mut g);
            }
        }
        let end = (i + 64).min(n);
        buf.clear();
        while k < ev.len() && ev[k].0 < end {
            buf.push(crate::processor::InstEvent { offset: (ev[k].0.max(i) - i) as u32, msg: ev[k].1 });
            k += 1;
        }
        g.process_inst(&buf, &mut l[i..end], &mut r[i..end], &ctx(sr, i as f64 / sr as f64 * BPM / 60.0));
        i = end;
    }
    l
}

#[test]
fn mode_and_layer_switches_do_not_click() {
    let sr = SR;
    let n = (1.5 * sr) as usize;
    let at = (0.6 * sr) as usize / 64 * 64;
    let mut v = preset("Kitchen Choir");
    v[r(R::Pump)] = 0.0;
    let base = with_change(&v[..], None, at, n, sr);
    let ref_click = click_score(&base[at - 2000..at + 4000]);
    type Change = (&'static str, Box<dyn Fn(&mut Grove)>);
    let changes: Vec<Change> = vec![
        (
            "to Morph",
            Box::new(|g: &mut Grove| {
                let vals = *g.values();
                g.swap_data(variation_morph(&vals[..]));
                g.set_plugin_param(r(R::Mode) as u32, 0.5);
            }),
        ),
        ("to Audio in", Box::new(|g: &mut Grove| g.set_plugin_param(r(R::Mode) as u32, 1.0))),
        ("layer A to Synth", Box::new(|g: &mut Grove| g.set_plugin_param(l(0, L::Kind) as u32, 2.0 / 3.0))),
        ("layer B to grains", Box::new(|g: &mut Grove| g.set_plugin_param(l(1, L::Play) as u32, 1.0))),
        ("filter type", Box::new(|g: &mut Grove| g.set_plugin_param(r(R::F2Type) as u32, 0.75))),
        ("field jump", Box::new(|g: &mut Grove| g.set_plugin_param(r(R::FieldX) as u32, 1.0))),
    ];
    for (name, f) in changes.iter() {
        let out = with_change(&v[..], Some(f.as_ref()), at, n, sr);
        // the new state's own sharpness (a saw is sharper than a hum): the change set from the start
        let after = with_change(&v[..], Some(f.as_ref()), 0, n, sr);
        let ref_after = click_score(&after[at - 2000..at + 4000]);
        let c = click_score(&out[at - 2000..at + 4000]);
        assert!(all_finite(&out));
        assert!(c <= ref_click.max(ref_after) * 2.0 + 2e-3, "{name}: click {c} vs {ref_click} / {ref_after}");
    }
    // Audio in: Shared ↔ Classic
    let mut va = preset("Chords to Pad");
    va[r(R::Swell)] = 0.0;
    let x = chord_signal(sr, n);
    let run = |eng: Option<f32>| {
        let mut g = grove(&va[..], sr, 64);
        let mut l = x.clone();
        let mut rr = x.clone();
        let mut i = 0;
        while i < n {
            if i == at {
                if let Some(e) = eng {
                    g.set_plugin_param(r(R::AiEngine) as u32, e);
                }
            }
            let end = (i + 64).min(n);
            g.process_fx(&mut l[i..end], &mut rr[i..end], &ctx(sr, i as f64 / sr as f64 * BPM / 60.0));
            i = end;
        }
        l
    };
    let shared = run(None);
    let switched = run(Some(1.0));
    let c0 = click_score(&shared[at - 2000..at + 4000]);
    let c1 = click_score(&switched[at - 2000..at + 4000]);
    assert!(c1 <= c0 * 2.0 + 2e-3, "engine switch: {c1} vs {c0}");
}

#[test]
fn the_field_is_equal_power_and_sweeps_clean() {
    for i in 0..=20 {
        for j in 0..=20 {
            let g = field_gains(i as f32 / 20.0, j as f32 / 20.0);
            let p: f32 = g.iter().map(|x| x * x).sum();
            assert!((db(p.sqrt())).abs() < 0.5 && (p - 1.0).abs() < 1e-5, "{i} {j}: {p}");
        }
    }
    // a corner is that layer alone
    assert_eq!(field_gains(0.0, 1.0), [1.0, 0.0, 0.0, 0.0]);
    assert_eq!(field_gains(1.0, 0.0), [0.0, 0.0, 0.0, 1.0]);
    // a full sweep while a pad holds: no clicks
    let sr = SR;
    let n = (2.0 * sr) as usize;
    let v = preset("Kitchen Choir");
    let mut g = grove(&v[..], sr, 64);
    let ev = chord(&C3G3E4, sr, 10.0);
    let still = play(&mut grove(&v[..], sr, 64), &ev, n, 64, sr).0;
    let mut l = vec![0.0; n];
    let mut rr = vec![0.0; n];
    let mut i = 0;
    let mut k = 0;
    while i < n {
        g.set_plugin_param(r(R::FieldX) as u32, i as f32 / n as f32);
        g.set_plugin_param(r(R::FieldY) as u32, 1.0 - i as f32 / n as f32);
        let end = (i + 64).min(n);
        let mut buf = vec![];
        while k < ev.len() && ev[k].0 < end {
            buf.push(crate::processor::InstEvent { offset: (ev[k].0.max(i) - i) as u32, msg: ev[k].1 });
            k += 1;
        }
        g.process_inst(&buf, &mut l[i..end], &mut rr[i..end], &ctx(sr, i as f64 / sr as f64 * BPM / 60.0));
        i = end;
    }
    assert!(click_score(&l) <= click_score(&still) * 2.0 + 2e-3, "{} vs {}", click_score(&l), click_score(&still));
}

#[test]
fn the_path_lands_on_bar_lines() {
    let mut v = kit::values_box::<COUNT>(table());
    v[r(R::PathShape)] = 1.0;
    v[r(R::PathBars)] = 0.0;
    v[r(R::PathDepth)] = 100.0;
    v[r(R::Drift)] = 0.0;
    let g = grove(&v[..], SR, 128);
    for bpm in [90.0f64, 128.0, 174.0] {
        let spb = 60.0 / bpm * SR as f64;
        let start = g.field(50.0, 50.0, 0.0, &v[..], true);
        assert_eq!(start, (1.0, 0.5));
        for bar in 1..9 {
            // the frame of a bar line, rounded: the path is back at its start within one sample
            let f = (bar as f64 * 4.0 * spb).round();
            let beat = f / spb;
            let p = g.field(50.0, 50.0, beat, &v[..], true);
            let one = std::f32::consts::TAU / (4.0 * spb) as f32;
            assert!((p.0 - 1.0).abs() < one && (p.1 - 0.5).abs() < one * 0.6, "{bpm} bar {bar}: {p:?}");
        }
    }
}

#[test]
fn a_morph_corner_is_its_snapshot() {
    let sr = SR;
    let names = ["Kitchen Choir", "Dusty Fifths", "Kalimba Skip", "Late Bus Home"];
    let mut set = Box::new(MorphSet { snaps: [[0.0; COUNT]; 4] });
    for (k, n) in names.iter().enumerate() {
        set.snaps[k].copy_from_slice(&preset(n)[..]);
    }
    let corners = [(0.0, 100.0), (100.0, 100.0), (0.0, 0.0), (100.0, 0.0)];
    let ev = chord(&C3G3E4, sr, 0.6);
    let n = sr as usize;
    for k in 0..4 {
        let mut live = kit::values_box::<COUNT>(table());
        live[r(R::Mode)] = MODE_MORPH as f32;
        live[r(R::FieldX)] = corners[k].0;
        live[r(R::FieldY)] = corners[k].1;
        let mut gm = Grove::new();
        gm.set_values(&live[..]);
        gm.swap_data(set.clone());
        gm.prepare(sr, 256);
        let (a, _) = play(&mut gm, &ev, n, 256, sr);
        let (b, _) = play(&mut grove(&set.snaps[k][..], sr, 256), &ev, n, 256, sr);
        let d = max_diff(&a, &b);
        assert!(d < 1e-5, "corner {k} ({}): {} dB", names[k], db(d));
    }
    // in between, every continuous row is a weighted mean and choices come from the nearest
    let mut out = [0.0f32; COUNT];
    let live = kit::values_box::<COUNT>(table());
    morph_into(table(), &set, 0.25, 0.75, &live[..], &mut out);
    assert_eq!(out[l(0, L::Src)], set.snaps[0][l(0, L::Src)]);
    let w = morph::weights(0.25, 0.75);
    let want: f32 = (0..4).map(|k| w[k] * set.snaps[k][r(R::Swell)]).sum();
    assert!((out[r(R::Swell)] - want).abs() < 1e-4);
}

#[test]
fn a_morph_source_swap_at_a_corner_has_no_step() {
    let sr = SR;
    let n = (3.0 * sr) as usize;
    let a = preset("Kitchen Choir");
    let mut b = a.clone();
    b[l(0, L::Kind)] = 2.0; // layer A becomes a Synth past the middle
    let set = Box::new(MorphSet { snaps: [*a.as_ref(), *b.as_ref(), *a.as_ref(), *b.as_ref()] });
    let mut live = kit::values_box::<COUNT>(table());
    live[r(R::Mode)] = 1.0;
    live[r(R::FieldX)] = 0.0;
    let mut g = grove(&live[..], sr, 64);
    g.swap_data(set);
    let ev = chord(&C3G3E4, sr, 10.0);
    let mut l_ = vec![0.0; n];
    let mut r_ = vec![0.0; n];
    let (mut i, mut k) = (0, 0);
    while i < n {
        g.set_plugin_param(r(R::FieldX) as u32, (i as f32 / n as f32 * 1.5).min(1.0));
        let end = (i + 64).min(n);
        let mut buf = vec![];
        while k < ev.len() && ev[k].0 < end {
            buf.push(crate::processor::InstEvent { offset: (ev[k].0.max(i) - i) as u32, msg: ev[k].1 });
            k += 1;
        }
        g.process_inst(&buf, &mut l_[i..end], &mut r_[i..end], &ctx(sr, i as f64 / sr as f64 * BPM / 60.0));
        i = end;
    }
    // no sample-to-sample step stands out over −60 dB from the signal's own motion
    let step = |x: &[f32]| x.windows(2).fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
    let still_a = step(&play(&mut grove(&a[..], sr, 64), &ev, n, 64, sr).0);
    let still_b = step(&play(&mut grove(&b[..], sr, 64), &ev, n, 64, sr).0);
    assert!(step(&l_) <= still_a.max(still_b) * 1.5 + 1e-3, "{} vs {} / {}", step(&l_), still_a, still_b);
}

#[test]
fn macros_run_the_suite_engines_not_copies() {
    let sr = SR;
    let x = noise(9, sr as usize, 0.3);
    // Swell
    for s in [0.3f32, 0.8] {
        let mut st = Swell::new();
        st.prepare(sr, 256, s);
        let mut ex = Expanse::new();
        let mut vals = xp::defaults();
        swell_values(s, &mut vals[..]);
        ex.set_values(&vals[..]);
        ex.prepare(sr, 256);
        let (mut l1, mut r1) = (x.clone(), x.clone());
        let (mut l2, mut r2) = (x.clone(), x.clone());
        for (k, i) in (0..x.len()).step_by(256).enumerate() {
            let e = (i + 256).min(x.len());
            let c = ctx(sr, k as f64 * 256.0 / sr as f64 * BPM / 60.0);
            st.process(&mut l1[i..e], &mut r1[i..e], &c, true, sr);
            ex.process(&mut l2[i..e], &mut r2[i..e], &c);
        }
        assert!(max_diff(&l1, &l2) < 1e-5 && rms(&l1) > 1e-3, "swell {s}");
    }
    // Haze
    let mut hz = Haze::new();
    hz.prepare(sr, 256, 0.6);
    let mut fg = Forge::new();
    let mut vals = Box::new([0.0f32; fp::N]);
    vals.copy_from_slice(fg.values());
    haze_values(0.6, &mut vals[..]);
    fg.set_values(&vals[..]);
    fg.prepare(sr, 256);
    let (mut l1, mut r1) = (x.clone(), x.clone());
    let (mut l2, mut r2) = (x.clone(), x.clone());
    for i in (0..x.len()).step_by(256) {
        let e = (i + 256).min(x.len());
        let c = ctx(sr, 0.0);
        hz.process(&mut l1[i..e], &mut r1[i..e], &c);
        fg.process(&mut l2[i..e], &mut r2[i..e], &c);
    }
    assert!(max_diff(&l1, &l2) < 1e-5, "haze {}", max_diff(&l1, &l2));
    // Pump: the curve's dip sits on the beat (within 2 ms at 128 BPM)
    let t = pump_tables();
    let spb = 60.0 / 128.0 * sr as f64;
    let mut lo = (1.0f32, 0usize);
    for i in 0..spb as usize {
        let g = pump_gain(t, 0, i as f64 / spb, 1.0);
        if g < lo.0 {
            lo = (g, i);
        }
    }
    assert!(lo.0 < 0.2 && (lo.1 as f32) < 0.002 * sr, "{lo:?}");
    assert!(pump_gain(t, 0, 0.9, 1.0) > 0.9);
}

fn audio_in_values() -> Box<[f32; COUNT]> {
    let mut v = kit::values_box::<COUNT>(table());
    v[r(R::Mode)] = 2.0;
    v[r(R::Swell)] = 0.0;
    v[r(R::Drift)] = 0.0;
    v
}

#[test]
fn through_passes_the_input_and_pump_spares_the_dry() {
    let sr = SR;
    let mut v = audio_in_values();
    v[r(R::FieldX)] = 100.0;
    v[r(R::FieldY)] = 0.0;
    let x = noise(4, sr as usize, 0.5);
    let (l, _) = render_fx(&mut grove(&v[..], sr, 256), &x, &x, 256, sr);
    assert!(max_diff(&l, &x) < 1e-5, "{}", db(max_diff(&l, &x)));
    v[r(R::Pump)] = 100.0;
    let (l, _) = render_fx(&mut grove(&v[..], sr, 256), &x, &x, 256, sr);
    assert!(max_diff(&l, &x) < 1e-5, "pump touched the dry: {}", db(max_diff(&l, &x)));
}

/// Level of `f` Hz in `x` (a single-bin DFT).
fn amp_at(x: &[f32], f: f32, sr: f32) -> f32 {
    let (mut re, mut im) = (0f64, 0f64);
    let w = std::f64::consts::TAU * f as f64 / sr as f64;
    for (k, v) in x.iter().enumerate() {
        re += *v as f64 * (w * k as f64).cos();
        im -= *v as f64 * (w * k as f64).sin();
    }
    ((re * re + im * im).sqrt() / x.len() as f64) as f32
}

/// The frequency (cents from `f`) of the strongest component within ±60 cents.
fn peak_cents(x: &[f32], f: f32, sr: f32) -> f32 {
    let mut best = (0.0f32, -100.0f32);
    for c in -60..=60 {
        let a = amp_at(x, f * (c as f32 / 1200.0).exp2(), sr);
        if a > best.0 {
            best = (a, c as f32);
        }
    }
    best.1
}

#[test]
fn resonate_rings_in_the_song_key() {
    let sr = SR;
    let mut v = audio_in_values();
    v[r(R::FieldX)] = 100.0;
    v[r(R::FieldY)] = 100.0;
    v[r(R::SongKey)] = 1.0; // C
    v[r(R::SongScale)] = 1.0; // major
    v[r(R::AiDecay)] = 3.0;
    v[r(R::AiLevel)] = 0.0;
    let n = (3.0 * sr) as usize;
    let mut x = noise(5, n, 0.4);
    x[(0.3 * sr) as usize..].iter_mut().for_each(|s| *s = 0.0);
    let (l, _) = render_fx(&mut grove(&v[..], sr, 256), &x, &x, 256, sr);
    let tail = &l[(0.4 * sr) as usize..(2.4 * sr) as usize];
    for f in [261.63f32, 392.0] {
        let c = peak_cents(tail, f, sr);
        assert!(c.abs() <= 5.0, "{f} Hz rings {c} cents off");
    }
    // an off-key note rings far less than a key note
    assert!(amp_at(tail, 277.18, sr) < amp_at(tail, 261.63, sr) * 0.3);
}

#[test]
fn layers_stay_in_tune_and_live_layers_change_with_velocity() {
    let sr = SR;
    let mut v = kit::values_box::<COUNT>(table());
    for k in 1..4 {
        v[l(k, L::Level)] = -60.0;
    }
    v[r(R::FieldX)] = 0.0;
    v[r(R::FieldY)] = 100.0;
    v[r(R::Drift)] = 0.0;
    v[r(R::Swell)] = 0.0;
    // a sine Synth and a struck Found source, played at A4 and A3
    for (kind, src, key, f) in [(2.0, 0.0, 69u8, 440.0f32), (0.0, 7.0, 57, 220.0)] {
        v[l(0, L::Kind)] = kind;
        v[l(0, L::Src)] = src;
        v[l(0, L::Wave)] = 0.0;
        v[l(0, L::Voices)] = 0.0;
        let (out, _) = play(&mut grove(&v[..], sr, 256), &[(0, note_on(key, 0.8, 1))], sr as usize, 256, sr);
        let c = peak_cents(&out[(0.05 * sr) as usize..], f, sr);
        assert!(c.abs() <= 5.0, "kind {kind}: {c} cents");
    }
    // a Live layer: a hard hit is brighter than a soft one
    v[l(0, L::Kind)] = 1.0;
    v[l(0, L::Exc)] = 0.0;
    let bright = |vel: f32| {
        let (o, _) = play(&mut grove(&v[..], sr, 256), &[(0, note_on(60, vel, 1))], (0.08 * sr) as usize, 256, sr);
        let d: Vec<f32> = o.windows(2).map(|w| w[1] - w[0]).collect();
        rms(&d) / rms(&o).max(1e-9)
    };
    assert!(bright(1.0) > bright(0.25) * 1.1, "{} vs {}", bright(1.0), bright(0.25));
}

#[test]
fn classic_audio_in_is_bloom_bit_for_bit() {
    let sr = 44_100.0;
    let x = chord_signal(sr, (2.0 * sr) as usize);
    let defs = crate::catalog::params(FxKind::Bloom);
    let mut blocks = vec![];
    let mut v = [0.0f32; MAX_PARAMS];
    for (i, d) in defs.iter().enumerate() {
        v[i] = d.def as f32;
    }
    blocks.push(("defaults".to_string(), v));
    for pr in crate::catalog::presets(FxKind::Bloom) {
        let mut v = v;
        for (k, val) in &pr.params {
            let i = defs.iter().position(|d| d.id == *k).unwrap();
            v[i] = *val as f32;
        }
        blocks.push((pr.name.to_string(), v));
    }
    assert!(blocks.len() > 20);
    let mut gv = kit::values_box::<COUNT>(table());
    gv[r(R::Mode)] = 2.0;
    gv[r(R::AiEngine)] = 1.0;
    for (name, vals) in &blocks {
        let pb = ParamBlock { values: *vals, ..Default::default() };
        let mut b = crate::dsp::bloom::Bloom::default();
        b.prepare(sr, 512);
        b.set_params(&pb);
        let mut g = Grove::new();
        g.set_values(&gv[..]);
        Processor::prepare(&mut g, sr, 512);
        Processor::set_params(&mut g, &pb);
        let (mut l1, mut r1) = (x.clone(), x.clone());
        let (mut l2, mut r2) = (x.clone(), x.clone());
        for (k, i) in (0..x.len()).step_by(512).enumerate() {
            let e = (i + 512).min(x.len());
            let c = ProcessCtx { sample_rate: sr, bpm: 120.0, beat: k as f64 * 512.0 * 2.0 / sr as f64, playing: true };
            b.process(&mut l1[i..e], &mut r1[i..e], &c);
            Processor::process(&mut g, &mut l2[i..e], &mut r2[i..e], &c);
        }
        assert!(l1 == l2 && r1 == r2, "{name}: not bit-identical");
    }
}

#[test]
fn sample_core_plays_starts_reverses_and_loops() {
    let s = found::SourceBuf::from_f32(&(0..1000).map(|i| (i as f32 / 1000.0) * 0.5).collect::<Vec<_>>(), 48_000.0, 60.0, true);
    let mut p = Basic::default();
    p.start(&s, PlaySpec { start: 0.5, reverse: false, looped: false });
    let a = p.next(&s, 1.0);
    assert!((a - 0.25).abs() < 2e-3, "{a}");
    for _ in 0..600 {
        p.next(&s, 1.0);
    }
    assert!(p.done());
    p.start(&s, PlaySpec { start: 0.0, reverse: true, looped: true });
    let a = p.next(&s, 1.0);
    let b = p.next(&s, 1.0);
    assert!(b < a);
    for _ in 0..5000 {
        assert!(p.next(&s, 1.3).is_finite());
    }
    assert!(!p.done());
}

#[test]
fn variations_and_roll_make_valid_sets() {
    let base = preset("Kitchen Choir");
    let mut out = [0.0f32; COUNT];
    variation(&base[..], Variation::Long, &mut out);
    assert!(out[r(R::AmpR)] > base[r(R::AmpR)] && out[r(R::Shape)] > base[r(R::Shape)]);
    variation(&base[..], Variation::Short, &mut out);
    assert!(out[r(R::AmpR)] < base[r(R::AmpR)]);
    let m = variation_morph(&base[..]);
    for s in m.snaps.iter() {
        let mut c = *s;
        kit::sanitize(table(), &mut c);
        assert_eq!(&c[..], &s[..]);
    }
    let mut a = [0.0f32; COUNT];
    let mut b = [0.0f32; COUNT];
    roll(&base[..], 7, [true, false, false, false], &mut a);
    roll(&base[..], 8, [true, false, false, false], &mut b);
    assert_ne!(a, b);
    for i in 0..NL {
        assert_eq!(a[layer_base(0) + i], base[layer_base(0) + i], "locked layer A moved");
    }
    let mut c = a;
    kit::sanitize(table(), &mut c);
    assert_eq!(c, a);
    // a rolled patch plays
    let (o, _) = play(&mut grove(&a, SR, 256), &chord(&C3G3E4, SR, 0.3), 24_000, 256, SR);
    assert!(all_finite(&o) && peak(&o) <= 0.8913);
}

#[test]
fn sample_layers_play_the_users_recording() {
    let sr = SR;
    let mut v = kit::values_box::<COUNT>(table());
    v[l(0, L::Kind)] = 3.0;
    v[r(R::FieldX)] = 0.0;
    v[r(R::FieldY)] = 100.0;
    let mut g = grove(&v[..], sr, 256);
    let (silent, _) = play(&mut g, &[(0, note_on(60, 0.8, 1))], 4800, 256, sr);
    let rec = sine(261.63, 44_100.0, 44_100, 0.5);
    let mut s = Box::new(GroveSamples::default());
    s.layers[0] = Some(Arc::new(found::SourceBuf::from_f32(&rec, 44_100.0, 60.0, true)));
    let old = g.swap_data(s);
    assert!(old.is_some());
    g.reset();
    let (o, _) = play(&mut g, &[(0, note_on(60, 0.8, 1))], 9600, 256, sr);
    assert!(rms(&o[4800..]) > 10.0 * rms(&silent).max(1e-6));
    assert!(peak_cents(&o[2400..], 261.63, sr).abs() <= 5.0);
}

/// CPU use (`cargo test --release … -- --ignored grove_cpu`): the doc's heavy load, 16 voices ×
/// 4 layers with two in Grains and two Live, every macro on.
#[test]
#[ignore]
fn grove_cpu() {
    let sr = 48_000.0;
    let mut v = preset("Late Bus Home");
    v[l(2, L::Kind)] = 1.0;
    v[l(3, L::Kind)] = 1.0;
    v[r(R::Haze)] = 40.0;
    v[r(R::Pump)] = 50.0;
    let keys: Vec<u8> = (0..16).map(|k| 36 + 3 * k as u8).collect();
    let mut g = grove(&v[..], sr, 128);
    let secs = 4.0;
    let t = std::time::Instant::now();
    let (o, _) = play(&mut g, &chord(&keys, sr, 3.5), (secs * sr) as usize, 128, sr);
    let el = t.elapsed().as_secs_f32();
    eprintln!("heavy: {:.1} % of one core ({} voices)", 100.0 * el / secs, g.active_voices());
    assert!(all_finite(&o));
    let v = preset("Chords to Pad");
    let x = chord_signal(sr, (secs * sr) as usize);
    let mut g = grove(&v[..], sr, 128);
    let t = std::time::Instant::now();
    render_fx(&mut g, &x, &x, 128, sr);
    eprintln!("Audio in: {:.1} % of one core", 100.0 * t.elapsed().as_secs_f32() / secs);
}

#[test]
fn audio_in_on_a_channel_plays_the_insert_it_listens_to() {
    let sr = SR;
    let mut v = audio_in_values();
    // Through only: the input as it is
    v[r(R::FieldX)] = 100.0;
    v[r(R::FieldY)] = 0.0;
    let x = noise(5, sr as usize, 0.5);
    let bs = 256;
    let mut g = grove(&v[..], sr, bs);
    let ctx = ProcessCtx { sample_rate: sr, bpm: 120.0, beat: 0.0, playing: false };
    let (mut l, mut rr) = (vec![0.0f32; x.len()], vec![0.0f32; x.len()]);
    for at in (0..x.len()).step_by(bs) {
        let end = (at + bs).min(x.len());
        Instrument::set_audio_in(&mut g, &x[at..end], &x[at..end]);
        Instrument::process(&mut g, &[], &mut l[at..end], &mut rr[at..end], &ctx);
    }
    assert!(max_diff(&l, &x) < 1e-4, "Through hears the insert: {}", db(max_diff(&l, &x)));
    // a Shared corner (Grains) makes sound of its own from it
    v[r(R::FieldX)] = 0.0;
    v[r(R::FieldY)] = 100.0;
    let mut g = grove(&v[..], sr, bs);
    let mut out = vec![0.0f32; x.len()];
    let mut o2 = vec![0.0f32; x.len()];
    for at in (0..x.len()).step_by(bs) {
        let end = (at + bs).min(x.len());
        Instrument::set_audio_in(&mut g, &x[at..end], &x[at..end]);
        Instrument::process(&mut g, &[], &mut out[at..end], &mut o2[at..end], &ctx);
    }
    assert!(rms(&out[x.len() / 2..]) > 1e-3, "the wet corners play the insert's sound");
    assert!(out.iter().all(|s| s.is_finite()));
    // no source: Audio in on a channel is silent
    let mut g = grove(&audio_in_values()[..], sr, bs);
    let (mut l, mut rr) = (vec![1.0f32; 4096], vec![1.0f32; 4096]);
    for at in (0..4096).step_by(bs) {
        Instrument::process(&mut g, &[], &mut l[at..at + bs], &mut rr[at..at + bs], &ctx);
    }
    assert!(l.iter().chain(&rr).all(|s| s.abs() < 1e-6), "no source, no sound");
}
