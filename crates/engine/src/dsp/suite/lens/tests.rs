//! Lens's tests: the table and presets, pass-through (bit for bit, NaN included), block-size
//! and rate independence, the Analyzer compat, the EBU Tech 3341 / 3342 cases that can be
//! synthesized, PSR/PLR, stats, stereo bands, kick against bass, the spectrum, compare, and
//! one Health fixture per check (design section 10).

use super::health::{State, CHECKS, CLASH, CLIPPING, LOUDNESS, LOW_END, MONO, PHASE, SQUASH, TONE_CHECK};
use super::params::{idx, PRESETS};
use super::*;
use crate::dsp::suite::testkit::*;
use crate::processor::Sidechain;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

fn lens(sr: f32) -> Lens {
    let mut l = Lens::default();
    l.prepare(sr, 2048);
    l
}

fn with(sr: f32, set: &[(usize, f32)]) -> Lens {
    let mut l = lens(sr);
    let mut v = *l.values();
    for &(i, x) in set {
        v[i] = x;
    }
    l.set_values(&v);
    l
}

fn meters(l: &Lens) -> [f32; METERS] {
    let mut o = [0.0; METERS];
    l.meters(&mut o);
    o
}

fn db_to_amp(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn feed(l: &mut Lens, a: &[f32], b: &[f32], bs: usize, sr: f32) -> (Vec<f32>, Vec<f32>) {
    render_fx(l, a, b, bs, sr)
}

fn feed_key(l: &mut Lens, a: &[f32], b: &[f32], ka: &[f32], kb: &[f32], bs: usize, sr: f32) {
    let (mut ol, mut or) = (a.to_vec(), b.to_vec());
    let mono: Vec<f32> = ka.iter().zip(kb).map(|(x, y)| 0.5 * (x + y)).collect();
    let mut at = 0;
    while at < a.len() {
        let end = (at + bs).min(a.len());
        let key = Sidechain { mono: &mono[at..end], l: &ka[at..end], r: &kb[at..end] };
        l.process_sidechain(&mut ol[at..end], &mut or[at..end], key, &ctx(sr, 0.0));
        at = end;
    }
    assert!(bits_eq(&ol, a) && bits_eq(&or, b));
}

fn bits_eq(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

fn stereo_sine(sr: f32, hz: f32, amp: f32, secs: f32) -> (Vec<f32>, Vec<f32>) {
    let s = sine(hz, sr, (sr * secs) as usize, amp);
    (s.clone(), s)
}

/// A level schedule of a stereo sine: (seconds, dBFS) pieces.
fn sine_steps(sr: f32, hz: f32, pieces: &[(f32, f32)]) -> (Vec<f32>, Vec<f32>) {
    let mut v = Vec::new();
    for &(secs, dbfs) in pieces {
        let a = if dbfs <= -200.0 { 0.0 } else { db_to_amp(dbfs) };
        let n = (sr * secs).round() as usize;
        let start = v.len();
        v.extend((0..n).map(|i| a * (TAU * hz * ((start + i) as f64 / sr as f64).fract() as f32).sin()));
    }
    (v.clone(), v)
}

// ------------------------------------------------------------------ table and presets

#[test]
fn table_is_valid_and_face_controls_come_first() {
    kit::check_table(&TABLE).unwrap();
    assert_eq!(TABLE.len(), N);
    let ids: Vec<&str> = TABLE[..8].iter().map(|d| d.id).collect();
    assert_eq!(ids, ["prism", "lufs", "peak", "target", "ribbon", "health", "iris", "compare"]);
    assert_eq!(TABLE[idx::VIEW].options.unwrap().len(), 6);
}

#[test]
fn every_preset_loads_and_passes_audio_through() {
    assert!(PRESETS.len() >= 13);
    let sr = 48_000.0;
    let n = (sr * 3.0) as usize;
    let a = beat_loop(sr, n);
    let b: Vec<f32> = a.iter().zip(noise(3, n, 0.05)).map(|(x, y)| x + y).collect();
    for p in PRESETS {
        let mut v = [0.0; N];
        kit::preset_values(&TABLE, p, &mut v).unwrap();
        let mut l = lens(sr);
        l.set_values(&v);
        let (ol, or) = feed(&mut l, &a, &b, 256, sr);
        assert!(bits_eq(&ol, &a) && bits_eq(&or, &b), "{}", p.name);
        assert!(click_score(&ol) <= click_score(&a), "{}", p.name);
        assert!(meters(&l).iter().all(|x| x.is_finite()), "{}", p.name);
        assert!(snapshot_finite(&l.snapshot()), "{}", p.name);
    }
}

fn snapshot_finite(s: &LensSnapshot) -> bool {
    let arrs = [&s.spec.main, &s.spec.second, &s.spec.peak, &s.spec.key, &s.spec.long_term, &s.spec.diff, &s.spec.clash];
    arrs.iter().all(|a| a.iter().all(|x| x.is_finite()))
        && s.spec.tone.iter().chain(s.spec.tone_key.iter()).all(|x| x.is_finite())
        && s.stereo.xy.iter().all(|x| x.is_finite())
        && [s.loud.m, s.loud.s, s.loud.i, s.loud.psr, s.loud.plr, s.loud.tp_3s].iter().all(|x| x.is_finite())
        && s.loud.platforms.iter().chain(s.loud.sections.iter()).all(|x| x.is_finite())
        && s.chans.iter().all(|c| [c.rms_now, c.rms_total, c.peak, c.true_peak, c.crest, c.dc, c.k_level].iter().all(|x| x.is_finite()))
        && s.cmp.overlay_main.iter().chain(s.cmp.overlay_key.iter()).all(|x| x.is_finite())
        && [s.cmp.match_db, s.cmp.onset_phase, s.spec.clash_max, s.spec.rumble].iter().all(|x| x.is_finite())
        && s.health.items.iter().all(|i| i.value.is_finite())
}

#[test]
fn every_row_at_its_extremes_measures_finite_and_passes_through() {
    let sr = 48_000.0;
    let n = (sr * 1.2) as usize;
    let a = beat_loop(sr, n);
    let b = noise(9, n, 0.2);
    let ka = sine(50.0, sr, n, 0.5);
    for (i, x) in extremes(&TABLE) {
        let mut l = with(sr, &[(i, x)]);
        let (ol, or) = feed(&mut l, &a, &b, 333, sr);
        assert!(bits_eq(&ol, &a) && bits_eq(&or, &b), "row {} = {x}", TABLE[i].id);
        feed_key(&mut l, &a, &b, &ka, &ka, 128, sr);
        assert!(meters(&l).iter().all(|m| m.is_finite()), "row {} = {x}", TABLE[i].id);
        assert!(snapshot_finite(&l.snapshot()), "row {} = {x}", TABLE[i].id);
    }
}

#[test]
fn two_thousand_random_settings_stay_finite() {
    let sr = 48_000.0;
    let mut g = Lcg(42);
    let mut l = lens(sr);
    let chunk = 2400;
    let mut v = [0.0; N];
    for k in 0..2000 {
        random_values(&TABLE, &mut g, &mut v);
        l.set_values(&v);
        let a: Vec<f32> = (0..chunk).map(|_| g.bi() * 0.9).collect();
        let b: Vec<f32> = (0..chunk).map(|_| g.bi() * 0.9).collect();
        if k % 3 == 0 {
            feed_key(&mut l, &a, &b, &b, &a, 300, sr);
        } else {
            let (ol, _) = feed(&mut l, &a, &b, 300, sr);
            assert!(bits_eq(&ol, &a));
        }
        if k % 50 == 0 {
            assert!(meters(&l).iter().all(|m| m.is_finite()), "set {k}");
            assert!(snapshot_finite(&l.snapshot()), "set {k}");
        }
    }
    assert!(meters(&l).iter().all(|m| m.is_finite()));
}

// ------------------------------------------------------------------ never a change

#[test]
fn output_is_the_input_bit_for_bit_in_every_view_rate_and_block_size() {
    for sr in [44_100.0, 96_000.0] {
        let n = (sr * 1.5) as usize;
        let mut a = beat_loop(sr, n);
        let mut b = noise(5, n, 0.7);
        // non-finite samples and denormals pass untouched too
        a[1000] = f32::NAN;
        b[2000] = f32::INFINITY;
        a[3000] = f32::NEG_INFINITY;
        b[4000] = 1e-40;
        for view in 0..6 {
            for bs in [64, 128, 256, 1024] {
                let mut l = with(sr, &[(idx::VIEW, view as f32)]);
                let (ol, or) = feed(&mut l, &a, &b, bs, sr);
                assert!(bits_eq(&ol, &a) && bits_eq(&or, &b), "view {view} block {bs} at {sr}");
                assert!(meters(&l).iter().all(|m| m.is_finite()));
                assert_eq!(l.snapshot().chans[0].bad, 2);
                assert_eq!(l.snapshot().chans[1].bad, 1);
            }
        }
    }
}

#[test]
fn switching_views_and_settings_mid_play_does_not_click() {
    let sr = 48_000.0;
    let n = (sr * 2.0) as usize;
    let a = beat_loop(sr, n);
    let mut l = lens(sr);
    let (mut ol, mut or) = (a.clone(), a.clone());
    let mut at = 0;
    let mut k = 0;
    while at < n {
        let end = (at + 512).min(n);
        l.set_plugin_param(idx::VIEW as u32, (k % 6) as f32 / 5.0);
        l.set_plugin_param(idx::PRISM as u32, (k % 4) as f32 / 3.0);
        l.process(&mut ol[at..end], &mut or[at..end], &ctx(sr, 0.0));
        at = end;
        k += 1;
    }
    assert_eq!(click_score(&ol), click_score(&a));
    assert!(bits_eq(&ol, &a) && bits_eq(&or, &a));
}

#[test]
fn same_input_twice_reads_the_same() {
    let sr = 48_000.0;
    let n = (sr * 4.0) as usize;
    let a = beat_loop(sr, n);
    let b = noise(4, n, 0.3);
    let mut x = with(sr, &[(idx::COMPARE, 2.0)]);
    let mut y = with(sr, &[(idx::COMPARE, 2.0)]);
    feed_key(&mut x, &a, &b, &b, &a, 256, sr);
    feed_key(&mut y, &a, &b, &b, &a, 256, sr);
    assert_eq!(meters(&x), meters(&y));
    assert!(x.snapshot() == y.snapshot());
    assert_eq!(x.spectrogram().0[..], y.spectrogram().0[..]);
}

#[test]
fn readings_do_not_depend_on_the_block_size() {
    let sr = 48_000.0;
    let n = (sr * 4.0) as usize + 77;
    let a = beat_loop(sr, n);
    let b: Vec<f32> = noise(8, n, 0.25).iter().zip(&a).map(|(x, y)| x - 0.5 * y).collect();
    for set in [vec![(idx::COMPARE, 2.0)], vec![(idx::PRISM, 2.0), (idx::SECOND, 5.0), (idx::COMPARE, 1.0)], vec![(idx::ECO, 1.0)]] {
        let mut want: Option<(LensSnapshot, [f32; METERS])> = None;
        for bs in BLOCKS {
            let mut l = with(sr, &set);
            feed_key(&mut l, &a, &b, &b, &a, bs, sr);
            let got = (l.snapshot(), meters(&l));
            match &want {
                None => want = Some(got),
                Some(w) => {
                    assert_eq!(w.1, got.1, "meters, block {bs}");
                    assert!(w.0 == got.0, "snapshot, block {bs}");
                }
            }
        }
    }
}

// ------------------------------------------------------------------ the Analyzer it absorbs

#[test]
fn meters_0_to_9_are_the_analyzers_bit_for_bit() {
    use crate::dsp::loudness::Loudness;
    for sr in RATES {
        let n = (sr * 6.0) as usize;
        let a = beat_loop(sr, n);
        let b: Vec<f32> = a.iter().zip(noise(11, n, 0.2)).map(|(x, y)| 0.7 * x + y).collect();
        let mut an = Loudness::default();
        an.prepare(sr, 4096);
        let mut l = lens(sr);
        let sizes = [64usize, 1, 37, 512, 4096, 333];
        let (mut x1, mut y1, mut x2, mut y2) = (a.clone(), b.clone(), a.clone(), b.clone());
        let mut at = 0;
        let mut k = 0;
        while at < n {
            let end = (at + sizes[k % sizes.len()]).min(n);
            let playing = !(k == 20 || k == 21);
            let c = ProcessCtx { sample_rate: sr, bpm: 120.0, beat: 0.0, playing };
            an.process(&mut x1[at..end], &mut y1[at..end], &c);
            l.process(&mut x2[at..end], &mut y2[at..end], &c);
            let (mut ma, mut ml) = ([0f32; METERS], [0f32; METERS]);
            an.meters(&mut ma);
            l.meters(&mut ml);
            for j in 0..10 {
                assert_eq!(ma[j].to_bits(), ml[j].to_bits(), "slot {j} at {sr}, block {k}");
            }
            at = end;
            k += 1;
        }
        assert!(bits_eq(&x1, &x2) && bits_eq(&y1, &y2));
    }
}

// ------------------------------------------------------------------ BS.1770 / EBU R128

#[test]
fn bs1770_997hz_one_channel_reads_minus_3_01_at_every_rate() {
    for sr in RATES {
        let mut l = lens(sr);
        let n = (sr * 5.0) as usize;
        let s = sine(997.0, sr, n, 1.0);
        feed(&mut l, &s, &vec![0.0; n], 512, sr);
        let m = meters(&l);
        assert!((m[2] + 3.01).abs() < 0.05, "{sr}: integrated {}", m[2]);
        assert!((m[1] + 3.01).abs() < 0.05, "{sr}: short-term {}", m[1]);
        assert!((m[0] + 3.01).abs() < 0.05, "{sr}: momentary {}", m[0]);
    }
}

/// Integrated loudness of a schedule.
fn integrated(pieces: &[(f32, f32)], sr: f32) -> f32 {
    let mut l = lens(sr);
    let (a, b) = sine_steps(sr, 1000.0, pieces);
    feed(&mut l, &a, &b, 1024, sr);
    meters(&l)[2]
}

#[test]
fn ebu_3341_cases_1_to_5() {
    let cases: [(&[(f32, f32)], f32); 5] = [
        (&[(20.0, -23.0)], -23.0),
        (&[(20.0, -33.0)], -33.0),
        (&[(10.0, -36.0), (60.0, -23.0), (10.0, -36.0)], -23.0),
        (&[(10.0, -72.0), (10.0, -36.0), (60.0, -23.0), (10.0, -36.0), (10.0, -72.0)], -23.0),
        (&[(20.0, -26.0), (20.1, -20.0), (20.0, -26.0)], -23.0),
    ];
    for (k, (pieces, want)) in cases.iter().enumerate() {
        for sr in [48_000.0, 44_100.0] {
            let i = integrated(pieces, sr);
            assert!((i - want).abs() <= 0.1, "case {} at {sr}: {i}", k + 1);
        }
    }
}

/// A meter slot's reading at the end of every 100 ms step.
fn per_step(sr: f32, a: &[f32], b: &[f32], slot: usize) -> Vec<f32> {
    let mut l = lens(sr);
    let step = (sr * 0.1) as usize;
    let mut out = vec![];
    for (ca, cb) in a.chunks(step).zip(b.chunks(step)) {
        feed(&mut l, ca, cb, 480, sr);
        out.push(meters(&l)[slot]);
    }
    out
}

#[test]
fn ebu_3341_case_9_short_term_stays_at_minus_23() {
    // 1 kHz alternating 1.34 s at −20 dBFS and 1.66 s at −30 dBFS: S = −23 after 3 s
    let sr = 48_000.0;
    let mut pieces = vec![];
    for _ in 0..10 {
        pieces.push((1.34, -20.0));
        pieces.push((1.66, -30.0));
    }
    let (a, b) = sine_steps(sr, 1000.0, &pieces);
    let s = per_step(sr, &a, &b, 1);
    for (k, v) in s.iter().enumerate().skip(30) {
        assert!((v + 23.0).abs() <= 0.1, "step {k}: {v}");
    }
}

#[test]
fn ebu_3341_short_term_and_momentary_maxima() {
    let sr = 48_000.0;
    // a 3 s burst at −23 dBFS: the loudest short-term reads −23
    let (a, b) = sine_steps(sr, 1000.0, &[(1.0, -200.0), (3.0, -23.0), (2.0, -200.0)]);
    let mut l = lens(sr);
    feed(&mut l, &a, &b, 256, sr);
    assert!((meters(&l)[11] + 23.0).abs() <= 0.1, "S max {}", meters(&l)[11]);
    // a 0.4 s burst at −23 dBFS: the loudest momentary reads −23
    let (a, b) = sine_steps(sr, 1000.0, &[(2.0, -200.0), (0.4, -23.0), (2.0, -200.0)]);
    let mut l = lens(sr);
    feed(&mut l, &a, &b, 256, sr);
    assert!((meters(&l)[10] + 23.0).abs() <= 0.1, "M max {}", meters(&l)[10]);
}

#[test]
fn ebu_3341_true_peak_cases() {
    // sines whose samples miss the peak, true peak −6 dBTP: within +0.2 / −0.4 dB
    let sr = 48_000.0;
    let amp = db_to_amp(-6.0);
    for (hz, phase) in [(576.0f32, 0.31f32), (1152.0, 1.1), (3456.0, 0.7), (11_520.0, 0.2), (12_000.0, FRAC_PI_4), (17_000.0, 0.5)] {
        let n = (sr * 1.0) as usize;
        let s: Vec<f32> = (0..n).map(|i| amp * (TAU * (hz * i as f32 / sr).fract() + phase).sin()).collect();
        let mut l = lens(sr);
        feed(&mut l, &s, &s, 512, sr);
        let tp = meters(&l)[4];
        assert!(tp > -6.4 && tp < -5.8, "{hz} Hz: {tp} dBTP");
        for c in l.snapshot().chans {
            assert!(c.true_peak > -6.4 && c.true_peak < -5.8, "{hz} Hz per channel: {}", c.true_peak);
        }
    }
    // fs/4 at 45°: every sample 3 dB under the peak
    let s: Vec<f32> = (0..48_000).map(|i| (FRAC_PI_2 * (i % 4) as f32 + FRAC_PI_4).sin()).collect();
    let mut l = lens(sr);
    feed(&mut l, &s, &s, 100, sr);
    let m = meters(&l);
    assert!(m[4] > -0.4 && m[4] < 0.2, "{}", m[4]);
    assert!((m[14] + 3.01).abs() < 0.05, "sample peak {}", m[14]);
}

#[test]
fn ebu_3342_loudness_range_cases_1_to_4() {
    let sr = 48_000.0;
    let cases: [(&[(f32, f32)], f32); 4] = [
        (&[(20.0, -20.0), (20.0, -30.0)], 10.0),
        (&[(20.0, -20.0), (20.0, -15.0)], 5.0),
        (&[(20.0, -40.0), (20.0, -20.0)], 20.0),
        (&[(20.0, -50.0), (20.0, -35.0), (20.0, -20.0), (20.0, -35.0), (20.0, -50.0)], 15.0),
    ];
    for (k, (pieces, want)) in cases.iter().enumerate() {
        let mut l = lens(sr);
        let (a, b) = sine_steps(sr, 1000.0, pieces);
        feed(&mut l, &a, &b, 2048, sr);
        let lra = meters(&l)[3];
        assert!((lra - want).abs() <= 1.0, "case {}: LRA {lra}", k + 1);
    }
}

// ------------------------------------------------------------------ PSR, PLR, targets

#[test]
fn plr_and_psr_of_sines_and_a_limited_square() {
    let sr = 48_000.0;
    let n = (sr * 6.0) as usize;
    // one channel, full scale: integrated −3.01, true peak 0 → PLR 3.01
    let s = sine(997.0, sr, n, 1.0);
    let mut l = lens(sr);
    feed(&mut l, &s, &vec![0.0; n], 512, sr);
    let m = meters(&l);
    assert!((m[13] - 3.01).abs() < 0.1, "PLR {}", m[13]);
    // both channels: PLR 0
    let mut l = lens(sr);
    feed(&mut l, &s, &s, 512, sr);
    assert!(meters(&l)[13].abs() < 0.1, "PLR {}", meters(&l)[13]);
    // a limited square wave: PSR under 3 dB, and Squash says so
    let sq: Vec<f32> = (0..n * 2).map(|i| ((TAU * 110.0 * i as f32 / sr).sin() * 30.0).tanh() * 0.7).collect();
    let mut l = with(sr, &[(idx::TARGET, 4.0)]);
    feed(&mut l, &sq, &sq, 512, sr);
    let m = meters(&l);
    assert!(m[12] < 3.0, "PSR {}", m[12]);
    assert_eq!(l.snapshot().health.items[SQUASH].state, State::Problem);
}

#[test]
fn targets_and_platform_turn_downs() {
    let sr = 48_000.0;
    // about −10 LUFS: Spotify turns it down 4 dB, Apple 6, SoundCloud leaves it
    let (a, b) = stereo_sine(sr, 1000.0, db_to_amp(-10.0), 6.0);
    let mut l = lens(sr);
    feed(&mut l, &a, &b, 512, sr);
    let s = l.snapshot().loud;
    assert!((s.i + 10.0).abs() < 0.1, "{}", s.i);
    assert!((s.platforms[0] + 4.0).abs() < 0.15, "{:?}", s.platforms);
    assert!((s.platforms[1] + 6.0).abs() < 0.15);
    assert_eq!(s.platforms[6], 0.0);
    assert!((s.to_target - 4.0).abs() < 0.15, "{}", s.to_target);
    // inside the club band (−9 to −6): 0 to target
    let (a, b) = stereo_sine(sr, 1000.0, db_to_amp(-7.5), 6.0);
    let mut l = with(sr, &[(idx::TARGET, 1.0)]);
    feed(&mut l, &a, &b, 512, sr);
    assert_eq!(l.snapshot().loud.to_target, 0.0);
    // a quiet song: Spotify turns it up only as far as −1 dBTP allows
    let (a, b) = stereo_sine(sr, 1000.0, db_to_amp(-20.0), 6.0);
    let mut l = lens(sr);
    feed(&mut l, &a, &b, 512, sr);
    let p = l.snapshot().loud.platforms;
    assert!((p[0] - 6.0).abs() < 0.15, "{p:?}");
    assert_eq!(p[2], 0.0);
}

#[test]
fn relative_gate_indicator_and_sections() {
    let sr = 48_000.0;
    let (a, b) = sine_steps(sr, 1000.0, &[(8.0, -14.0), (2.0, -40.0)]);
    let mut l = lens(sr);
    feed(&mut l, &a, &b, 512, sr);
    assert_eq!(meters(&l)[29], 1.0);
    // two drop sections 3 LU apart
    let mut l = with(sr, &[(idx::SONG_SECTION, 1.0), (idx::SONG_DROP, 1.0)]);
    let (a, b) = stereo_sine(sr, 1000.0, db_to_amp(-12.0), 6.0);
    feed(&mut l, &a, &b, 512, sr);
    l.set_plugin_param(idx::SONG_SECTION as u32, 2.0 / params::SECTIONS as f32);
    let (a, b) = stereo_sine(sr, 1000.0, db_to_amp(-15.0), 6.0);
    feed(&mut l, &a, &b, 512, sr);
    let s = l.snapshot().loud;
    assert!((s.sections[1] + 12.0).abs() < 0.2 && (s.sections[2] + 15.0).abs() < 0.2, "{:?}", &s.sections[..3]);
    assert!((s.drop_spread - 3.0).abs() < 0.3, "{}", s.drop_spread);
}

// ------------------------------------------------------------------ stats

#[test]
fn stats_clip_count_dc_and_k_system() {
    let sr = 48_000.0;
    let n = (sr * 2.0) as usize;
    // a sine at −20 dBFS with DC 0.01 and 5 clipped samples on the left
    let mut a: Vec<f32> = sine(1000.0, sr, n, 0.1).iter().map(|x| x + 0.01).collect();
    for k in 0..5 {
        a[10_000 + k * 1000] = 1.0;
    }
    let b = sine(1000.0, sr, n, 0.1);
    let mut l = with(sr, &[(idx::KSYS, 0.0)]);
    feed(&mut l, &a, &b, 256, sr);
    let s = l.snapshot();
    assert_eq!(s.chans[0].clips, 5);
    assert_eq!(s.chans[1].clips, 0);
    assert!((s.chans[0].dc - 0.01).abs() < 1e-4, "{}", s.chans[0].dc);
    assert!(s.chans[1].dc.abs() < 1e-4);
    // AES-17 RMS of a −20 dBFS sine is −20; K-20 reads 0
    assert!((s.chans[1].rms_now + 20.0).abs() < 0.05, "{}", s.chans[1].rms_now);
    assert!(s.chans[1].k_level.abs() < 0.05, "{}", s.chans[1].k_level);
    assert!((s.chans[1].crest - 3.01).abs() < 0.05, "{}", s.chans[1].crest);
    assert!((s.chans[1].peak + 20.0).abs() < 0.01);
    assert_eq!(meters(&l)[15], 5.0);
    assert_ne!(s.health.quiet & health::QUIET_DC, 0);
    // K-14 reads 6 under K-20
    let mut l = with(sr, &[(idx::KSYS, 1.0)]);
    feed(&mut l, &b, &b, 256, sr);
    assert!((l.snapshot().chans[0].k_level + 6.0).abs() < 0.05);
    assert_eq!(l.snapshot().health.quiet & health::QUIET_DC, 0);
    // K-weighted levels read a 30 Hz sine far lower than flat
    let low = sine(30.0, sr, n, 0.1);
    let mut l = with(sr, &[(idx::LEVELS, 1.0)]);
    feed(&mut l, &low, &low, 256, sr);
    assert!(l.snapshot().chans[0].rms_now < -24.0, "{}", l.snapshot().chans[0].rms_now);
}

// ------------------------------------------------------------------ stereo

#[test]
fn low_end_mono_bands() {
    let sr = 48_000.0;
    let n = (sr * 3.0) as usize;
    let s = sine(50.0, sr, n, 0.5);
    // mono 50 Hz: +1
    let mut l = lens(sr);
    feed(&mut l, &s, &s, 256, sr);
    let st = l.snapshot().stereo;
    assert!(st.bands[0].corr > 0.99 && st.low.corr > 0.99);
    // one side inverted: −1, and Phase is raised
    let inv: Vec<f32> = s.iter().map(|x| -x).collect();
    let mut l = lens(sr);
    feed(&mut l, &s, &inv, 256, sr);
    let snap = l.snapshot();
    assert!(snap.stereo.bands[0].corr < -0.99 && snap.stereo.low.corr < -0.99);
    assert_eq!(snap.health.items[PHASE].state, State::Problem);
    // side content at 180 Hz over a mono mix: only the 120–250 Hz band reads it
    let (m0, m1, m2) = (sine(40.0, sr, n, 0.3), sine(85.0, sr, n, 0.3), sine(1000.0, sr, n, 0.5));
    let side = sine(180.0, sr, n, 0.3);
    let a: Vec<f32> = (0..n).map(|i| m0[i] + m1[i] + m2[i] + side[i]).collect();
    let b: Vec<f32> = (0..n).map(|i| m0[i] + m1[i] + m2[i] - side[i]).collect();
    let mut l = lens(sr);
    feed(&mut l, &a, &b, 256, sr);
    let st = l.snapshot().stereo;
    assert!(st.bands[2].side_mid > 10.0 && st.bands[2].corr < -0.5, "{:?}", st.bands[2]);
    // the others see only the crossovers' leakage
    for j in [0usize, 1, 3] {
        assert!(st.bands[j].corr > 0.8 && st.bands[j].side_mid < -10.0, "band {j}: {:?}", st.bands[j]);
    }
}

#[test]
fn iris_time_sets_how_fast_correlation_moves() {
    let sr = 48_000.0;
    let n = (sr * 2.0) as usize;
    let s = noise(1, n, 0.3);
    let inv: Vec<f32> = s.iter().map(|x| -x).collect();
    // mono, then 200 ms out of phase: a 50 ms Iris swings negative, a 3 s one barely moves
    let mut fast = with(sr, &[(idx::IRIS, 50.0)]);
    let mut slow = with(sr, &[(idx::IRIS, 3000.0)]);
    for l in [&mut fast, &mut slow] {
        feed(l, &s, &s, 256, sr);
        let k = (sr * 0.2) as usize;
        feed(l, &s[..k], &inv[..k], 256, sr);
    }
    assert!(meters(&fast)[19] < -0.5, "{}", meters(&fast)[19]);
    assert!(meters(&slow)[19] > 0.5, "{}", meters(&slow)[19]);
}

// ------------------------------------------------------------------ spectrum

#[test]
fn spectrum_reads_a_sine_at_its_level_at_every_rate() {
    for sr in RATES {
        let mut l = with(sr, &[(idx::PRISM, 3.0), (idx::SLOPE, 0.0), (idx::SMOOTH, 0.0), (idx::AVERAGE, 0.0)]);
        let (a, b) = stereo_sine(sr, 1000.0, 0.5, 1.0);
        feed(&mut l, &a, &b, 512, sr);
        let sp = l.snapshot().spec;
        let k = l.spec.grid().band_of(1000.0);
        let peak = sp.main.iter().fold(-300.0f32, |m, &v| m.max(v));
        assert!((peak + 6.02).abs() < 1.0, "{sr}: {peak}");
        let near = sp.main[k - 3..=k + 3].iter().fold(-300.0f32, |m, &v| m.max(v));
        assert_eq!(near, peak, "{sr}: the peak is at 1 kHz");
        let far = l.spec.grid().band_of(5000.0);
        assert!(sp.main[far] < -80.0, "{sr}: {}", sp.main[far]);
    }
}

#[test]
fn bass_fft_tells_a_41_hz_kick_from_a_49_hz_808() {
    let sr = 48_000.0;
    let (a, b) = stereo_sine(sr, 41.2, 0.5, 2.0);
    for (long, want_split) in [(1.0, true), (0.0, false)] {
        let mut l = with(sr, &[(idx::PRISM, 3.0), (idx::BASS_FFT, long), (idx::FFT, 0.0), (idx::SLOPE, 0.0), (idx::SMOOTH, 0.0)]);
        feed(&mut l, &a, &b, 512, sr);
        let sp = l.snapshot().spec;
        let g = l.spec.grid();
        let d = sp.main[g.band_of(41.2)] - sp.main[g.band_of(49.0)];
        assert_eq!(d > 15.0, want_split, "bass FFT {long}: {d} dB");
    }
}

#[test]
fn slope_tilts_and_peak_hold_falls_and_freeze_holds() {
    let sr = 48_000.0;
    let (a, b) = stereo_sine(sr, 4000.0, 0.5, 1.0);
    let read = |slope: f32| {
        let mut l = with(sr, &[(idx::SLOPE, slope), (idx::PRISM, 3.0), (idx::SMOOTH, 0.0)]);
        feed(&mut l, &a, &b, 512, sr);
        l.snapshot().spec.main.iter().fold(-300.0f32, |m, &v| m.max(v))
    };
    // 4 kHz is 2 octaves above the pivot: 6 dB/oct adds 12 dB
    assert!((read(6.0) - read(0.0) - 12.0).abs() < 0.3);
    // hold 0.5 s, fall 20 dB/s: a tone that stops leaves its peak, which falls after the hold
    let mut l = with(sr, &[(idx::HOLD, 0.5), (idx::FALL, 20.0), (idx::AVERAGE, 0.0), (idx::PRISM, 3.0)]);
    feed(&mut l, &a, &b, 512, sr);
    let k = l.spec.grid().band_of(4000.0);
    let top = l.snapshot().spec.peak[k];
    let quiet = vec![0.0; (sr * 1.0) as usize];
    feed(&mut l, &quiet, &quiet, 512, sr);
    let after = l.snapshot().spec.peak[k];
    assert!(top - after > 5.0 && top - after < 12.0, "{top} → {after}");
    // freeze keeps the traces while the sound changes
    let mut l = lens(sr);
    feed(&mut l, &a, &b, 512, sr);
    l.set_plugin_param(idx::FREEZE as u32, 1.0);
    feed(&mut l, &a[..4800], &b[..4800], 512, sr);
    let before = l.snapshot().spec.main;
    feed(&mut l, &quiet, &quiet, 512, sr);
    assert!(l.snapshot().spec.main == before);
}

// ------------------------------------------------------------------ compare

#[test]
fn reference_match_gain_and_difference_curve() {
    let sr = 48_000.0;
    let n = (sr * 8.0) as usize;
    let a = beat_loop(sr, n);
    let b: Vec<f32> = a.iter().zip(noise(2, n, 0.1)).map(|(x, y)| x + y).collect();
    let ka: Vec<f32> = a.iter().map(|x| x * 0.5).collect();
    let kb: Vec<f32> = b.iter().map(|x| x * 0.5).collect();
    let mut l = with(sr, &[(idx::COMPARE, 1.0)]);
    feed_key(&mut l, &a, &b, &ka, &kb, 256, sr);
    let c = l.snapshot().cmp;
    assert!(c.key_present && c.active);
    assert!((c.match_db - 6.02).abs() < 0.1, "{}", c.match_db);
    let d = l.snapshot().spec.diff;
    let g = l.spec.grid();
    for f in [60.0, 500.0, 4000.0] {
        assert!(d[g.band_of(f)].abs() < 0.5, "{f} Hz: {}", d[g.band_of(f)]);
    }
    assert!(meters(&l)[25] > 6.0);
}

/// Kick every half second: a decaying sine at `hz`.
fn kick(sr: f32, n: usize, hz: f32) -> Vec<f32> {
    let p = (sr * 0.5) as usize;
    (0..n)
        .map(|i| {
            let t = (i % p) as f32 / sr;
            (TAU * hz * t).sin() * (-t * 8.0).exp() * 0.8
        })
        .collect()
}

#[test]
fn kick_against_bass_clashes_only_when_they_share_a_band() {
    let sr = 48_000.0;
    let n = (sr * 6.0) as usize;
    let k = kick(sr, n, 50.0);
    for (bass_hz, collide) in [(50.0, true), (200.0, false)] {
        let bass = sine(bass_hz, sr, n, 0.4);
        let mut l = with(sr, &[(idx::COMPARE, 2.0)]);
        feed_key(&mut l, &bass, &bass, &k, &k, 256, sr);
        let s = l.snapshot();
        assert_eq!(s.spec.clash_max > 0.5, collide, "{bass_hz} Hz: {}", s.spec.clash_max);
        if collide {
            assert!((s.spec.clash_hz - 50.0).abs() < 8.0, "{}", s.spec.clash_hz);
            assert_eq!(s.health.items[CLASH].state, State::Problem);
            // in phase at the onsets
            assert!(s.cmp.onsets >= 8, "{}", s.cmp.onsets);
            assert!(s.cmp.onset_phase > 0.5, "{}", s.cmp.onset_phase);
        } else {
            assert_eq!(s.health.items[CLASH].state, State::Ok);
        }
    }
    // the bass upside down against the kick: Phase, from the onsets
    let bass: Vec<f32> = sine(50.0, sr, n, 0.4).iter().map(|x| -x).collect();
    let mut l = with(sr, &[(idx::COMPARE, 2.0)]);
    feed_key(&mut l, &bass, &bass, &k, &k, 256, sr);
    let s = l.snapshot();
    assert!(s.cmp.onset_phase < -0.5, "{}", s.cmp.onset_phase);
    assert_eq!(s.health.items[PHASE].state, State::Problem);
    assert!(s.cmp.overlay_key.iter().any(|v| v.abs() > 0.1));
}

// ------------------------------------------------------------------ Health fixtures

const EDGES: [f32; 7] = [30.0, 60.0, 200.0, 500.0, 2000.0, 5000.0, 16_000.0];

/// A periodic signal (2^17 samples, tiled to `n`) with the tone balance `curve` (power per
/// octave of each tone band against the mid band; pink within a band), built in the frequency
/// domain so its band powers are exact. Random phases give Gaussian-like noise; Schroeder
/// phases give the same spectrum with a crest factor of a few dB (a brick-walled master).
/// Bands below `from_band` are left out. Unit RMS.
fn synth(sr: f32, n: usize, seed: u64, curve: [f32; 6], from_band: usize, schroeder: bool) -> Vec<f32> {
    use realfft::num_complex::Complex;
    const P: usize = 1 << 17;
    let bin = sr / P as f32;
    let mut pw = vec![0.0f64; P / 2 + 1];
    for (k, p) in pw.iter_mut().enumerate().skip(1) {
        let f = k as f32 * bin;
        if let Some(b) = (0..6).find(|&b| f >= EDGES[b] && f < EDGES[b + 1]) {
            if b >= from_band {
                *p = 10f64.powf(curve[b] as f64 / 10.0) / f as f64;
            }
        }
    }
    let total: f64 = pw.iter().sum();
    let mut g = Lcg(seed);
    let (mut s_p, mut t_p) = (0.0f64, 0.0f64);
    let mut spec = vec![Complex::new(0.0f32, 0.0); P / 2 + 1];
    for k in 1..P / 2 {
        let ph = if schroeder {
            let v = -std::f64::consts::TAU * (k as f64 * s_p - t_p);
            s_p += pw[k] / total;
            t_p += k as f64 * pw[k] / total;
            v
        } else {
            g.unit() as f64 * std::f64::consts::TAU
        };
        let m = pw[k].sqrt();
        spec[k] = Complex::new((m * ph.cos()) as f32, (m * ph.sin()) as f32);
    }
    let mut planner = realfft::RealFftPlanner::<f32>::new();
    let inv = planner.plan_fft_inverse(P);
    let mut out = vec![0.0f32; P];
    inv.process(&mut spec, &mut out).unwrap();
    let r = rms(&out);
    (0..n).map(|i| out[i % P] / r).collect()
}

/// The clean mix: mono low end, some width above 200 Hz, on the default style curve.
fn clean(sr: f32, secs: f32, seed: u64) -> (Vec<f32>, Vec<f32>) {
    mix_of(sr, secs, seed, STYLE_DEFAULT, false)
}

fn mix_of(sr: f32, secs: f32, seed: u64, curve: [f32; 6], schroeder: bool) -> (Vec<f32>, Vec<f32>) {
    let n = (sr * secs) as usize;
    let m = synth(sr, n, seed, curve, 0, schroeder);
    let s = synth(sr, n, seed + 1, curve, 2, schroeder);
    ((0..n).map(|i| 0.1 * m[i] + 0.03 * s[i]).collect(), (0..n).map(|i| 0.1 * m[i] - 0.03 * s[i]).collect())
}

fn problems(l: &Lens) -> Vec<&'static str> {
    let h = l.snapshot().health;
    (0..CHECKS).filter(|&k| h.items[k].state == State::Problem).map(|k| health::NAMES[k]).collect()
}

fn fixture(set: &[(usize, f32)], a: &[f32], b: &[f32], sr: f32) -> Lens {
    let mut base = vec![(idx::TARGET, 4.0)];
    base.extend_from_slice(set);
    let mut l = with(sr, &base);
    feed(&mut l, a, b, 512, sr);
    l
}

#[test]
fn a_clean_mix_raises_nothing() {
    let sr = 48_000.0;
    let (a, b) = clean(sr, 20.0, 1);
    let l = fixture(&[], &a, &b, sr);
    let s = l.snapshot();
    assert!(problems(&l).is_empty(), "{:?} {:?} psr {}", problems(&l), s.spec.tone, s.loud.psr);
    assert_eq!(s.health.items[CLASH].state, State::Waiting);
    for k in [PHASE, MONO, LOW_END, LOUDNESS, SQUASH, CLIPPING, TONE_CHECK] {
        assert_eq!(s.health.items[k].state, State::Ok, "{}", health::NAMES[k]);
    }
    // the tone balance it reads is the style it was made to
    for (b, (&t, &w)) in s.spec.tone.iter().zip(STYLE_DEFAULT.iter()).enumerate() {
        assert!((t - w).abs() < 2.0, "band {b}: {t} vs {w}");
    }
}

#[test]
fn out_of_phase_bass_raises_phase_only() {
    let sr = 48_000.0;
    let (mut a, mut b) = clean(sr, 12.0, 2);
    let bass = sine(45.0, sr, a.len(), 0.3);
    for i in 0..a.len() {
        a[i] += bass[i];
        b[i] -= bass[i];
    }
    let l = fixture(&[], &a, &b, sr);
    assert_eq!(problems(&l), ["Phase"]);
}

#[test]
fn a_wide_sub_raises_low_end_only() {
    let sr = 48_000.0;
    let (mut a, mut b) = clean(sr, 12.0, 3);
    let n = a.len();
    for i in 0..n {
        let t = TAU * (50.0 * i as f32 / sr).fract();
        a[i] += 0.3 * t.sin();
        b[i] += 0.3 * (t + 1.0472).sin();
    }
    let l = fixture(&[], &a, &b, sr);
    assert_eq!(problems(&l), ["Low end"]);
}

#[test]
fn kick_and_bass_in_one_band_raise_clash_only() {
    let sr = 48_000.0;
    let (mut a, mut b) = clean(sr, 12.0, 4);
    let n = a.len();
    let bass = sine(50.0, sr, n, 0.2);
    for i in 0..n {
        a[i] += bass[i];
        b[i] += bass[i];
    }
    let k = kick(sr, n, 50.0);
    let mut l = with(sr, &[(idx::TARGET, 4.0), (idx::COMPARE, 2.0)]);
    feed_key(&mut l, &a, &b, &k, &k, 512, sr);
    assert_eq!(problems(&l), ["Clash"]);
}

#[test]
fn a_drop_3_lu_quieter_raises_loudness_only() {
    let sr = 48_000.0;
    let (a, b) = clean(sr, 24.0, 5);
    let half = a.len() / 2;
    let g = db_to_amp(-3.0);
    let mut l = with(sr, &[(idx::TARGET, 4.0), (idx::SONG_SECTION, 1.0), (idx::SONG_DROP, 1.0)]);
    feed(&mut l, &a[..half], &b[..half], 512, sr);
    l.set_plugin_param(idx::SONG_SECTION as u32, 2.0 / params::SECTIONS as f32);
    let qa: Vec<f32> = a[half..].iter().map(|x| x * g).collect();
    let qb: Vec<f32> = b[half..].iter().map(|x| x * g).collect();
    feed(&mut l, &qa, &qb, 512, sr);
    assert_eq!(problems(&l), ["Loudness"], "spread {}", l.snapshot().loud.drop_spread);
    // and a mix away from its target raises it too
    let (a, b) = clean(sr, 14.0, 5);
    let mut l = with(sr, &[(idx::TARGET, 2.0)]);
    feed(&mut l, &a, &b, 512, sr);
    assert!(problems(&l).contains(&"Loudness"));
}

#[test]
fn a_brick_walled_drop_raises_squash_only() {
    // the clean mix's tone balance with Schroeder phases (a crest factor of a few dB), soft
    // clipped, in mono: the sweep of a Schroeder multitone would leave the side alone in a band
    // for a moment, which is a real mono problem and not this fixture's point
    let sr = 48_000.0;
    let n = (sr * 12.0) as usize;
    let mut a: Vec<f32> = synth(sr, n, 6, STYLE_DEFAULT, 0, true).iter().map(|x| 0.1 * x).collect();
    let c = 1.6 * rms(&a);
    for x in a.iter_mut() {
        *x = c * (*x / c).tanh();
    }
    let b = a.clone();
    let l = fixture(&[(idx::SONG_SECTION, 1.0), (idx::SONG_DROP, 1.0)], &a, &b, sr);
    let s = l.snapshot();
    assert_eq!(problems(&l), ["Squash"], "psr {} share {} tone {:?}", s.loud.psr, s.loud.squash_share, s.spec.tone);
}

#[test]
fn a_clipping_insert_raises_clipping_only() {
    let sr = 48_000.0;
    let (mut a, b) = clean(sr, 12.0, 7);
    for k in 0..20 {
        a[(k + 1) * 24_000] = 1.05;
    }
    let l = fixture(&[], &a, &b, sr);
    assert_eq!(problems(&l), ["Clipping"]);
    assert_eq!(l.snapshot().health.items[CLIPPING].at, 20);
}

#[test]
fn a_mix_6_db_heavy_at_300_hz_raises_tone_only() {
    let sr = 48_000.0;
    let mut curve = STYLE_DEFAULT;
    curve[2] += 6.0;
    let (a, b) = mix_of(sr, 12.0, 8, curve, false);
    let l = fixture(&[], &a, &b, sr);
    assert_eq!(problems(&l), ["Tone"]);
    assert_eq!(l.snapshot().health.items[TONE_CHECK].at, 2);
}

#[test]
fn warnings_do_not_flicker_across_the_phase_time() {
    let sr = 48_000.0;
    let (mut a, mut b) = clean(sr, 30.0, 9);
    let bass = sine(45.0, sr, a.len(), 0.3);
    // 2.5 s out of phase, 1 s in phase, for 21 s; then clean for the rest
    for i in 0..a.len() {
        let t = i as f32 / sr;
        let inv = t < 21.0 && (t % 3.5) < 2.5;
        a[i] += bass[i];
        b[i] += if inv { -bass[i] } else { bass[i] };
    }
    let mut l = fixture(&[], &[], &[], sr);
    let step = (sr * 0.1) as usize;
    let mut states = vec![];
    for (ca, cb) in a.chunks(step).zip(b.chunks(step)) {
        feed(&mut l, ca, cb, 480, sr);
        states.push(l.snapshot().health.items[PHASE].state == State::Problem);
    }
    let rises = states.windows(2).filter(|w| !w[0] && w[1]).count();
    let falls = states.windows(2).filter(|w| w[0] && !w[1]).count();
    assert_eq!((rises, falls), (1, 1), "{states:?}");
    assert!(!states.last().unwrap());
}

#[test]
fn health_sensitivity_moves_the_thresholds() {
    // a band 2.5 s out of phase: Strict (1.34 s) and Normal (2 s) raise Phase, Gentle (3 s) not
    let sr = 48_000.0;
    let (mut a, mut b) = clean(sr, 2.6, 10);
    let bass = sine(45.0, sr, a.len(), 0.3);
    for i in 0..a.len() {
        a[i] += bass[i];
        b[i] -= bass[i];
    }
    for (h, want) in [(0.0, false), (1.0, true), (2.0, true)] {
        let l = fixture(&[(idx::HEALTH, h)], &a, &b, sr);
        assert_eq!(l.snapshot().health.items[PHASE].state == State::Problem, want, "health {h}");
    }
}

#[test]
fn live_visualizer_copies_real_stereo_and_incremental_fft_history() {
    let sr = 48_000.0;
    let mut l = with(sr, &[(idx::PRISM, 3.0), (idx::SLOPE, 0.0), (idx::SMOOTH, 0.0), (idx::AVERAGE, 0.0)]);
    let a = sine(1000.0, sr, 8192, 0.5);
    let b = sine(1000.0, sr, 8192, 0.3);
    let (ol, or) = feed(&mut l, &a, &b, 257, sr);
    assert!(bits_eq(&ol, &a) && bits_eq(&or, &b));
    let mut visual = LensVisualProbe::new(None, None);
    l.fill_visual(&mut visual);
    assert!(visual.reset && visual.columns > 0 && visual.columns <= SG_COLS);
    assert_eq!(visual.sample_rate, sr);
    assert_eq!(visual.scope_count, stereo::XY);
    for i in 0..stereo::XY {
        assert_eq!(visual.scope[2 * i], a[a.len() - stereo::XY + i]);
        assert_eq!(visual.scope[2 * i + 1], b[b.len() - stereo::XY + i]);
    }
    assert!(visual.column_seconds > 0.0);
    assert!(visual.low_hz <= 21.0 && visual.high_hz >= 19_000.0);
    let latest = &visual.history[(visual.columns - 1) * BINS..visual.columns * BINS];
    let peak = latest.iter().copied().max().unwrap();
    let bin = latest.iter().position(|&x| x == peak).unwrap();
    let hz = l.spec.grid().centre(bin);
    assert!(peak > 100 && (800.0..1200.0).contains(&hz), "peak {peak} at {hz} Hz");
    let mut delta = LensVisualProbe::new(visual.epoch, Some(visual.written));
    l.fill_visual(&mut delta);
    assert!(!delta.reset && delta.columns == 0);
    feed(&mut l, &a[..2048], &b[..2048], 256, sr);
    let mut delta = LensVisualProbe::new(visual.epoch, Some(visual.written));
    l.fill_visual(&mut delta);
    assert!(!delta.reset && delta.columns > 0);
    assert_eq!(delta.written - visual.written, delta.columns as u64);
    l.reset();
    let mut reset = LensVisualProbe::new(delta.epoch, Some(delta.written));
    l.fill_visual(&mut reset);
    assert!(reset.reset && reset.epoch != delta.epoch);
    assert_eq!((reset.columns, reset.scope_count), (0, 0));
}

#[test]
fn live_visualizer_freeze_and_bounded_cursor_recovery() {
    let sr = 48_000.0;
    let mut spec = LensSpectrum::new(sr);
    let set = SpecSet { fft: 2048, long: false, smooth_oct: 0.0, slope: 0.0, avg_s: 0.0, ..SpecSet::default() };
    spec.configure(set);
    for i in 0..4096 {
        let sample = (TAU * 500.0 * i as f32 / sr).sin() * 0.25;
        spec.feed([sample, sample, sample, 0.0, 0.0]);
    }
    let mut storage = [0; 2 * BINS];
    let (epoch, cursor, reset, count, seconds, ..) = spec.copy_visual(None, None, &mut storage);
    assert!(reset && count == 2);
    assert!((seconds - 512.0 / sr).abs() < 1e-7);
    spec.configure(SpecSet { freeze: true, ..set });
    for _ in 0..2048 {
        spec.feed([0.0; 5]);
    }
    let (same, at, reset, count, ..) = spec.copy_visual(Some(epoch), Some(cursor), &mut storage);
    assert_eq!((same, at, reset, count), (epoch, cursor, false, 0));
    spec.configure(set);
    for _ in 0..4096 {
        spec.feed([0.0; 5]);
    }
    let (same, at, reset, count, ..) = spec.copy_visual(Some(epoch), Some(cursor), &mut storage);
    assert_eq!(same, epoch);
    assert!(reset && count == 2 && at > cursor + 2);
}
