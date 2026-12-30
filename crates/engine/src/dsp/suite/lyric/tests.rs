//! Lyric's tests: the table, presets, extremes, random settings, mode switches, determinism,
//! block-size and rate independence, Legacy bit-identity, and each mode's own checks from the
//! doc (section 10) that are DSP.

use super::edit::{EditPlay, EditTake};
use super::params::*;
use super::presets::PRESETS;
use super::*;
use crate::catalog;
use crate::dsp::suite::kit::{check_table, preset_values};
use crate::dsp::suite::testkit::*;
use crate::model::FxKind;
use crate::pitch::{hz_to_midi, midi_to_hz, Detector};
use crate::processor::{ParamBlock, Processor, Sidechain};

type V = Box<[f32; N]>;

fn vals() -> V {
    let mut v = Box::new([0.0f32; N]);
    kit::defaults_into(table(), &mut v[..]);
    v
}

fn lyric(sr: f32, v: &V) -> Lyric {
    let mut p = Lyric::new();
    p.set_values(&v[..]);
    p.prepare(sr, 2048);
    p
}

fn run(v: &V, l: &[f32], r: &[f32], bs: usize, sr: f32) -> (Vec<f32>, Vec<f32>) {
    let mut p = lyric(sr, v);
    render_fx(&mut p, l, r, bs, sr)
}

fn run_key(p: &mut dyn Processor, l: &[f32], r: &[f32], key: &[f32], bs: usize, sr: f32) -> (Vec<f32>, Vec<f32>) {
    let mut ol = l.to_vec();
    let mut or = r.to_vec();
    let mut at = 0;
    while at < ol.len() {
        let end = (at + bs).min(ol.len());
        let beat = at as f64 / sr as f64 * BPM / 60.0;
        let k = &key[at..end];
        p.process_sidechain(&mut ol[at..end], &mut or[at..end], Sidechain { mono: k, l: k, r: k }, &ctx(sr, beat));
        at = end;
    }
    (ol, or)
}

/// A sung-like tone: a harmonic series with a vowel-ish tilt, following `notes` (seconds, MIDI;
/// MIDI 0 = a pause), with a gentle 5.5 Hz vibrato of `vib` semitones.
fn sung(notes: &[(f32, f32)], sr: f32, vib: f32, amp: f32) -> Vec<f32> {
    let mut out = Vec::new();
    let mut ph = 0.0f64;
    let mut t = 0.0f32;
    for &(dur, m) in notes {
        let n = (dur * sr) as usize;
        for i in 0..n {
            if m <= 0.0 {
                out.push(0.0);
                t += 1.0 / sr;
                continue;
            }
            let mm = m + vib * (std::f32::consts::TAU * 5.5 * t).sin();
            let f = midi_to_hz(mm) as f64;
            ph = (ph + f / sr as f64).fract();
            let env = ((i as f32 / (0.01 * sr)).min(1.0)) * (((n - i) as f32 / (0.01 * sr)).min(1.0));
            let mut y = 0.0f32;
            for k in 1..=12 {
                let w = 1.0 / k as f32 * if (2..=4).contains(&k) { 1.6 } else { 1.0 };
                y += w * (std::f32::consts::TAU * (ph * k as f64).fract() as f32).sin();
            }
            out.push(amp * 0.35 * y * env);
            t += 1.0 / sr;
        }
    }
    out
}

/// Median pitch (MIDI) of `x[from..to]`.
fn pitch_of(x: &[f32], sr: f32, from: usize, to: usize) -> f32 {
    let mut d = Detector::new(sr);
    let lat = d.latency();
    let mut est = Vec::new();
    for (i, &s) in x[..to.min(x.len())].iter().enumerate() {
        if d.push(s) && i >= from + lat && d.hz > 0.0 && d.confidence > 0.6 {
            est.push(hz_to_midi(d.hz));
        }
    }
    assert!(!est.is_empty(), "no pitch found");
    est.sort_by(|a, b| a.total_cmp(b));
    est[est.len() / 2]
}

/// The mode a row belongs to (for the extremes test).
fn mode_for_row(i: usize) -> usize {
    let id = table()[i].id;
    if i == TUNE_AMOUNT || i == TUNE_CHARACTER {
        return MODE_TUNE;
    }
    if i >= L_BASE {
        return MODE_LEGACY;
    }
    match id.split('.').next().unwrap_or("") {
        "edit" => MODE_EDIT,
        "voice" | "h1" | "h2" | "h3" | "h4" | "harm" => MODE_VOICE,
        "level" => MODE_LEVEL,
        "clean" => MODE_CLEAN,
        "talk" => MODE_TALK,
        _ => MODE_TUNE,
    }
}

fn setup_for_row(i: usize, v: &mut V) {
    let m = mode_for_row(i);
    v[idx::MODE] = m as f32;
    if m == MODE_VOICE {
        v[idx::V_HARMONY] = 60.0;
    }
    if m == MODE_LEGACY {
        v[idx::LEGACY] = legacy_flavour_of(i).unwrap_or(0) as f32;
    }
    if (idx::TH_SEND..=idx::TH_FB).contains(&i) {
        v[idx::TH_SEND] = 50.0;
    }
}

fn test_voice(sr: f32, secs: f32) -> (Vec<f32>, Vec<f32>) {
    let x = sung(&[(secs * 0.45, 57.3), (secs * 0.1, 0.0), (secs * 0.45, 62.2)], sr, 0.15, 0.8);
    let mut g = Lcg(3);
    let l: Vec<f32> = x.iter().map(|s| s + 0.002 * g.bi()).collect();
    let r: Vec<f32> = x.iter().map(|s| s + 0.002 * g.bi()).collect();
    (l, r)
}

// ------------------------------------------------------------------ table and presets

#[test]
fn table_is_valid_and_faces_are_in_place() {
    let t = table();
    assert_eq!(t.len(), N);
    check_table(t).unwrap();
    assert_eq!(idx::MODE, 8);
    // Strength was appended after every legacy row so automation indices stay stable.
    assert_eq!(idx::MIX, 7);
    assert_eq!(TUNE_AMOUNT, 188);
    assert_eq!(TUNE_CHARACTER, 189);
    assert_eq!(t[TUNE_CHARACTER].id, "tune.character");
    assert_eq!(t[TUNE_AMOUNT].id, "tune.amount");
    assert_eq!(FACES[0], [0, 1, 2, 3, 4, 5, 6, TUNE_AMOUNT]);
    for f in &FACES {
        for &i in f {
            assert!(i < N);
        }
    }
    // the Legacy rows are the catalog's, in its order
    for f in 0..5 {
        let (at, n) = legacy_rows(f);
        let cat = catalog::params(legacy_kind(f));
        assert_eq!(cat.len(), n, "{:?}", legacy_kind(f));
        for (k, d) in cat.iter().enumerate() {
            let row = &t[at + k];
            assert!(row.id.ends_with(&format!(".{}", d.id)));
            assert_eq!((row.min, row.max, row.def), (d.min, d.max, d.def));
            assert_eq!(row.options.map(|o| o.len()), d.options.map(|o| o.len()));
        }
    }
    assert_eq!(t[L_RIDER + crate::rider::idx::LOOK].options.unwrap()[2], "Live");
    for (i, _) in TIPS {
        assert!(i < N);
    }
}

#[test]
fn presets_load_and_render_clean() {
    assert!(PRESETS.len() >= 23);
    let sr = SR;
    let (l, r) = test_voice(sr, 1.6);
    let key = beat_loop(sr, l.len());
    for p in PRESETS {
        let mut v = vals();
        preset_values(table(), p, &mut v[..]).unwrap();
        let mut f = lyric(sr, &v);
        f.note_on(64);
        f.note_on(67);
        let (a, b) = run_key(&mut f, &l, &r, &key, 256, sr);
        assert!(all_finite(&a) && all_finite(&b), "{}", p.name);
        let pk = peak(&a).max(peak(&b));
        assert!(pk < 2.5 && pk > 1e-3, "{}: peak {pk}", p.name);
        assert!(click_score(&a) < 0.8, "{}: clicks {}", p.name, click_score(&a));
    }
}

#[test]
fn every_row_at_its_extremes_renders_bounded() {
    let sr = SR;
    let (l, r) = test_voice(sr, 0.4);
    let key = beat_loop(sr, l.len());
    for (i, x) in extremes(table()) {
        let mut v = vals();
        setup_for_row(i, &mut v);
        v[i] = x;
        let mut f = lyric(sr, &v);
        f.note_on(60);
        let (a, b) = run_key(&mut f, &l, &r, &key, 512, sr);
        assert!(all_finite(&a) && all_finite(&b), "{} = {x}", table()[i].id);
        assert!(peak(&a).max(peak(&b)) <= 3.99, "{} = {x}: {}", table()[i].id, peak(&a).max(peak(&b)));
    }
}

#[test]
fn random_settings_never_blow_up() {
    let sr = SR;
    let (l, r) = test_voice(sr, 1.0);
    let key = beat_loop(sr, l.len());
    let mut g = Lcg(11);
    let mut sets = 0;
    for mode in 0..MODES.len() {
        let mut f = lyric(sr, &vals());
        let bs = 64;
        let mut v = vals();
        for round in 0..3 {
            let mut at = 0;
            while at < l.len() {
                let end = (at + bs).min(l.len());
                random_values(table(), &mut g, &mut v[..]);
                v[idx::MODE] = mode as f32;
                f.set_values(&v[..]);
                if g.unit() < 0.1 {
                    f.note_on((48 + (g.unit() * 24.0) as u8).min(127));
                }
                let (mut a, mut b) = (l[at..end].to_vec(), r[at..end].to_vec());
                let k = &key[at..end];
                f.process_sidechain(&mut a, &mut b, Sidechain { mono: k, l: k, r: k }, &ctx(sr, at as f64 / sr as f64 * 2.0));
                assert!(all_finite(&a) && all_finite(&b), "mode {mode} round {round}");
                assert!(peak(&a).max(peak(&b)) <= 3.99);
                sets += 1;
                at = end;
            }
        }
    }
    assert!(sets >= 2000, "{sets}");
}

#[test]
fn mode_switch_mid_play_does_not_click() {
    let sr = SR;
    let (l, r) = test_voice(sr, 1.2);
    let at = (0.3 * sr) as usize;
    let with_mode = |m: usize| {
        let mut w = vals();
        w[idx::MODE] = m as f32;
        w
    };
    for to in 0..MODES.len() {
        for from in [MODE_TUNE, MODE_VOICE] {
            if from == to {
                continue;
            }
            let mut v = with_mode(from);
            let mut f = lyric(sr, &v);
            let (a1, _) = render_fx(&mut f, &l[..at], &r[..at], 128, sr);
            v[idx::MODE] = to as f32;
            f.set_values(&v[..]);
            let (a2, _) = render_fx(&mut f, &l[at..], &r[at..], 128, sr);
            let mut sw = a1;
            sw.extend(a2);
            let ref_a = run(&with_mode(from), &l, &r, 128, sr).0;
            let ref_b = run(&with_mode(to), &l, &r, 128, sr).0;
            let base = click_score(&ref_a).max(click_score(&ref_b)).max(click_score(&l));
            let got = click_score(&sw[at - 64..at + (0.12 * sr) as usize]);
            assert!(got <= base * 1.5 + 0.02, "{} -> {}: {got} vs {base}", MODES[from], MODES[to]);
        }
    }
}

// ------------------------------------------------------------------ determinism, blocks, rates

fn mode_vals(m: usize) -> V {
    let mut v = vals();
    v[idx::MODE] = m as f32;
    match m {
        MODE_VOICE => {
            v[idx::V_HARMONY] = 60.0;
            v[idx::V_PITCH] = 2.0;
        }
        MODE_TALK => v[idx::T_ENGINE] = ENG_BANK as f32,
        MODE_CLEAN => v[idx::C_HUM] = 50.0,
        _ => {}
    }
    v[idx::TH_SEND] = 20.0;
    v
}

#[test]
fn same_input_same_output() {
    let (l, r) = test_voice(SR, 0.8);
    for m in 0..MODE_LEGACY {
        let v = mode_vals(m);
        let a = run(&v, &l, &r, 256, SR);
        let b = run(&v, &l, &r, 256, SR);
        assert!(a.0 == b.0 && a.1 == b.1, "{}", MODES[m]);
    }
}

#[test]
fn output_does_not_depend_on_block_size() {
    let (l, r) = test_voice(SR, 0.8);
    for m in 0..MODE_LEGACY {
        let v = mode_vals(m);
        let a = run(&v, &l, &r, 2048, SR);
        for bs in [16usize, 64, 333, 1000] {
            let b = run(&v, &l, &r, bs, SR);
            let d = max_diff(&a.0, &b.0).max(max_diff(&a.1, &b.1));
            assert!(d < 1e-4, "{} block {bs}: {d}", MODES[m]);
        }
    }
}

#[test]
fn every_rate_runs_and_tune_corrects_alike() {
    for sr in RATES {
        let x = sung(&[(0.8, 57.35)], sr, 0.0, 0.8);
        for m in 0..MODE_LEGACY {
            let o = run(&mode_vals(m), &x, &x, 512, sr);
            assert!(all_finite(&o.0) && peak(&o.0) < 3.0, "{} at {sr}", MODES[m]);
        }
        let mut v = vals();
        v[idx::KEY] = 1.0; // C
        v[idx::SCALE] = 2.0; // major
        v[idx::FLEX] = 0.0;
        let o = run(&v, &x, &x, 512, sr);
        let p = pitch_of(&o.0, sr, (0.4 * sr) as usize, (0.8 * sr) as usize);
        assert!((p - 57.0).abs() < 0.08, "{sr}: {p}");
    }
}

// ------------------------------------------------------------------ Legacy

fn old_proc(kind: FxKind, p: &[f32], extra: &[(usize, f32)], sr: f32) -> Box<dyn Processor> {
    let mut b = crate::dsp::create(kind).unwrap();
    b.prepare(sr, 2048);
    let mut pb = ParamBlock::default();
    pb.values[..p.len()].copy_from_slice(p);
    for &(i, x) in extra {
        pb.values[i] = x;
    }
    b.set_params(&pb);
    b
}

#[test]
fn legacy_flavours_are_bit_identical_to_the_old_effects() {
    let defs = |k: FxKind| -> Vec<f32> { catalog::params(k).iter().map(|d| d.def as f32).collect() };
    let with = |k: FxKind, ch: &[(usize, f32)]| -> Vec<f32> {
        let mut p = defs(k);
        for &(i, x) in ch {
            p[i] = x;
        }
        p
    };
    let sets: Vec<(usize, FxKind, Vec<Vec<f32>>)> = vec![
        (
            0,
            FxKind::Tune,
            vec![
                defs(FxKind::Tune),
                with(FxKind::Tune, &[(0, 2.0), (1, 2.0), (2, 0.0)]),
                with(FxKind::Tune, &[(2, 80.0), (3, 50.0), (4, 60.0), (5, 70.0), (6, 3.0), (7, -2.0), (8, 3.0)]),
            ],
        ),
        (
            1,
            FxKind::Voice,
            vec![
                defs(FxKind::Voice),
                with(FxKind::Voice, &[(0, 1.0), (1, 5.0), (3, 1.0)]),
                with(FxKind::Voice, &[(0, 2.0), (2, 4.0), (4, 12.0), (5, -3.0)]),
            ],
        ),
        (
            2,
            FxKind::Rider,
            vec![defs(FxKind::Rider), with(FxKind::Rider, &[(4, 1.0), (8, 0.0)]), with(FxKind::Rider, &[(8, 1.0), (0, 100.0), (5, 0.0)])],
        ),
        (
            3,
            FxKind::Denoise,
            vec![defs(FxKind::Denoise), with(FxKind::Denoise, &[(0, 30.0), (3, 1.0)]), with(FxKind::Denoise, &[(4, 1.0), (2, 90.0)])],
        ),
        (
            4,
            FxKind::Vocoder,
            vec![
                defs(FxKind::Vocoder),
                with(FxKind::Vocoder, &[(0, 1.0), (2, 3.0), (5, 3.0)]),
                with(FxKind::Vocoder, &[(1, 1.0), (23, 1.0), (22, 60.0)]),
            ],
        ),
    ];
    let mut checked = 0;
    for sr in [44_100.0f32, 48_000.0, 96_000.0] {
        let (l, r) = test_voice(sr, 0.6);
        let key = beat_loop(sr, l.len());
        for (flavour, kind, ps) in &sets {
            for p in ps {
                for bs in [64usize, 333, 1024] {
                    let keyed = *kind == FxKind::Vocoder;
                    let mut v = vals();
                    v[idx::MODE] = MODE_LEGACY as f32;
                    v[idx::LEGACY] = *flavour as f32;
                    v[idx::SONG_KEY] = 3.0;
                    v[idx::SONG_SCALE] = 2.0;
                    let (at, cnt) = legacy_rows(*flavour);
                    v[at..at + cnt].copy_from_slice(p);
                    let extra: Vec<(usize, f32)> = if keyed { vec![(30, 3.0), (31, 2.0)] } else { vec![] };
                    let mut old = old_proc(*kind, p, &extra, sr);
                    let mut g = lyric(sr, &v);
                    let mut fx = catalog::new_fx(1, *kind, 128.0);
                    for (k, d) in catalog::params(*kind).iter().enumerate() {
                        fx.params.insert(d.id.to_string(), p[k] as f64);
                    }
                    assert_eq!(g.latency_samples(), catalog::latency(&fx, sr), "{kind:?} latency");
                    let (a, b) = if keyed {
                        (run_key(old.as_mut(), &l, &r, &key, bs, sr), run_key(&mut g, &l, &r, &key, bs, sr))
                    } else {
                        (render_fx(old.as_mut(), &l, &r, bs, sr), render_fx(&mut g, &l, &r, bs, sr))
                    };
                    assert!(a.0 == b.0 && a.1 == b.1, "{kind:?} {p:?} at {sr}, block {bs}");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked >= 135);
}

// ------------------------------------------------------------------ Tune (lyric_tune_accuracy)

fn tune_vals(f: impl Fn(&mut V)) -> V {
    let mut v = vals();
    v[idx::KEY] = 1.0; // C
    v[idx::SCALE] = 2.0; // major
    v[idx::FLEX] = 0.0;
    f(&mut v);
    v
}

#[test]
fn tune_lands_within_5_cents_on_held_notes() {
    let sr = SR;
    for (sung_m, target) in [(57.3f32, 57.0f32), (64.35, 64.0), (59.7, 60.0)] {
        let x = sung(&[(1.0, sung_m)], sr, 0.0, 0.7);
        let o = run(&tune_vals(|_| {}), &x, &x, 256, sr);
        let p = pitch_of(&o.0, sr, (0.5 * sr) as usize, sr as usize);
        assert!((p - target).abs() < 0.05, "{sung_m}: {p}");
    }
}

#[test]
fn distinct_autotune_characters_have_actual_audio_and_zero_intensity_is_identity() {
    let sr = SR;
    let x = sung(&[(1.2, 57.4)], sr, 0.15, 0.7);
    let render = |character, strength| {
        let v = tune_vals(|v| {
            v[TUNE_CHARACTER] = character;
            v[TUNE_AMOUNT] = strength;
            v[idx::KEEP] = 0.0;
        });
        run(&v, &x, &x, 256, sr).0
    };
    let plain = render(0.0, 0.0);
    for character in [1.0, 2.0, 3.0] {
        assert_eq!(render(character, 0.0), plain, "zero character {character}");
    }
    let classic = render(0.0, 100.0);
    let robot = render(1.0, 100.0);
    let high = render(2.0, 100.0);
    let deep = render(3.0, 100.0);
    let at = (0.5 * sr) as usize;
    let end = sr as usize;
    let energy = |a: &[f32]| a[at..end].iter().map(|x| x * x).sum::<f32>();
    let difference = robot[at..end].iter().zip(&classic[at..end]).map(|(a, b)| (a - b) * (a - b)).sum::<f32>();
    assert!(robot.iter().all(|s| s.is_finite()) && energy(&robot) > energy(&classic) * 0.01, "robot is audible");
    assert!(difference > energy(&classic) * 0.20, "robot is not just the classic corrector");
    let matched = (energy(&robot) / energy(&classic)).sqrt();
    assert!((0.70..=1.25).contains(&matched), "robot should match vocal loudness rather than jump: {matched}");
    let hp = pitch_of(&high, sr, at, end);
    let dp = pitch_of(&deep, sr, at, end);
    println!(
        "high {hp:.2} MIDI; deep {dp:.2}; robot/classic RMS {:.2}; difference {:.2}",
        (energy(&robot) / energy(&classic)).sqrt(),
        difference / energy(&classic)
    );
    assert!((hp - 64.0).abs() < 0.30, "high {hp}");
    assert!((dp - 50.0).abs() < 0.30, "deep {dp}");
}

#[test]
fn tune_strength_scales_cents_independently_of_retune_speed() {
    let sr = SR;
    let x = sung(&[(1.2, 57.4)], sr, 0.0, 0.7);
    for speed in [0.0, 40.0] {
        for (strength, target) in [(0.0, 57.4), (50.0, 57.2), (100.0, 57.0)] {
            let v = tune_vals(|v| {
                v[idx::SPEED] = speed;
                v[super::params::TUNE_AMOUNT] = strength;
            });
            let o = run(&v, &x, &x, 256, sr);
            let p = pitch_of(&o.0, sr, (0.6 * sr) as usize, (1.2 * sr) as usize);
            assert!((p - target).abs() < 0.07, "strength {strength} speed {speed}: {p} vs {target}");
        }
    }
}

#[test]
fn flex_leaves_far_notes_and_chord_follow_pulls_less() {
    let sr = SR;
    // a note 45 cents off with Flex 100 (corrects only within 15 cents): left as sung
    let x = sung(&[(1.0, 57.45)], sr, 0.0, 0.7);
    let o = run(&tune_vals(|v| v[idx::FLEX] = 100.0), &x, &x, 256, sr);
    let p = pitch_of(&o.0, sr, (0.5 * sr) as usize, sr as usize);
    assert!((p - 57.45).abs() < 0.05, "flex: {p}");
    // a bend of over 2 semitones is not dragged back to the old note
    let bend = sung(&[(0.4, 57.0), (0.4, 59.3)], sr, 0.0, 0.7);
    let o = run(&tune_vals(|v| v[idx::FLEX] = 100.0), &bend, &bend, 256, sr);
    let p = pitch_of(&o.0, sr, (0.6 * sr) as usize, (0.8 * sr) as usize);
    assert!(p > 58.9, "bend: {p}");
    // chord follow: A (57) sung 40 cents flat; the chord C-E-G has no A
    let x = sung(&[(1.0, 56.6)], sr, 0.0, 0.7);
    let corr = |amt: f32| {
        let v = tune_vals(|v| {
            v[idx::CHORD] = amt;
            v[idx::SONG_CHORD] = (1 | 1 << 4 | 1 << 7) as f32;
        });
        let mut f = lyric(sr, &v);
        let _ = render_fx(&mut f, &x, &x, 256, sr);
        f.tune.m.corr_cents
    };
    let (full, chord) = (corr(0.0), corr(100.0));
    assert!(full > 30.0 && chord <= full * 0.5, "full {full}, chord {chord}");
}

#[test]
fn tune_options_do_what_they_say() {
    let sr = SR;
    let x = sung(&[(1.0, 57.3)], sr, 0.0, 0.7);
    let settled = |v: &V| {
        let o = run(v, &x, &x, 256, sr);
        pitch_of(&o.0, sr, (0.5 * sr) as usize, sr as usize)
    };
    // Keep in key: A + 1 semitone lands on a C major note (B), not on Bb
    let p = settled(&tune_vals(|v| v[idx::TRANSPOSE] = 1.0));
    assert!((p - 59.0).abs() < 0.06 || (p - 57.0).abs() < 0.06, "keep {p}");
    // without Keep in key: A corrected, then a plain semitone up
    let p = settled(&tune_vals(|v| {
        v[idx::TRANSPOSE] = 1.0;
        v[idx::KEEP] = 0.0;
    }));
    assert!((p - 58.0).abs() < 0.06, "plain transpose {p}");
    // reference pitch 432 Hz: the note lands on that tuning
    let p = settled(&tune_vals(|v| v[idx::REF] = 432.0));
    let off = 12.0 * (432.0f32 / 440.0).log2();
    assert!((p - (57.0 + off)).abs() < 0.06, "ref {p}");
    // removed notes are never targets: without A, 57.3 goes to G (55) or B (59)
    let p = settled(&tune_vals(|v| v[idx::REMOVED] = (1 << 9) as f32));
    assert!((p - 55.0).abs() < 0.08 || (p - 59.0).abs() < 0.08, "removed {p}");
    // let-through notes are left alone
    let p = settled(&tune_vals(|v| v[idx::THROUGH] = (1 << 9) as f32));
    assert!((p - 57.3).abs() < 0.06, "through {p}");
    // Key and Scale on Song follow the song rows (D major has C#, not C)
    let y = sung(&[(1.0, 60.6)], sr, 0.0, 0.7);
    let o = run(
        &tune_vals(|v| {
            v[idx::KEY] = 0.0;
            v[idx::SCALE] = 0.0;
            v[idx::SONG_KEY] = 3.0;
            v[idx::SONG_SCALE] = 2.0;
        }),
        &y,
        &y,
        256,
        sr,
    );
    let p = pitch_of(&o.0, sr, (0.5 * sr) as usize, sr as usize);
    assert!((p - 61.0).abs() < 0.06, "song key {p}");
    // MIDI notes: the held note is the target
    let mut f = lyric(sr, &tune_vals(|v| v[idx::NOTES] = 1.0));
    f.note_on(59);
    let o = render_fx(&mut f, &x, &x, 256, sr);
    let p = pitch_of(&o.0, sr, (0.5 * sr) as usize, sr as usize);
    assert!((p - 59.0).abs() < 0.06, "midi {p}");
    // made vibrato: the pitch swings once the delay has passed
    let mut f = lyric(
        sr,
        &tune_vals(|v| {
            v[idx::MV_DEPTH] = 80.0;
            v[idx::MV_DELAY] = 100.0;
            v[idx::MV_ONSET] = 0.0;
        }),
    );
    let long = sung(&[(1.5, 57.0)], sr, 0.0, 0.7);
    let o = render_fx(&mut f, &long, &long, 256, sr);
    let a = pitch_of(&o.0, sr, (0.8 * sr) as usize, (0.85 * sr) as usize);
    let b = pitch_of(&o.0, sr, (0.89 * sr) as usize, (0.94 * sr) as usize);
    let c = pitch_of(&o.0, sr, (0.98 * sr) as usize, (1.03 * sr) as usize);
    let spread = a.max(b).max(c) - a.min(b).min(c);
    assert!(spread > 0.3, "made vibrato {a} {b} {c}");
    // Live: the shorter latency is reported and it still corrects
    let lv = tune_vals(|v| v[idx::DETECT] = 1.0);
    let f = lyric(sr, &lv);
    let lat = f.latency_samples();
    assert!(lat < tune::studio_latency(sr) / 2 && (lat as f32 / sr) < 0.016, "live latency {lat}");
    let p = settled(&lv);
    assert!((p - 57.0).abs() < 0.08, "live {p}");
}

#[test]
fn vibrato_knob_flattens_keeps_or_widens() {
    let sr = SR;
    let x = sung(&[(1.2, 57.0)], sr, 0.4, 0.7);
    let swing = |vib: f32| {
        let o = run(&tune_vals(|v| v[idx::VIBRATO] = vib), &x, &x, 256, sr);
        let mut d = Detector::new(sr);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for (i, &s) in o.0.iter().enumerate() {
            if d.push(s) && i > (0.5 * sr) as usize && d.confidence > 0.6 {
                let m = hz_to_midi(d.hz);
                lo = lo.min(m);
                hi = hi.max(m);
            }
        }
        hi - lo
    };
    let (flat, keep, wide) = (swing(-100.0), swing(0.0), swing(100.0));
    assert!(flat < keep * 0.6 && wide > keep * 1.3, "flat {flat}, keep {keep}, wide {wide}");
}

// ------------------------------------------------------------------ Voice and harmony

fn harmonies_only(v: &V, x: &[f32], sr: f32, notes: &[u8]) -> (Vec<f32>, Vec<f32>) {
    let mut f = lyric(sr, v);
    for &n in notes {
        f.note_on(n);
    }
    let o = render_fx(&mut f, x, x, 256, sr);
    let mut w = v.clone();
    w[idx::V_HARMONY] = 0.0;
    let base = run(&w, x, x, 256, sr);
    (o.0.iter().zip(&base.0).map(|(a, b)| a - b).collect(), o.1.iter().zip(&base.1).map(|(a, b)| a - b).collect())
}

#[test]
fn harmony_voices_land_on_scale_notes() {
    let sr = SR;
    let x = sung(&[(1.0, 57.0)], sr, 0.0, 0.7); // A in C major
    for (kind, interval, want) in [(0.0f32, 2.0f32, 60.0f32), (0.0, 4.0, 64.0), (0.0, -2.0, 53.0), (1.0, 7.0, 64.0), (2.0, 1.0, 60.0)] {
        let mut v = vals();
        v[idx::MODE] = MODE_VOICE as f32;
        v[idx::KEY] = 1.0;
        v[idx::SCALE] = 2.0;
        v[idx::V_HARMONY] = 100.0;
        v[hrow(0, idx::H_TYPE)] = kind;
        v[hrow(0, idx::H_INTERVAL)] = interval;
        v[hrow(0, idx::H_PAN)] = 0.0;
        v[hrow(1, idx::H_ON)] = 0.0;
        v[idx::SONG_CHORD] = (1 | 1 << 4 | 1 << 7) as f32; // C E G
        let (h, _) = harmonies_only(&v, &x, sr, &[]);
        let p = pitch_of(&h, sr, (0.4 * sr) as usize, sr as usize);
        assert!((p - want).abs() < 0.1, "type {kind} interval {interval}: {p}");
    }
    // a MIDI voice follows the held note
    let mut v = vals();
    v[idx::MODE] = MODE_VOICE as f32;
    v[idx::V_HARMONY] = 100.0;
    v[hrow(0, idx::H_TYPE)] = 3.0;
    v[hrow(1, idx::H_ON)] = 0.0;
    let (h, _) = harmonies_only(&v, &x, sr, &[62]);
    let p = pitch_of(&h, sr, (0.4 * sr) as usize, sr as usize);
    assert!((p - 62.0).abs() < 0.1, "midi voice {p}");
}

#[test]
fn harmony_pan_solo_and_gate() {
    let sr = SR;
    let x = sung(&[(0.8, 57.0)], sr, 0.0, 0.7);
    let mut v = vals();
    v[idx::MODE] = MODE_VOICE as f32;
    v[idx::V_HARMONY] = 100.0;
    v[idx::V_SPREAD] = 100.0;
    v[hrow(0, idx::H_PAN)] = -100.0;
    v[hrow(1, idx::H_PAN)] = 100.0;
    v[hrow(1, idx::H_SOLO)] = 1.0;
    let (hl, hr) = harmonies_only(&v, &x, sr, &[]);
    let s = (0.3 * sr) as usize;
    assert!(rms(&hr[s..]) > 10.0 * rms(&hl[s..]), "solo voice 2 on the right: {} {}", rms(&hl[s..]), rms(&hr[s..]));
    // gate above the voice's level: no harmonies
    v[idx::HARM_GATE] = -20.0;
    let quiet = sung(&[(0.8, 57.0)], sr, 0.0, 0.05);
    let (hl, hr) = harmonies_only(&v, &quiet, sr, &[]);
    assert!(rms(&hl[s..]) + rms(&hr[s..]) < 1e-4);
}

#[test]
fn voice_styles_shift_as_the_engine_voice() {
    let sr = SR;
    let x = sung(&[(1.0, 57.3)], sr, 0.0, 0.7);
    for (style, pitch, want) in [(0.0f32, -5.0f32, 52.3f32), (1.0, 0.0, 57.0), (2.0, 2.0, 62.0)] {
        let mut v = vals();
        v[idx::MODE] = MODE_VOICE as f32;
        v[idx::V_STYLE] = style;
        v[idx::V_PITCH] = pitch;
        let o = run(&v, &x, &x, 256, sr);
        let p = pitch_of(&o.0, sr, (0.5 * sr) as usize, sr as usize);
        assert!((p - want).abs() < 0.08, "style {style}: {p}");
    }
}

// ------------------------------------------------------------------ Level (lyric_level)

#[test]
fn level_music_follows_the_beat_and_never_rides_silence() {
    let sr = SR;
    let n = (6.0 * sr) as usize;
    // vocal: one long phrase; key: quiet for 3 s, then 12 dB louder
    let x = sung(&[(6.0, 60.0)], sr, 0.1, 0.25);
    let beat = beat_loop(sr, n);
    let key: Vec<f32> = beat.iter().enumerate().map(|(i, b)| if i < n / 2 { b * 0.25 } else { *b }).collect();
    let mut v = vals();
    v[idx::MODE] = MODE_LEVEL as f32;
    v[idx::L_MUSIC] = 100.0;
    v[idx::L_UP] = 12.0;
    let mut f = lyric(sr, &v);
    let mut at = 0;
    let mut late = 0.0;
    let (mut a, mut b) = (x.clone(), x.clone());
    while at < n {
        let end = (at + 512).min(n);
        let k = &key[at..end];
        f.process_sidechain(&mut a[at..end], &mut b[at..end], Sidechain { mono: k, l: k, r: k }, &ctx(sr, 0.0));
        if at > (4.5 * sr) as usize && late == 0.0 {
            late = f.music_db();
        }
        at = end;
    }
    assert!(late > 2.0 && late <= level::MUSIC_DB + 1e-3, "music offset {late}");
    // a steady loop does not pump the vocal: the Music gain barely moves from beat to beat
    let mut f = lyric(sr, &v);
    let (mut a, mut b) = (x.clone(), x.clone());
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    let mut at = 0;
    while at < n {
        let end = (at + 256).min(n);
        let k = &beat[at..end];
        f.process_sidechain(&mut a[at..end], &mut b[at..end], Sidechain { mono: k, l: k, r: k }, &ctx(sr, 0.0));
        if at > (3.0 * sr) as usize {
            lo = lo.min(f.music_gain_db());
            hi = hi.max(f.music_gain_db());
        }
        at = end;
    }
    assert!(hi - lo < 0.5, "pumping {lo}..{hi} dB");
    // silence with a loud key: nothing comes out, nothing is boosted
    let z = vec![0.0f32; n];
    let mut f = lyric(sr, &v);
    let o = run_key(&mut f, &z, &z, &key, 512, sr);
    assert!(peak(&o.0) == 0.0);
    assert!(f.music_db() <= 0.0);
}

#[test]
fn level_evens_words() {
    let sr = SR;
    // words alternating 12 dB apart
    let mut x = Vec::new();
    for k in 0..10 {
        let amp = if k % 2 == 0 { 0.4 } else { 0.1 };
        x.extend(sung(&[(0.35, 60.0 + (k % 3) as f32), (0.05, 0.0)], sr, 0.0, amp));
    }
    let mut v = vals();
    v[idx::MODE] = MODE_LEVEL as f32;
    v[idx::L_AMOUNT] = 100.0;
    v[idx::L_UP] = 12.0;
    v[idx::L_DOWN] = 12.0;
    let o = run(&v, &x, &x, 512, sr);
    let word = |s: &[f32], k: usize| db(rms(&s[(k as f32 * 0.4 * sr) as usize + 2000..((k as f32 * 0.4 + 0.35) * sr) as usize]));
    let before = word(&x, 6) - word(&x, 7);
    let after = word(&o.0, 6) - word(&o.0, 7);
    assert!(after < before - 3.0, "before {before} dB, after {after} dB");
}

// ------------------------------------------------------------------ Clean (lyric_clean)

#[test]
fn clean_takes_hiss_off_and_leaves_the_voice() {
    let sr = SR;
    let n = (4.0 * sr) as usize;
    let mut g = Lcg(5);
    let hiss: Vec<f32> = (0..n).map(|_| g.bi() * crate::dsp::db_to_gain(-50.0) * 1.7).collect();
    let voice = sung(&[(1.5, 0.0), (1.5, 60.0), (1.0, 0.0)], sr, 0.1, 0.5);
    let x: Vec<f32> = voice.iter().zip(&hiss).map(|(a, b)| a + b).collect();
    let mut v = vals();
    v[idx::MODE] = MODE_CLEAN as f32;
    v[idx::C_AMOUNT] = 30.0;
    v[idx::C_HISS] = 100.0;
    let mut f = lyric(sr, &v);
    let lat = f.latency_samples();
    let o = render_fx(&mut f, &x, &x, 512, sr);
    let pause_in = rms(&hiss[(3.3 * sr) as usize..(3.9 * sr) as usize]);
    let pause_out = rms(&o.0[(3.3 * sr) as usize + lat..(3.9 * sr) as usize]);
    let drop = db(pause_in) - db(pause_out);
    assert!(drop >= 15.0, "hiss drop {drop} dB");
    let v_in = db(rms(&voice[(2.0 * sr) as usize..(2.8 * sr) as usize]));
    let v_out = db(rms(&o.0[(2.0 * sr) as usize + lat..(2.8 * sr) as usize + lat]));
    assert!((v_in - v_out).abs() <= 0.5, "voice {v_in} -> {v_out}");
}

#[test]
fn clean_removes_hum_and_its_harmonics() {
    let sr = SR;
    let n = (4.0 * sr) as usize;
    let hum: Vec<f32> = (0..n)
        .map(|i| (1..=8).map(|h| (std::f32::consts::TAU * 60.0 * h as f32 * i as f32 / sr).sin() * 0.05 / h as f32).sum::<f32>())
        .collect();
    let mut v = vals();
    v[idx::MODE] = MODE_CLEAN as f32;
    v[idx::C_HUM] = 100.0;
    v[idx::C_AMOUNT] = 0.0;
    let mut f = lyric(sr, &v);
    let o = render_fx(&mut f, &hum, &hum, 512, sr);
    assert!((f.hum_base() - 60.0).abs() < 0.3, "base {}", f.hum_base());
    let drop = db(rms(&hum[(3.0 * sr) as usize..])) - db(rms(&o.0[(3.0 * sr) as usize..]));
    assert!(drop >= 30.0, "hum drop {drop} dB");
    // a fixed 50 Hz base too
    let hum50: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * 50.0 * i as f32 / sr).sin() * 0.1).collect();
    v[idx::C_HUMBASE] = 1.0;
    let o = run(&v, &hum50, &hum50, 512, sr);
    let drop = db(rms(&hum50[(2.0 * sr) as usize..])) - db(rms(&o.0[(2.0 * sr) as usize..]));
    assert!(drop >= 30.0, "50 Hz drop {drop} dB");
}

#[test]
fn clean_lowers_breaths_and_repairs_clicks() {
    let sr = SR;
    // vowels with breaths (noise bursts well under the voice) between them
    let mut x = Vec::new();
    let mut g = Lcg(9);
    for k in 0..4 {
        x.extend(sung(&[(1.0, 60.0 + k as f32)], sr, 0.1, 0.5));
        for _ in 0..(0.4 * sr) as usize {
            x.push(g.bi() * 0.03);
        }
    }
    let mut v = vals();
    v[idx::MODE] = MODE_CLEAN as f32;
    v[idx::C_AMOUNT] = 0.0;
    v[idx::C_BREATHS] = 6.0;
    let mut f = lyric(sr, &v);
    let lat = f.latency_samples();
    let o = render_fx(&mut f, &x, &x, 512, sr);
    let last = x.len() - (0.1 * sr) as usize - lat;
    let w = (0.15 * sr) as usize;
    let drop = db(rms(&x[last - w..last])) - db(rms(&o.0[last - w + lat..last + lat]));
    assert!((3.0..=9.0).contains(&drop), "breath drop {drop} dB");
    // a 0.5 ms click on a sung note
    let mut y = sung(&[(1.0, 60.0)], sr, 0.0, 0.3);
    let c = (0.6 * sr) as usize;
    for k in 0..24 {
        y[c + k] += if k % 2 == 0 { 0.6 } else { -0.6 };
    }
    let mut v = vals();
    v[idx::MODE] = MODE_CLEAN as f32;
    v[idx::C_AMOUNT] = 0.0;
    v[idx::C_CLICKS] = 100.0;
    let mut f = lyric(sr, &v);
    let lat = f.latency_samples();
    let o = render_fx(&mut f, &y, &y, 512, sr);
    let seg = |s: &[f32], off: usize| peak(&s[c - 48 + off..c + 72 + off]);
    assert!(seg(&o.0, lat) < 0.5 * seg(&y, 0), "click {} -> {}", seg(&y, 0), seg(&o.0, lat));
}

#[test]
fn clean_never_adds_gain_and_listen_plays_the_removed_part() {
    let sr = SR;
    let n = (2.0 * sr) as usize;
    let mut g = Lcg(2);
    let x: Vec<f32> = (0..n).map(|_| g.bi() * 0.05).collect();
    let mut v = vals();
    v[idx::MODE] = MODE_CLEAN as f32;
    v[idx::C_AMOUNT] = 20.0;
    let o = run(&v, &x, &x, 512, sr);
    assert!(rms(&o.0[n / 2..]) <= rms(&x[n / 2..]) * 1.05);
    v[idx::C_LISTEN] = 1.0;
    let removed = run(&v, &x, &x, 512, sr);
    // output + removed = the input, delayed
    let lat = clean::latency(sr);
    let d = (n / 2..n).fold(0.0f32, |m, i| m.max((o.0[i] + removed.0[i] - x[i - lat]).abs()));
    assert!(d < 1e-4, "{d}");
}

// ------------------------------------------------------------------ Talk (lyric_talk)

#[test]
fn talk_engines_are_finite_and_bounded_with_a_full_scale_carrier() {
    let sr = SR;
    let (l, r) = test_voice(sr, 1.0);
    let carrier: Vec<f32> = (0..l.len()).map(|i| if (i / 100) % 2 == 0 { 1.0 } else { -1.0 }).collect();
    for engine in 0..ENGINES.len() {
        for car in 0..CARRIERS.len() {
            let mut v = vals();
            v[idx::MODE] = MODE_TALK as f32;
            v[idx::T_ENGINE] = engine as f32;
            v[idx::T_CARRIER] = car as f32;
            let mut f = lyric(sr, &v);
            f.note_on(48);
            f.note_on(55);
            let o = run_key(&mut f, &l, &r, &carrier, 256, sr);
            assert!(all_finite(&o.0) && all_finite(&o.1), "{} {}", ENGINES[engine], CARRIERS[car]);
            let pk = peak(&o.0).max(peak(&o.1));
            assert!(pk < 3.0 && pk > 1e-4, "{} {}: {pk}", ENGINES[engine], CARRIERS[car]);
        }
    }
}

// ------------------------------------------------------------------ Edit (lyric_edit_ops)

fn two_notes(sr: f32) -> (Vec<f32>, Vec<f32>) {
    let x = sung(&[(0.5, 57.0), (0.1, 0.0), (0.5, 62.0)], sr, 0.0, 0.6);
    (x.clone(), x)
}

#[test]
fn edit_moves_only_the_selected_note_and_renders_deterministically() {
    let sr = SR;
    let (l, r) = two_notes(sr);
    let mut t = EditTake::analyze(&l, &r, sr);
    assert_eq!(t.notes.len(), 2);
    t.notes[0].shift = 200.0;
    let (a, _) = t.render();
    let (b, _) = t.render();
    assert!(a == b);
    let p0 = pitch_of(&a, sr, (0.15 * sr) as usize, (0.45 * sr) as usize);
    let p1 = pitch_of(&a, sr, (0.75 * sr) as usize, (1.05 * sr) as usize);
    assert!((p0 - 59.0).abs() < 0.1 && (p1 - 62.0).abs() < 0.1, "{p0} {p1}");
}

#[test]
fn edit_macros_change_only_the_selection() {
    let sr = SR;
    let x = sung(&[(0.5, 57.3), (0.1, 0.0), (0.5, 62.4)], sr, 0.0, 0.6);
    let mut y = sung(&[(0.5, 57.3)], sr, 0.0, 0.2);
    y.extend(sung(&[(0.1, 0.0), (0.5, 62.4)], sr, 0.0, 0.6));
    let mut t = EditTake::analyze(&x, &x, sr);
    let before = t.notes.clone();
    t.tidy(&[0], 1.0, 0.5, 0, crate::pitch::scale_mask(1));
    assert!((t.notes[0].shift + 30.0).abs() < 8.0, "tidy shift {}", t.notes[0].shift);
    assert_eq!(t.notes[1], before[1]);
    let mut t = EditTake::analyze(&y, &y, sr);
    let before = t.notes.clone();
    t.even_notes(&[0, 1], 1.0);
    assert!(t.notes[0].gain_db > 3.0 && t.notes[1].gain_db < 0.0, "{} {}", t.notes[0].gain_db, t.notes[1].gain_db);
    let mut t2 = EditTake::analyze(&y, &y, sr);
    t2.even_notes(&[0], 1.0);
    assert_eq!(t2.notes[1], before[1]);
    t2.snap_to_grid(&[1], 0.25, 1.0);
    let s = t2.notes[1].start + t2.notes[1].offset;
    assert!((s / 0.25 - (s / 0.25).round()).abs() < 1e-9);
    assert_eq!(t2.notes[0].offset, 0.0);
    t2.set_sibilant_balance(&[1], -6.0);
    assert_eq!(t2.notes[0].sib_db, 0.0);
    // split and join
    let mut t3 = EditTake::analyze(&x, &x, sr);
    let mid = (t3.notes[0].start + t3.notes[0].end) * 0.5;
    assert!(t3.split(0, mid));
    assert_eq!(t3.notes.len(), 3);
    assert!(t3.join(0));
    assert_eq!(t3.notes.len(), 2);
}

#[test]
fn edit_wobble_and_drift_shape_the_curve() {
    let sr = SR;
    let x = sung(&[(1.0, 57.0)], sr, 0.4, 0.6);
    let mut t = EditTake::analyze(&x, &x, sr);
    let range = |c: &[f32], t: &EditTake| {
        let rate = t.analysis.rate as f64;
        let (a, b) = ((t.notes[0].start * rate) as usize + 20, (t.notes[0].end * rate) as usize - 20);
        let v: Vec<f32> = c[a..b].iter().copied().filter(|x| !x.is_nan()).collect();
        v.iter().fold(f32::MIN, |m, x| m.max(*x)) - v.iter().fold(f32::MAX, |m, x| m.min(*x))
    };
    let sung_r = range(&t.curve(), &t);
    t.notes[0].wobble = 0.0;
    let flat = range(&t.curve(), &t);
    t.notes[0].wobble = 2.0;
    let wide = range(&t.curve(), &t);
    assert!(flat < sung_r * 0.5 && wide > sung_r * 1.5, "{flat} {sung_r} {wide}");
}

#[test]
fn edit_render_plays_in_place_and_swaps_without_clicks() {
    let sr = SR;
    let (l, r) = two_notes(sr);
    let mut t = EditTake::analyze(&l, &r, sr);
    t.notes[1].gain_db = -12.0;
    let rd = t.to_render(0.0, BPM);
    let mut v = vals();
    v[idx::MODE] = MODE_EDIT as f32;
    let mut f = lyric(sr, &v);
    let back = f.swap_data(Box::new(rd.clone()));
    assert!(back.is_none());
    let o = render_fx(&mut f, &l, &r, 256, sr);
    let s = (0.75 * sr) as usize;
    let drop = db(rms(&l[s..s + 10_000])) - db(rms(&o.0[s..s + 10_000]));
    assert!((drop - 12.0).abs() < 1.5, "edited level {drop}");
    assert!(click_score(&o.0) < 0.5);
    // A/B: the original
    v[idx::E_AB] = 1.0;
    f.set_values(&v[..]);
    f.reset();
    let o2 = render_fx(&mut f, &l, &r, 256, sr);
    assert!(max_diff(&o2.0[2000..], &l[2000..]) < 1e-5);
    // a second render swaps in and hands the first back
    let back = f.swap_data(Box::new(rd));
    assert!(back.unwrap().downcast::<EditRender>().is_ok());
    let mut p = EditPlay::default();
    p.prepare(sr);
    assert!(p.render.is_none());
}

// ------------------------------------------------------------------ throws, mix, latency

#[test]
fn throw_rings_after_the_phrase_and_ducks_under_it() {
    let sr = SR;
    let x = sung(&[(0.8, 60.0), (1.2, 0.0)], sr, 0.0, 0.5);
    let mut v = vals();
    v[idx::MODE] = MODE_VOICE as f32;
    let dry = run(&v, &x, &x, 256, sr);
    v[idx::TH_SEND] = 60.0;
    v[idx::TH_DUCK] = 24.0;
    let wet = run(&v, &x, &x, 256, sr);
    let after = (1.0 * sr) as usize..(1.6 * sr) as usize;
    assert!(rms(&wet.0[after.clone()]) > 50.0 * rms(&dry.0[after]).max(1e-7));
    // while singing the return is ducked: the sum stays near the dry vocal
    let during = (0.5 * sr) as usize..(0.75 * sr) as usize;
    let diff: Vec<f32> = wet.0[during.clone()].iter().zip(&dry.0[during.clone()]).map(|(a, b)| a - b).collect();
    assert!(rms(&diff) < 0.35 * rms(&dry.0[during]), "ducked return {}", rms(&diff));
}

#[test]
fn reported_latency_lines_up_mix() {
    let sr = SR;
    let x = sung(&[(0.8, 60.0)], sr, 0.0, 0.5);
    for m in [MODE_TUNE, MODE_VOICE, MODE_CLEAN, MODE_LEVEL, MODE_TALK, MODE_EDIT] {
        let mut v = vals();
        v[idx::MODE] = m as f32;
        v[idx::MIX] = 0.0;
        let mut f = lyric(sr, &v);
        let lat = f.latency_samples();
        assert_eq!(lat, latency_of(&v, sr));
        let o = render_fx(&mut f, &x, &x, 256, sr);
        // Mix 0: the input, delayed by exactly the reported latency
        let d = (lat + 100..x.len()).fold(0.0f32, |a, i| a.max((o.0[i] - x[i - lat]).abs()));
        assert!(d < 1e-5, "{}: {d}", MODES[m]);
    }
}

#[test]
fn plain_words_say_what_happens() {
    let sr = SR;
    let x = sung(&[(0.6, 57.3), (0.1, 0.0), (0.6, 59.6)], sr, 0.0, 0.6);
    let mut f = lyric(sr, &tune_vals(|_| {}));
    let _ = render_fx(&mut f, &x, &x, 256, sr);
    let w = f.plain_words();
    assert!(w.starts_with("pulling 2 notes"), "{w}");
}

// ------------------------------------------------------------------ CPU (lyric_cpu; opt-in)

/// µs per 128-sample block at 48 kHz for each setup of the doc's budget table, against a
/// generous multiple of the budget (this machine is shared and not an Apple Silicon core).
/// Run with `--ignored` in release.
#[test]
#[ignore]
fn cpu_stays_within_a_generous_multiple_of_the_budget() {
    let sr = SR;
    let (l, r) = test_voice(sr, 4.0);
    type Setup = (&'static str, f32, Vec<(usize, f32)>);
    let setups: [Setup; 9] = [
        // the old effects as they run today, for scale on this machine
        ("Engine Tune (Legacy)", 20.0, vec![(idx::MODE, 6.0), (idx::LEGACY, 0.0)]),
        ("Engine Vocoder 32 (Legacy)", 50.0, vec![(idx::MODE, 6.0), (idx::LEGACY, 4.0), (L_VOCODER + 5, 3.0)]),
        ("Tune", 20.0, vec![]),
        ("Tune Live", 25.0, vec![(idx::DETECT, 1.0)]),
        ("Voice + 4 harmonies", 90.0, vec![(idx::MODE, 2.0), (idx::V_HARMONY, 80.0), (hrow(2, idx::H_ON), 1.0), (hrow(3, idx::H_ON), 1.0)]),
        ("Level Live", 5.0, vec![(idx::MODE, 3.0)]),
        ("Clean", 45.0, vec![(idx::MODE, 4.0), (idx::C_HUM, 100.0), (idx::C_BREATHS, 6.0), (idx::C_CLICKS, 100.0)]),
        ("Talk Bank 32", 50.0, vec![(idx::MODE, 5.0), (idx::T_BANDS, 3.0)]),
        ("Talk Tube", 50.0, vec![(idx::MODE, 5.0), (idx::T_ENGINE, 1.0)]),
    ];
    for (name, budget, rows) in setups {
        let mut v = vals();
        for (i, x) in rows {
            v[i] = x;
        }
        let mut f = lyric(sr, &v);
        let t0 = std::time::Instant::now();
        let _ = render_fx(&mut f, &l, &r, 128, sr);
        let blocks = l.len() / 128;
        let us = t0.elapsed().as_secs_f64() * 1e6 / blocks as f64;
        println!("{name}: {us:.1} µs per block (budget {budget} µs)");
        assert!(us < budget as f64 * 10.0, "{name}: {us} µs");
    }
}
