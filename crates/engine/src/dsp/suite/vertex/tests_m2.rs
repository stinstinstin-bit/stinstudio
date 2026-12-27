//! Vertex M2's tests: the M1 presets keep their sound bit for bit, then the M2 checks (the
//! Acid voice and module, the 128-slot matrix, Buses A/B, the note modules, the new filter
//! families and oscillator modes).

use super::params::{self as pr, dst, src, COUNT};
use super::*;
use crate::dsp::suite::kit::preset_values;
use crate::dsp::suite::testkit::*;
use crate::processor::{InstEvent, InstMsg, Instrument};

pub(super) fn preset(name: &str) -> Vec<f32> {
    let p = super::presets::find(name).unwrap_or_else(|| panic!("no preset {name}"));
    let mut v = vec![0f32; COUNT];
    preset_values(pr::params(), &p.preset, &mut v).unwrap();
    v
}

fn make(v: &[f32], sr: f32) -> Vertex {
    let mut x = Vertex::new();
    x.set_values(v);
    x.prepare(sr, 2048);
    x
}

fn fnv(h: &mut u64, x: &[f32]) {
    for s in x {
        for b in s.to_bits().to_le_bytes() {
            *h ^= b as u64;
            *h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
}

/// A bit-exact fingerprint of a preset: a chord (or a mono line), a bend and the wheel.
pub(super) fn fingerprint(v: &[f32]) -> u64 {
    let sr = 48_000.0;
    let s = |t: f32| (t * sr) as usize;
    let mono = v[pr::GLOBAL + pr::g::VOICING] >= 0.5;
    let mut e = vec![];
    let keys: &[u8] = if mono { &[43, 46, 48] } else { &[55, 60, 63] };
    for (i, &k) in keys.iter().enumerate() {
        let at = if mono { s(0.12 * i as f32) } else { 0 };
        e.push((at, note_on(k, 0.8, i as i32 + 1)));
        e.push((at + s(0.3), note_off(k, i as i32 + 1)));
    }
    e.push((s(0.1), InstMsg::Bend(0.7)));
    e.push((s(0.2), InstMsg::Control { cc: 1, value: 0.6 }));
    e.sort_by_key(|x| x.0);
    let (l, r) = render_inst(&mut make(v, sr), &e, s(0.6), 128, sr);
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    fnv(&mut h, &l);
    fnv(&mut h, &r);
    h
}

/// The M1 presets' fingerprints, taken on M1's code before any M2 change.
const M1_SOUND: &[(&str, u64)] = &[
    ("Init Rings", 0x450415efbc7c1336),
    ("Lantern Saw", 0x42246d099c7f1c96),
    ("Velvet Fifths", 0x87614985cbc2e6ff),
    ("Rubber Stab", 0x0974f994f00ba839),
    ("Basement Bounce", 0xad6eef88dcfb3735),
    ("Smoke Rollers", 0x7d3ed311fc3ab2e1),
    ("Bounce Arp", 0x9a4ea6bbd74ee889),
    ("Two-Step Wobble", 0x31896ccea6e812a6),
    ("Organ Pressure", 0x40579bceb570ec10),
    ("Reese Rattle", 0x386ef18e1a117a74),
    ("Wob Talker", 0x17d62a1900170507),
    ("Throat Growl", 0x91015c7ec59ebcde),
    ("Shard Screech", 0x425ba6bf3a961829),
    ("Fold Stab", 0x7c90d61c3bfebfb3),
    ("Gate Supersaw", 0x3eec3816a3d2ae7b),
    ("Uplift Pluck", 0x7b8f0c78bf3d1e65),
    ("Reese Roller", 0xa61be7cd0060939a),
    ("Edge Reese", 0xb5f7e2fea5eed145),
    ("Hard Stab", 0x581d3671b51f7067),
    ("Squeak Lead", 0x1fbc273e26bf5638),
    ("Phone Choir", 0x75098930ad2e89ee),
    ("Sine Sub", 0x767a117a148b8815),
];

// The fingerprints were taken on Linux: another system's maths library rounds the last bits of a
// sine or a power differently, so the exact comparison means something there only.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "bit-exact fingerprints of the Linux maths library")]
fn m1_presets_keep_their_sound_bit_for_bit() {
    let mut bad = vec![];
    for &(name, want) in M1_SOUND {
        let got = fingerprint(&preset(name));
        if got != want {
            bad.push((name, format!("0x{got:016x}")));
        }
    }
    assert!(bad.is_empty(), "changed: {bad:?}");
}

// ------------------------------------------------------------------ the Acid voice and module

fn idx(id: &str) -> usize {
    pr::index_of(id).unwrap_or_else(|| panic!("no row {id}"))
}

/// A plain Acid voice patch: one saw into the Acid filter, the Acid voice on, no note module.
fn acid_patch() -> Vec<f32> {
    let mut v = preset("Acid Start");
    v[idx("note_mode")] = 0.0;
    v
}

/// Runs `x` sample-block by 32-sample block over `n` samples, with `events` (sample, msg), and
/// calls `probe` after every block with the time and the instrument.
fn run_probe(x: &mut Vertex, events: &[(usize, InstMsg)], n: usize, mut probe: impl FnMut(usize, &Vertex, &[f32])) {
    let sr = x.sr;
    let mut l = [0f32; 32];
    let mut r = [0f32; 32];
    let mut t = 0;
    while t < n {
        let ev: Vec<InstEvent> =
            events.iter().filter(|e| e.0 >= t && e.0 < t + 32).map(|e| InstEvent { offset: (e.0 - t) as u32, msg: e.1 }).collect();
        x.process(&ev, &mut l, &mut r, &ctx(sr, 0.0));
        t += 32;
        probe(t, x, &l);
    }
}

#[test]
fn a_slid_note_keeps_the_gate_and_does_not_retrigger() {
    let sr = 48_000.0;
    let mut x = make(&acid_patch(), sr);
    let s = |t: f32| (t * sr) as usize;
    // A from 0 to 0.25 s; B starts at 0.2 s while A is held: a slide
    let ev = [(0, note_on(48, 0.6, 1)), (s(0.2), note_on(55, 0.6, 2)), (s(0.25), note_off(48, 1)), (s(0.5), note_off(55, 2))];
    let mut envs = vec![];
    run_probe(&mut x, &ev, s(0.45), |t, x, _| {
        assert!(x.active_voices() <= 1, "two voices at {t}");
        if let Some(v) = x.lead_voice() {
            envs.push((t, v.acid_levels(), v.held));
        }
    });
    let around = |t: usize| envs.iter().find(|e| e.0 >= t).unwrap();
    let before = around(s(0.199)).1;
    let after = around(s(0.21)).1;
    // the filter envelope kept decaying (no restart), the gate stayed fully up
    assert!(after.0 < before.0, "filter env restarted: {} -> {}", before.0, after.0);
    assert!(after.1 > 0.999 && before.1 > 0.999, "gate dropped: {:?} {:?}", before, after);
    assert!(envs.iter().filter(|e| e.0 > s(0.21) && e.0 < s(0.45)).all(|e| e.2), "gate released during the slide");
    // a note after a gap retriggers
    let mut x = make(&acid_patch(), sr);
    let ev = [(0, note_on(48, 0.6, 1)), (s(0.1), note_off(48, 1)), (s(0.2), note_on(55, 0.6, 2))];
    let mut last = 0.0;
    let mut restarted = false;
    run_probe(&mut x, &ev, s(0.25), |t, x, _| {
        if let Some(v) = x.lead_voice() {
            let e = v.acid_levels().0;
            if t > s(0.2) && e > last + 0.2 {
                restarted = true;
            }
            last = e;
        }
    });
    assert!(restarted, "a separate note did not retrigger the filter envelope");
}

#[test]
fn the_slide_reaches_its_note_in_the_set_time() {
    let sr = 48_000.0;
    for slide_ms in [30.0f32, 60.0, 120.0, 250.0] {
        let mut v = acid_patch();
        v[idx("acid_slide")] = slide_ms;
        let mut x = make(&v, sr);
        let at = 4800;
        let ev = [(0, note_on(48, 0.6, 1)), (at, note_on(60, 0.6, 2))];
        let mut reached = None;
        run_probe(&mut x, &ev, at + (0.5 * sr) as usize, |t, x, _| {
            let p = x.lead_voice().unwrap().pitch();
            if t > at && reached.is_none() && (60.0 - p) <= 0.12 {
                reached = Some(t - at);
            }
        });
        let got = reached.unwrap() as f32 / sr * 1000.0;
        assert!((got - slide_ms).abs() <= 0.05 * slide_ms + 0.7, "slide {slide_ms} ms reached in {got} ms");
    }
}

#[test]
fn accents_bark_louder_and_shorter_and_follow_the_velocity_convention() {
    let sr = 48_000.0;
    let s = |t: f32| (t * sr) as usize;
    let measure = |vel: f32| {
        let mut x = make(&acid_patch(), sr);
        let ev = [(0, note_on(48, vel, 1)), (s(0.3), note_off(48, 1))];
        let mut pk = 0f32;
        let mut half = None;
        run_probe(&mut x, &ev, s(0.3), |t, x, l| {
            pk = pk.max(peak(l));
            if let Some(v) = x.lead_voice() {
                if half.is_none() && v.acid_levels().0 < 0.25 {
                    half = Some(t);
                }
            }
        });
        (pk, half.unwrap_or(usize::MAX), x.lead_voice().map_or(0.0, |v| v.acc))
    };
    let (plain_pk, plain_t, plain_acc) = measure(0.84);
    let (acc_pk, acc_t, acc_acc) = measure(0.85);
    assert_eq!(plain_acc, 0.0, "velocity 0.84 must not accent");
    assert_eq!(acc_acc, 1.0, "velocity 0.85 must accent (Keystone's convention)");
    assert!(acc_pk > plain_pk * 1.3, "accent not louder: {acc_pk} vs {plain_pk}");
    assert!(acc_t < plain_t, "accent decay not shorter: {acc_t} vs {plain_t}");
}

#[test]
fn accent_runs_climb_and_the_sweep_drains_between_them() {
    let sr = 48_000.0;
    let mut x = make(&acid_patch(), sr);
    let step = (60.0 / 128.0 / 4.0 * sr) as usize;
    let mut ev = vec![];
    for i in 0..4 {
        ev.push((i * step, note_on(48, 1.0, i as i32 + 1)));
        ev.push((i * step + step / 2, note_off(48, i as i32 + 1)));
    }
    let mut peaks = [0f32; 4];
    let mut sweep_end = 0.0;
    run_probe(&mut x, &ev, 4 * step, |t, x, _| {
        let i = ((t - 1) / step).min(3);
        if let Some(v) = x.lead_voice() {
            peaks[i] = peaks[i].max(v.acid_oct);
        }
        sweep_end = x.accent_sweep();
    });
    for i in 1..4 {
        assert!(peaks[i] > peaks[i - 1] + 0.05, "accent {i} did not climb: {peaks:?}");
    }
    // a second of rest drains it
    run_probe(&mut x, &[], (1.0 * sr) as usize, |_, _, _| {});
    assert!(x.accent_sweep() < 0.5 * sweep_end, "sweep did not drain: {} from {sweep_end}", x.accent_sweep());
}

#[test]
fn squelch_rings_out_to_silence() {
    let sr = 48_000.0;
    let mut v = acid_patch();
    v[idx("resonance")] = 100.0;
    v[idx("space")] = 0.0;
    let mut x = make(&v, sr);
    let ev = [(0, note_on(48, 1.0, 1)), (2400, note_off(48, 1))];
    let (l, _) = render_inst(&mut x, &ev, (1.5 * sr) as usize, 128, sr);
    let tail = peak(&l[(1.0 * sr) as usize..]);
    assert!(tail < 1e-4, "squelch keeps ringing: {tail}");
}

#[test]
fn the_acid_module_plays_its_slides_and_accents() {
    let sr = 48_000.0;
    let v = preset("Acid Start");
    let mut x = make(&v, sr);
    let step = 60.0 / 128.0 / 4.0 * sr;
    // step 5 slides into step 6: one voice, no envelope restart across that boundary
    let b = (5.0 * step) as usize;
    let mut at_b = None;
    let mut after = None;
    let mut accents = 0;
    let mut last_acc = 0.0;
    run_probe(&mut x, &[(0, note_on(36, 0.8, 1))], (15.5 * step) as usize, |t, x, _| {
        assert!(x.active_voices() <= 1);
        if let Some(v) = x.lead_voice() {
            if t <= b {
                at_b = Some(v.acid_levels().0);
            } else if after.is_none() {
                after = Some(v.acid_levels().0);
            }
            if v.acc > last_acc {
                accents += 1;
            }
            last_acc = v.acc;
        }
    });
    assert!(after.unwrap() <= at_b.unwrap(), "the slid step restarted the envelope");
    assert_eq!(accents, 3, "Acid Start has accents on 3 steps");
}

// ------------------------------------------------------------------ matrix, buses, split

fn base() -> Vec<f32> {
    let mut v = vec![0f32; COUNT];
    kit::defaults_into(pr::params(), &mut v);
    v[idx("space")] = 0.0;
    v[idx("bus_on")] = 0.0;
    v
}

#[test]
fn the_matrix_has_128_slots_and_the_last_one_routes() {
    let sr = 48_000.0;
    let mut v = base();
    let ev = [(0, note_on(60, 0.8, 1))];
    let (l0, _) = render_inst(&mut make(&v, sr), &ev, 9600, 128, sr);
    v[idx("m128_src")] = src::MACRO1 as f32 + 8.0; // Macro 9
    v[idx("m128_dst")] = dst::AMP as f32;
    v[idx("m128_amt")] = -100.0;
    v[idx("macro9")] = 100.0;
    let (l1, _) = render_inst(&mut make(&v, sr), &ev, 9600, 128, sr);
    assert!(rms(&l0[4800..]) > 0.01);
    assert!(rms(&l1[4800..]) < 1e-4 * rms(&l0[4800..]).max(1e-9) + 1e-6, "route 128 did nothing");
}

#[test]
fn buses_add_their_return_and_split_bands() {
    let sr = 48_000.0;
    let mut v = base();
    v[idx("cutoff")] = 100.0;
    let ev = [(0, note_on(48, 0.8, 1))];
    let n = 24_000;
    let (dry, _) = render_inst(&mut make(&v, sr), &ev, n, 128, sr);
    // a full-band Gain bus at 0 dB doubles the signal
    v[idx("busa_send")] = 100.0;
    v[idx("busa_s1_type")] = 14.0;
    v[idx("busa_s1_a")] = 100.0 * 24.0 / 36.0;
    let (wet, _) = render_inst(&mut make(&v, sr), &ev, n, 128, sr);
    let ratio = rms(&wet[12_000..]) / rms(&dry[12_000..]);
    assert!((ratio - 2.0).abs() < 0.02, "Gain bus at 0 dB: ratio {ratio}");
    // a High band bus returns no lows: the difference is a high-passed copy
    v[idx("busa_split")] = 2.0;
    v[idx("busa_split_hz")] = 2000.0;
    let (hi, _) = render_inst(&mut make(&v, sr), &ev, n, 128, sr);
    let diff: Vec<f32> = hi.iter().zip(&dry).map(|(a, b)| a - b).collect();
    let low_of = |x: &[f32]| {
        let mut s = 0f32;
        let a = 1.0 - (-std::f32::consts::TAU * 200.0 / sr).exp();
        x.iter()
            .map(|&y| {
                s += (y - s) * a;
                s
            })
            .collect::<Vec<f32>>()
    };
    let dl = rms(&low_of(&diff)[12_000..]);
    let xl = rms(&low_of(&dry)[12_000..]);
    assert!(dl < 0.05 * xl, "high band bus leaked lows: {dl} vs {xl}");
    // every module renders finite and bounded, and a module change mid-note does not click
    for m in 1..15 {
        v[idx("busa_split")] = 0.0;
        v[idx("busa_s1_type")] = m as f32;
        let (l, r) = render_inst(&mut make(&v, sr), &ev, 9600, 128, sr);
        assert!(all_finite(&l) && all_finite(&r) && peak(&l).max(peak(&r)) < 4.0, "module {m}");
    }
}

#[test]
fn the_voice_split_keeps_the_lows_mono_and_clean() {
    let sr = 48_000.0;
    // a wide unison sine an octave under the split: everything there must come out mono
    let mut v = base();
    v[idx("osca_mode")] = 1.0;
    v[idx("osca_wave")] = 4.0;
    v[idx("osca_unison")] = 4.0;
    v[idx("osca_detune")] = 10.0;
    v[idx("osca_width")] = 100.0;
    v[idx("osca_pan")] = 60.0;
    v[idx("cutoff")] = 100.0;
    v[idx("voice_split")] = 1.0;
    v[idx("voice_split_hz")] = 110.0;
    let ev = [(0, note_on(24, 0.8, 1))];
    let n = 48_000;
    let (l, r) = render_inst(&mut make(&v, sr), &ev, n, 128, sr);
    let lp = |x: &[f32]| {
        let (mut a, mut b) = (0f32, 0f32);
        let g = 1.0 - (-std::f32::consts::TAU * 40.0 / sr).exp();
        x.iter()
            .map(|&y| {
                a += (y - a) * g;
                b += (a - b) * g;
                b
            })
            .collect::<Vec<f32>>()
    };
    let side: Vec<f32> = l.iter().zip(&r).map(|(a, b)| a - b).collect();
    let mid: Vec<f32> = l.iter().zip(&r).map(|(a, b)| a + b).collect();
    let s = rms(&lp(&side)[24_000..]);
    let m = rms(&lp(&mid)[24_000..]);
    // without the split the same patch is wide down there
    let mut w = v.clone();
    w[idx("voice_split")] = 0.0;
    let (wl, wr) = render_inst(&mut make(&w, sr), &ev, n, 128, sr);
    let ws: Vec<f32> = wl.iter().zip(&wr).map(|(a, b)| a - b).collect();
    let wm: Vec<f32> = wl.iter().zip(&wr).map(|(a, b)| a + b).collect();
    let wide = db(rms(&lp(&ws)[24_000..]) / rms(&lp(&wm)[24_000..]));
    println!("voice split: side under the split at {:.1} dB of the mid (without: {wide:.1} dB)", db(s / m));
    assert!(db(s / m) < -36.0 && wide > -20.0, "lows not mono: {:.1} dB (without {wide:.1})", db(s / m));
    // toggling it mid-note does not click
    let mut a = v.clone();
    a[idx("voice_split")] = 0.0;
    let sw = render_switch(&a, idx("voice_split"), 1.0, 24_000, n);
    let ua = render_switch(&a, idx("voice_split"), 0.0, usize::MAX, n);
    let ub = render_switch(&v, idx("voice_split"), 1.0, usize::MAX, n);
    let lo = 24_000 - 64;
    let hi = 24_000 + 4096;
    let reference = click_score(&ua[lo..hi]).max(click_score(&ub[lo..hi]));
    assert!(click_score(&sw[lo..hi]) <= 1.5 * reference + 2e-3);
}

/// A held low note, row `row` set to `b` at sample `at` (left channel).
fn render_switch(v: &[f32], row: usize, b: f32, at: usize, n: usize) -> Vec<f32> {
    let sr = 48_000.0;
    let mut x = make(v, sr);
    let mut out = vec![0f32; n];
    let mut rr = vec![0f32; n];
    let mut pos = 0;
    while pos < n {
        let end = (pos + 128).min(n);
        if at >= pos && at < end {
            x.set_plugin_param(row as u32, crate::dsp::suite::kit::to_normalized(&pr::params()[row], b));
        }
        let ev: Vec<InstEvent> = if pos == 0 { vec![InstEvent { offset: 0, msg: note_on(36, 0.8, 1) }] } else { vec![] };
        x.process(&ev, &mut out[pos..end], &mut rr[pos..end], &ctx(sr, 0.0));
        pos = end;
    }
    out
}

// ------------------------------------------------------------------ note modules, lanes, gestures

#[test]
fn steps_lanes_step_on_the_grid_with_their_own_lengths() {
    let sr = 48_000.0;
    let mut v = base();
    for k in 0..16 {
        v[idx(&format!("lane1_v{}", k + 1))] = if k % 2 == 0 { 100.0 } else { -100.0 };
        v[idx(&format!("lane2_v{}", k + 1))] = (k as f32) * 10.0;
    }
    v[idx("lane2_length")] = 3.0;
    let mut x = make(&v, sr);
    let step = 60.0 / 128.0 / 4.0 * sr; // 1/16 at the test tempo
    let mut seen = vec![];
    run_probe(&mut x, &[(0, note_on(60, 0.8, 1))], (8.0 * step) as usize, |t, x, _| {
        seen.push((t, x.fd.glob[src::STEPS1], x.fd.glob[src::STEPS1 + 1]));
    });
    for &(t, a, b) in &seen {
        let k = ((t - 32) as f32 / step).floor() as usize; // the tick that ran in this block
        if ((t - 32) as f32 - k as f32 * step) < 33.0 {
            continue; // a boundary inside the block
        }
        assert_eq!(a, if k % 2 == 0 { 1.0 } else { -1.0 }, "lane 1 at step {k}");
        assert!((b - (k % 3) as f32 * 0.1).abs() < 1e-6, "lane 2 at step {k}: {b}");
    }
}

#[test]
fn the_steps_module_replays_the_held_keys_on_the_grid() {
    let sr = 48_000.0;
    let mut v = preset("Step Chords");
    v[idx("space")] = 0.0;
    let mut x = make(&v, sr);
    let step = 60.0 / 128.0 / 4.0 * sr;
    let mut onsets = 0;
    let mut last = 0;
    run_probe(&mut x, &[(0, note_on(60, 0.8, 1)), (0, note_on(64, 0.8, 2))], (15.5 * step) as usize, |_, x, _| {
        let n = x.active_voices();
        if n > last {
            onsets += 1;
        }
        last = n;
    });
    // 10 of the 16 steps are on (the voices of steps that follow a rest show as a rise)
    assert!(onsets >= 3, "steps did not play: {onsets}");
    let on = (0..16).filter(|&i| v[idx(&format!("steps_s{}_on", i + 1))] >= 0.5).count();
    assert_eq!(on, 10);
}

#[test]
fn chord_memory_and_strum_play_the_chord() {
    let sr = 48_000.0;
    let mut v = preset("One Finger Chords");
    let mut x = make(&v, sr);
    run_probe(&mut x, &[(0, note_on(57, 0.8, 1))], 4800, |_, _, _| {});
    assert_eq!(x.active_voices(), 4, "a minor 7 is four notes");
    // Strum: the notes arrive one after another across the strum time
    v[idx("note_mode")] = 5.0;
    v[idx("strum_time")] = 60.0;
    v[idx("strum_humanize")] = 0.0;
    let mut x = make(&v, sr);
    let mut counts = vec![];
    run_probe(&mut x, &[(0, note_on(57, 0.8, 1))], 4800, |t, x, _| counts.push((t, x.active_voices())));
    let first_full = counts.iter().find(|c| c.1 == 4).unwrap().0;
    assert!(counts[0].1 == 1 && (first_full as f32 - 0.06 * sr).abs() < 64.0, "strum timing: {counts:?}");
}

#[test]
fn gesture_keys_pick_a_shape_and_do_not_sound() {
    let sr = 48_000.0;
    let v = preset("Gesture Riddim");
    let mut x = make(&v, sr);
    // key 25 (gesture 2, a falling saw) picks without playing
    run_probe(&mut x, &[(0, note_on(25, 0.8, 1)), (100, note_off(25, 1))], 2400, |_, x, _| assert_eq!(x.active_voices(), 0));
    assert_eq!(x.gesture, 1);
    let mut vals = vec![];
    run_probe(&mut x, &[(0, note_on(43, 0.8, 2))], (60.0 / 128.0 * 4.0 * sr) as usize, |_, x, _| vals.push(x.fd.glob[src::GESTURE]));
    // a falling saw: early values high, late values low
    let q = vals.len() / 4;
    let early: f32 = vals[q / 2..q].iter().sum::<f32>() / (q / 2) as f32;
    let late: f32 = vals[3 * q..vals.len() - 2].iter().sum::<f32>() / (vals.len() - 2 - 3 * q) as f32;
    assert!(early > 0.3 && late < -0.3, "gesture shape: early {early}, late {late}");
}

// ------------------------------------------------------------------ the M2 oscillator modes

/// The frequency of `s` from its interpolated upward zero crossings.
fn freq_of(s: &[f32], sr: f32) -> f64 {
    let mut c = vec![];
    for i in 1..s.len() {
        if s[i - 1] < 0.0 && s[i] >= 0.0 {
            c.push((i - 1) as f64 + (-s[i - 1] / (s[i] - s[i - 1])) as f64);
        }
    }
    (c.len() - 1) as f64 * sr as f64 / (c[c.len() - 1] - c[0])
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}

#[test]
fn m2_modes_play_in_tune() {
    let sr = 48_000.0;
    let hz = crate::synth::mtof(57.0) as f64;
    for (name, m, extra) in [
        ("additive saw", 8.0, vec![("osca_pos", 0.0)]),
        ("spectral scan 0", 6.0, vec![("osca_pos", 0.0), ("osca_table", 0.0)]),
        ("spectral scan 1", 6.0, vec![("osca_pos", 100.0), ("osca_table", 0.0)]),
        ("sample pluck", 3.0, vec![("osca_source", 4.0), ("osca_loop", 0.0)]),
        ("shape bell", 9.0, vec![("osca_shape_model", 4.0), ("osca_pos", 0.0)]),
    ] {
        let mut v = base();
        v[idx("osca_mode")] = m;
        v[idx("osca_unison")] = 1.0;
        v[idx("cutoff")] = 100.0;
        for (id, x) in extra {
            v[idx(id)] = x;
        }
        // a low pass well under the 2nd harmonic leaves the fundamental to count
        v[idx("f1_family")] = 0.0;
        v[idx("f1_slope")] = 4.0;
        v[idx("f1_cutoff")] = 300.0;
        v[idx("m3_amt")] = 0.0;
        let (l, _) = render_inst(&mut make(&v, sr), &[(0, note_on(57, 0.8, 1))], 24_000, 128, sr);
        let f = freq_of(&l[6000..18_000], sr);
        assert!(cents(f, hz).abs() < 5.0, "{name}: {f} Hz vs {hz} ({} cents)", cents(f, hz));
    }
}

#[test]
fn switching_into_and_between_m2_modes_does_not_click() {
    let mut b = base();
    b[idx("amp_attack")] = 5.0;
    b[idx("cutoff")] = 75.0;
    b[idx("osca_unison")] = 1.0;
    let cases: &[(&str, f32, f32)] = &[
        ("osca_mode", 0.0, 8.0),
        ("osca_mode", 8.0, 9.0),
        ("osca_mode", 9.0, 5.0),
        ("osca_mode", 6.0, 1.0),
        ("osca_shape_model", 0.0, 2.0),
        ("acid_voice", 0.0, 1.0),
        ("f1_family", 0.0, 2.0),
        ("f1_family", 2.0, 4.0),
        ("note_mode", 0.0, 4.0),
    ];
    let n = 48_000;
    let at = 24_000;
    let (lo, hi) = (at - 64, at + 4096);
    for &(id, a, bb) in cases {
        let row = idx(id);
        let mut va = b.clone();
        va[row] = a;
        let mut vb = b.clone();
        vb[row] = bb;
        let sw = render_switch(&va, row, bb, at, n);
        let ua = render_switch(&va, row, a, usize::MAX, n);
        let ub = render_switch(&vb, row, bb, usize::MAX, n);
        assert!(all_finite(&sw), "{id}");
        let reference = click_score(&ua[lo..hi]).max(click_score(&ub[lo..hi]));
        // a note module switch restrikes the held key: a note onset is fair there
        let onset = if id == "note_mode" { click_score(&ub[..4096]) } else { 0.0 };
        let got = click_score(&sw[lo..hi]);
        assert!(got <= 1.5 * reference.max(onset) + 2e-3, "{id} {a}->{bb}: {got} vs {reference}");
    }
}

#[test]
fn m2_presets_are_block_size_independent() {
    let sr = 48_000.0;
    for name in ["Grain Halo", "Acid Start", "Felt Keys", "Harmonic Stab", "Clean Low Grit", "Dub Chord", "Bounce Steps"] {
        let mut v = preset(name);
        v[idx("bus_on")] = 0.0;
        let ev = [(0, note_on(48, 0.8, 1)), (20_000, note_off(48, 1))];
        let (rl, rr) = render_inst(&mut make(&v, sr), &ev, 30_000, 128, sr);
        for bs in BLOCKS {
            let (l, r) = render_inst(&mut make(&v, sr), &ev, 30_000, bs, sr);
            let d = max_diff(&l, &rl).max(max_diff(&r, &rr));
            assert!(db(d) < -90.0, "{name}, block {bs}: {} dB", db(d));
        }
    }
}

#[test]
fn loaded_samples_swap_in_on_the_audio_thread() {
    let sr = 48_000.0;
    let mut v = preset("Init Sample");
    v[idx("osca_source")] = 1.0;
    let mut x = make(&v, sr);
    let (l0, _) = render_inst(&mut x, &[(0, note_on(60, 0.8, 1))], 4800, 128, sr);
    assert!(peak(&l0) < 1e-6, "no loaded sample yet");
    let tone: Vec<f32> = (0..48_000)
        .flat_map(|i| {
            let s = (std::f32::consts::TAU * 261.63 * i as f32 / 48_000.0).sin() * 0.5;
            [s, s]
        })
        .collect();
    let audio = crate::sources::Audio::from_stereo(tone, 48_000, 1);
    let bank = std::sync::Arc::new(crate::keys::KeysBank::single(&audio, true));
    let data: crate::processor::FxData = Box::new(super::modes::VertexSamples { sample: Some(bank), multi: None });
    let old = x.swap_data(data);
    assert!(old.is_some());
    let (l1, _) = render_inst(&mut x, &[(0, note_on(60, 0.8, 2))], 9600, 128, sr);
    assert!(peak(&l1) > 0.05, "the loaded sample plays");
}

// ------------------------------------------------------------------ clips, rings, user tables

#[test]
fn clips_loop_the_chosen_clip_and_rings_publish() {
    let sr = 48_000.0;
    let v = preset("Clip Bass");
    let mut x = make(&v, sr);
    let beat = 60.0 / 128.0 * sr;
    let mut onsets = vec![];
    let mut last = 0;
    run_probe(&mut x, &[(0, note_on(41, 0.8, 1))], (4.0 * beat) as usize, |t, x, _| {
        let n = x.active_voices();
        if n > last || x.lead_voice().is_some_and(|v| v.held) && onsets.is_empty() && n > 0 {
            onsets.push(t);
        }
        last = n;
        if n > 0 {
            assert!(x.rings().nvoices >= 1);
        }
    });
    // factory clip 1: the first note on the off-beat (half a beat in)
    assert!(!onsets.is_empty());
    assert!((onsets[0] as f32 - 0.5 * beat).abs() < 64.0, "first clip note at {} (beat {beat})", onsets[0]);
}

#[test]
fn user_tables_swap_in_and_play() {
    let sr = 48_000.0;
    let mut v = base();
    v[idx("osca_table")] = 16.0; // User 1
    v[idx("osca_unison")] = 1.0;
    v[idx("cutoff")] = 100.0;
    let mut x = make(&v, sr);
    let (l0, _) = render_inst(&mut x, &[(0, note_on(60, 0.8, 1))], 4800, 128, sr);
    // no user table yet: the last factory table plays
    assert!(rms(&l0[2400..]) > 1e-3);
    let t = super::table_edit::from_formula(8, |p, k| if p < 0.5 - 0.4 * k { 1.0 } else { -1.0 });
    let old = x.swap_data(Box::new(super::table_edit::UserTables::new(vec![t])));
    assert!(old.is_some());
    let (l1, _) = render_inst(&mut x, &[(0, note_on(60, 0.8, 2))], 9600, 128, sr);
    assert!(rms(&l1[4800..]) > 1e-3);
    assert!(max_diff(&l0[2400..4800], &l1[2400..4800]) > 1e-3, "the user table plays");
}

#[test]
fn m2_presets_hold_their_level_at_every_rate() {
    for name in ["Acid Start", "Grain Halo", "Felt Keys", "Harmonic Stab", "Clean Low Grit", "Chord Shape Stab", "Glass Pluck"] {
        let v = preset(name);
        let mut levels = vec![];
        for sr in RATES {
            let n = sr as usize;
            let (l, r) = render_inst(&mut make(&v, sr), &[(0, note_on(48, 0.8, 1)), (n / 2, note_off(48, 1))], n, 256, sr);
            assert!(all_finite(&l) && all_finite(&r), "{name} at {sr}");
            levels.push(db(rms(&l)));
        }
        let spread = levels.iter().cloned().fold(f32::MIN, f32::max) - levels.iter().cloned().fold(f32::MAX, f32::min);
        assert!(spread < 1.5, "{name}: levels across rates {levels:?}");
    }
}

#[test]
fn the_lane_generator_writes_euclid_and_ramps() {
    let mut v = base();
    super::notes::generate_lane(&mut v, 0, super::notes::LaneGen::Euclid(5), 1);
    let hits = (0..16).filter(|&k| v[idx(&format!("lane1_v{}", k + 1))] > 50.0).count();
    assert_eq!(hits, 5);
    super::notes::generate_lane(&mut v, 1, super::notes::LaneGen::Ramp, 1);
    assert_eq!(v[idx("lane2_v1")], -100.0);
    assert_eq!(v[idx("lane2_v16")], 100.0);
}

/// The screen's live wave: silent before a note, at the played position while it sounds, silent
/// again once the voice is gone.
#[test]
fn a_playing_vertex_tells_the_screen_where_its_wave_is() {
    use crate::processor::{InstEvent, InstMsg, Instrument, ProcessCtx};
    let live = std::sync::Arc::new(super::LiveWave::default());
    let mut v = crate::dsp::suite::vstudio::values(&crate::model::VertexState::default());
    v[super::params::index_of("osca_pos").unwrap()] = 40.0;
    v[super::params::index_of("amp_release").unwrap()] = 1.0;
    let mut x = crate::dsp::suite::vstudio::create_live(1, &v, None, 48_000.0, 256, Some(live.clone()));
    let mut run = |ev: &[InstEvent], blocks: usize| {
        for b in 0..blocks {
            let (mut l, mut r) = ([0f32; 256], [0f32; 256]);
            let ctx = ProcessCtx { sample_rate: 48_000.0, bpm: 120.0, beat: 0.0, playing: false };
            x.process(if b == 0 { ev } else { &[] }, &mut l, &mut r, &ctx);
        }
    };
    run(&[], 1);
    assert_eq!(live.get(), None);
    run(&[InstEvent { offset: 0, msg: InstMsg::NoteOn { key: 60, vel: 1.0, id: 1, tuning: 0.0 } }], 8);
    let p = live.get().expect("a voice sounds");
    assert!((p[0] - 0.4).abs() < 0.02, "osc A at {}", p[0]);
    run(&[InstEvent { offset: 0, msg: InstMsg::NoteOff { key: 60, id: 1 } }], 400);
    assert_eq!(live.get(), None);
}
