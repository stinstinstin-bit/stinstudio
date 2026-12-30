//! Vertex's tests: the suite's common checks (table, presets, extremes, fuzz, mode switches,
//! determinism, block sizes, sample rates) and the design doc's M1 checks (Classic
//! bit-identity over every synth and Hybrid preset, pitch across rates, preset levels, CPU).

use super::classic::CLASSIC_PARAM_BASE;
use super::params::{self as pr, dst, src, COUNT};
use super::presets::PRESETS;
use super::*;
use crate::dsp::suite::kit::{check_table, preset_values, to_normalized};
use crate::dsp::suite::testkit::*;
use crate::processor::{InstEvent, InstMsg, Instrument};

fn defaults() -> Vec<f32> {
    let mut v = vec![0f32; COUNT];
    kit::defaults_into(pr::params(), &mut v);
    v
}

fn preset(name: &str) -> Vec<f32> {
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

fn idx(id: &str) -> usize {
    pr::index_of(id).unwrap_or_else(|| panic!("no row {id}"))
}

fn chord(keys: &[u8], at: usize, len: usize) -> Vec<(usize, InstMsg)> {
    let mut e = vec![];
    for (i, &k) in keys.iter().enumerate() {
        e.push((at, note_on(k, 0.8, i as i32 + 1)));
        e.push((at + len, note_off(k, i as i32 + 1)));
    }
    e
}

/// A play-through with controllers: a chord, a bend, the wheel, the pedal, a later note.
fn gestures(sr: f32) -> Vec<(usize, InstMsg)> {
    let s = |t: f32| (t * sr) as usize;
    let mut e = chord(&[48, 55, 63], 0, s(0.6));
    e.push((s(0.05), InstMsg::Bend(0.8)));
    e.push((s(0.15), InstMsg::Bend(0.5)));
    e.push((s(0.2), InstMsg::Control { cc: 1, value: 0.7 }));
    e.push((s(0.3), InstMsg::Control { cc: 64, value: 1.0 }));
    e.push((s(0.35), note_on(70, 0.6, 9)));
    e.push((s(0.4), note_off(70, 9)));
    e.push((s(0.5), InstMsg::Control { cc: 64, value: 0.0 }));
    e.push((s(0.62), note_on(60, 1.0, 10)));
    e.push((s(0.7), note_off(60, 10)));
    e
}

fn is_mono(v: &[f32]) -> bool {
    v[pr::GLOBAL + pr::g::VOICING] >= 0.5
}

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

// ------------------------------------------------------------------ the table and presets

#[test]
fn the_table_is_valid_and_the_face_comes_first() {
    check_table(pr::params()).unwrap();
    let ids: Vec<&str> = pr::params()[..8].iter().map(|d| d.id).collect();
    assert_eq!(ids, ["position", "warp", "cutoff", "resonance", "motion", "spread", "dirt", "space"]);
    for id in ["engine", "osca_mode", "f1_family", "f1_ctype", "f1_model", "noise_type", "arp_mode", "quality"] {
        assert!(pr::params()[idx(id)].options.is_some(), "{id} is a pick row");
    }
}

#[test]
fn parameters_round_trip_and_unknown_ids_are_rejected() {
    let defs = pr::params();
    let mut x = make(&defaults(), 48_000.0);
    let mut g = Lcg(7);
    let mut v = vec![0f32; COUNT];
    random_values(defs, &mut g, &mut v);
    for (i, d) in defs.iter().enumerate() {
        x.set_plugin_param(i as u32, to_normalized(d, v[i]));
    }
    for (i, d) in defs.iter().enumerate() {
        let tol = 1e-4 * (d.max - d.min).abs().max(1.0) as f32;
        assert!((x.values()[i] - v[i]).abs() <= tol, "{}: {} vs {}", d.id, x.values()[i], v[i]);
    }
    let bad = kit::SuitePreset { name: "bad", tags: &[], start_here: false, values: &[("no_such_row", 1.0)] };
    assert!(preset_values(defs, &bad, &mut v).is_err());
    let out_of_range = kit::SuitePreset { name: "bad", tags: &[], start_here: false, values: &[("osca_level", 400.0)] };
    assert!(preset_values(defs, &out_of_range, &mut v).is_err());
    // unknown plugin parameter ids are ignored
    x.set_plugin_param(COUNT as u32 + 5, 0.5);
    x.set_plugin_param(CLASSIC_PARAM_BASE + 9_999, 0.5);
}

#[test]
fn presets_load_and_name_their_macros() {
    assert!(PRESETS.len() >= 12, "{} presets", PRESETS.len());
    let mut names = std::collections::HashSet::new();
    for p in super::presets::list() {
        assert!(names.insert(p.preset.name), "duplicate {}", p.preset.name);
        let mut v = vec![0f32; COUNT];
        preset_values(pr::params(), &p.preset, &mut v).unwrap();
        assert!(p.macros.iter().all(|m| !m.is_empty()));
    }
    assert!(PRESETS.iter().filter(|p| p.preset.start_here).count() >= 12);
}

#[test]
fn every_preset_renders_finite_bounded_and_click_free() {
    let mut bad: Vec<String> = vec![]; // all of them, not the first
    let sr = 48_000.0;
    for p in super::presets::list() {
        let v = preset(p.preset.name);
        let keys: &[u8] = if is_mono(&v) { &[43] } else { &[55, 60, 63] };
        let off = (0.8 * sr) as usize;
        let n = (1.6 * sr) as usize;
        let mut x = make(&v, sr);
        let (l, r) = render_inst(&mut x, &chord(keys, 0, off), n, 128, sr);
        let name = p.preset.name;
        if !(all_finite(&l) && all_finite(&r)) {
            bad.push(format!("{name}"));
        }
        let pk = peak(&l).max(peak(&r));
        if !(pk < 1.5) {
            bad.push(format!("{name}: peak {pk}"));
        }
        if !(rms(&l[..off]) > 1e-3) {
            bad.push(format!("{name}: silent"));
        }
        if x.faults() != 0 {
            bad.push(format!("{name}: faults"));
        }
        // no click: the first samples are no sharper than the attack that follows, and the
        // note-off is no sharper than the sound before it
        for x in [&l, &r] {
            let start = click_score(&x[..48]);
            let attack = click_score(&x[48..4096]);
            if !(start <= 2.0 * attack + 1e-3) {
                bad.push(format!("{name}: start {start} vs attack {attack}"));
            }
            let before = click_score(&x[off - 4096..off]);
            let release = click_score(&x[off..off + 4096]);
            if !(release <= 2.0 * before + 1e-3) {
                bad.push(format!("{name}: release {release} vs before {before}"));
            }
        }
    }
    bad.dedup();
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The doc's levelling probe (C3 for basses and monos, C4 otherwise; velocity 100; held 2 s,
/// 2 s of release): every Start-here preset sits at −18.5 LUFS ±1 and at most −3 dBTP.
#[test]
fn presets_are_levelled() {
    let sr = 48_000.0;
    let mut report = String::new();
    let mut bad = vec![];
    for p in PRESETS.iter().filter(|p| p.preset.start_here) {
        let v = preset(p.preset.name);
        let key = if is_mono(&v) || p.preset.tags.contains(&"bass") { 48 } else { 60 };
        let mut x = make(&v, sr);
        // a held sound is measured as one 2 s note; a pluck or stab (no sustain) as it is
        // played, a hit every eighth at 128 BPM, so its level is the level of the part
        let ev = if v[idx("amp_sustain")] <= 0.0 {
            let step = 60.0 / BPM / 2.0 * sr as f64;
            (0..17)
                .flat_map(|i| {
                    [
                        ((i as f64 * step) as usize, note_on(key, 100.0 / 127.0, 1)),
                        ((i as f64 * step + 0.6 * step) as usize, note_off(key, 1)),
                    ]
                })
                .collect()
        } else {
            vec![(0, note_on(key, 100.0 / 127.0, 1)), ((2.0 * sr) as usize, note_off(key, 1))]
        };
        let (l, r) = render_inst(&mut x, &ev, (4.0 * sr) as usize, 128, sr);
        let (lufs, tp) = crate::poly::lab::loudness(&l, &r, sr);
        report += &format!("{:<16} {lufs:6.1} LUFS {tp:5.1} dBTP\n", p.preset.name);
        if (lufs + 18.5).abs() > 1.0 || tp > -3.0 {
            bad.push(p.preset.name);
        }
    }
    println!("{report}");
    assert!(bad.is_empty(), "off level: {bad:?}\n{report}");
}

// ------------------------------------------------------------------ fuzz and extremes

#[test]
fn every_row_at_its_extremes_stays_finite_and_bounded() {
    let sr = 48_000.0;
    let base = defaults();
    let defs = pr::params();
    let mut x = make(&base, sr);
    let ev = chord(&[36, 60, 96], 0, 3000);
    for (row, val) in extremes(defs) {
        let mut v = base.clone();
        v[row] = val;
        x.set_values(&v);
        x.prepare(sr, 2048);
        let (l, r) = render_inst(&mut x, &ev, 4800, 256, sr);
        let pk = peak(&l).max(peak(&r));
        assert!(all_finite(&l) && all_finite(&r) && pk <= 3.99, "{} = {val}: peak {pk}", defs[row].id);
        assert_eq!(x.faults(), 0, "{} = {val}", defs[row].id);
    }
}

#[test]
fn two_thousand_random_patches_stay_finite_and_bounded() {
    let sr = 48_000.0;
    let defs = pr::params();
    let mut g = Lcg(0xC0FFEE);
    let mut x = make(&defaults(), sr);
    let mut v = vec![0f32; COUNT];
    let mut l = vec![0f32; 256];
    let mut r = vec![0f32; 256];
    let mut over_6db = 0;
    let mut loudest = 0f32;
    for i in 0..2000 {
        random_values(defs, &mut g, &mut v);
        x.set_values(&v);
        let key = 24 + (g.next_u32() % 80) as u8;
        let evs = [
            InstEvent { offset: 0, msg: note_on(key, g.unit(), i) },
            InstEvent { offset: 40, msg: note_on(key + 7, g.unit(), i + 100_000) },
            InstEvent { offset: 100, msg: InstMsg::Bend(g.unit()) },
            InstEvent { offset: 200, msg: note_off(key, i) },
        ];
        for b in 0..3 {
            let e: &[InstEvent] = if b == 0 { &evs } else { &[] };
            x.process(e, &mut l, &mut r, &ctx(sr, 0.0));
            assert!(all_finite(&l) && all_finite(&r), "set {i}");
            let pk = peak(&l).max(peak(&r));
            assert!(pk <= 3.99, "set {i}: {pk}");
            loudest = loudest.max(pk);
            if pk > 2.0 {
                over_6db += 1;
            }
        }
        x.process(&[InstEvent { offset: 0, msg: InstMsg::Control { cc: 123, value: 0.0 } }], &mut l, &mut r, &ctx(sr, 0.0));
    }
    assert_eq!(x.faults(), 0);
    println!("loudest {:.1} dBFS; blocks over +6 dBFS: {over_6db} of 6000", db(loudest));
}

// ------------------------------------------------------------------ switches, determinism, blocks

/// Renders a held chord, changing `row` from `a` to `b` at `at` (None: never). Left channel.
fn switched(base: &[f32], row: usize, a: f32, b: f32, at: Option<usize>, n: usize) -> Vec<f32> {
    let sr = 48_000.0;
    let mut v = base.to_vec();
    v[row] = a;
    let mut x = make(&v, sr);
    let mut out = vec![0f32; n];
    let mut rr = vec![0f32; n];
    let bs = 128;
    let mut pos = 0;
    while pos < n {
        let end = (pos + bs).min(n);
        if at.is_some_and(|t| t >= pos && t < end) {
            let d = &pr::params()[row];
            x.set_plugin_param(row as u32, to_normalized(d, b));
        }
        let ev: Vec<InstEvent> = if pos == 0 {
            [48u8, 55, 63].iter().enumerate().map(|(i, &k)| InstEvent { offset: 0, msg: note_on(k, 0.8, i as i32) }).collect()
        } else {
            vec![]
        };
        x.process(&ev, &mut out[pos..end], &mut rr[pos..end], &ctx(sr, 0.0));
        pos = end;
    }
    out
}

#[test]
fn mode_switches_mid_note_do_not_click() {
    let mut base = defaults();
    base[idx("amp_attack")] = 5.0;
    base[idx("sub_on")] = 1.0;
    base[idx("noise_on")] = 1.0;
    base[idx("noise_level")] = 10.0;
    base[idx("osca_detune")] = 15.0;
    base[idx("cutoff")] = 75.0;
    let cases: &[(&str, f32, f32)] = &[
        ("osca_mode", 0.0, 1.0),
        ("osca_mode", 1.0, 2.0),
        ("osca_mode", 2.0, 0.0),
        ("osca_table", 0.0, 5.0),
        ("osca_unison", 3.0, 8.0),
        ("osca_umode", 0.0, 2.0),
        ("osca_warp1", 0.0, 3.0),
        ("osca_on", 1.0, 0.0),
        ("oscb_on", 0.0, 1.0),
        ("f1_family", 0.0, 1.0),
        ("f1_ctype", 0.0, 2.0),
        ("f1_slope", 1.0, 4.0),
        ("f1_model", 0.0, 4.0),
        ("f1_on", 1.0, 0.0),
        ("sub_wave", 0.0, 3.0),
        ("noise_type", 0.0, 4.0),
        ("quality", 1.0, 2.0),
        ("quality", 1.0, 0.0),
        ("filter_route", 0.0, 3.0),
        ("bus_on", 1.0, 0.0),
        ("m5_dst", dst::filt(0, dst::FCUT) as f32, dst::osc(0, dst::O_POS) as f32),
        ("engine", 0.0, 1.0),
    ];
    let n = 48_000;
    let at = 24_000;
    let (lo, hi) = (at - 64, at + 4096);
    let mut with_b = base.clone();
    with_b[idx("oscb_level")] = 50.0;
    for &(id, a, b) in cases {
        let row = idx(id);
        let base = if id == "oscb_on" { &with_b } else { &base };
        let sw = switched(base, row, a, b, Some(at), n);
        let ua = switched(base, row, a, b, None, n);
        let ub = switched(base, row, b, b, None, n);
        assert!(all_finite(&sw), "{id}");
        let reference = click_score(&ua[lo..hi]).max(click_score(&ub[lo..hi]));
        // an engine switch restrikes the held keys: a note onset is fair there
        let onset = if id == "engine" { click_score(&ub[..4096]) } else { 0.0 };
        let got = click_score(&sw[lo..hi]);
        assert!(got <= 1.5 * reference.max(onset) + 2e-3, "{id} {a}->{b}: {got} vs {reference}");
    }
}

#[test]
fn rendering_is_deterministic() {
    let sr = 48_000.0;
    for name in ["Init Rings", "Reese Rattle", "Bounce Arp", "Phone Choir"] {
        let v = preset(name);
        let a = render_inst(&mut make(&v, sr), &gestures(sr), 48_000, 256, sr);
        let b = render_inst(&mut make(&v, sr), &gestures(sr), 48_000, 256, sr);
        assert!(a == b, "{name}");
    }
}

/// The voice engine and the arp are exact for any block size; with the Main bus on, the
/// output agrees below −90 dBFS.
#[test]
fn block_size_does_not_change_the_sound() {
    let sr = 48_000.0;
    for name in ["Init Rings", "Bounce Arp", "Throat Growl", "Gate Supersaw", "Rubber Stab"] {
        for bus in [false, true] {
            let mut v = preset(name);
            if !bus {
                v[idx("bus_on")] = 0.0;
            }
            let n = 40_000;
            let (rl, rr) = render_inst(&mut make(&v, sr), &gestures(sr), n, 128, sr);
            for bs in BLOCKS {
                let (l, r) = render_inst(&mut make(&v, sr), &gestures(sr), n, bs, sr);
                let d = max_diff(&l, &rl).max(max_diff(&r, &rr));
                if bus {
                    assert!(db(d) < -90.0, "{name} with bus, block {bs}: {} dB", db(d));
                } else {
                    assert!(d == 0.0, "{name}, block {bs}: voice engine not exact ({} dB)", db(d));
                }
            }
        }
    }
}

/// Pitch is right at every rate (±1 cent) and the level holds.
#[test]
fn every_rate_plays_in_tune_at_the_same_level() {
    let mut v = preset("Sine Sub");
    v[idx("bus_on")] = 0.0;
    let mut levels = vec![];
    for sr in RATES {
        let n = (0.6 * sr) as usize;
        let mut x = make(&v, sr);
        let (l, _) = render_inst(&mut x, &[(0, note_on(69, 1.0, 1))], n, 512, sr);
        assert!(all_finite(&l));
        let s = &l[(0.2 * sr) as usize..];
        let f = freq_of(s, sr);
        let cents = 1200.0 * (f / 220.0).log2();
        assert!(cents.abs() < 1.0, "{sr}: {f} Hz ({cents} cents)");
        levels.push(rms(s));
        // and a chord on the Init patch is clean at this rate
        let mut x = make(&defaults(), sr);
        let (l, r) = render_inst(&mut x, &chord(&[48, 60, 67], 0, n / 2), n, 333, sr);
        assert!(all_finite(&l) && all_finite(&r) && peak(&l) < 1.5, "{sr}");
    }
    for w in levels.windows(2) {
        assert!((db(w[0]) - db(w[1])).abs() < 0.5, "{levels:?}");
    }
}

// ------------------------------------------------------------------ voice core

#[test]
fn voices_steal_and_obey_the_limit() {
    let sr = 48_000.0;
    let mut v = defaults();
    v[idx("voices")] = 4.0;
    let mut x = make(&v, sr);
    let mut l = vec![0f32; 512];
    let mut r = vec![0f32; 512];
    let ev: Vec<InstEvent> = (0..10).map(|i| InstEvent { offset: i * 10, msg: note_on(50 + i as u8, 0.8, i as i32) }).collect();
    x.process(&ev, &mut l, &mut r, &ctx(sr, 0.0));
    for _ in 0..4 {
        x.process(&[], &mut l, &mut r, &ctx(sr, 0.0));
    }
    assert_eq!(x.active_voices(), 4);
    assert!(all_finite(&l));
}

#[test]
fn mono_legato_glides_and_does_not_retrigger() {
    let sr = 48_000.0;
    let mut v = preset("Sine Sub");
    v[idx("voicing")] = 2.0;
    v[idx("glide")] = 100.0;
    v[idx("glide_curve")] = 1.0;
    v[idx("bus_on")] = 0.0;
    let ev = vec![(0, note_on(57, 1.0, 1)), (24_000, note_on(69, 1.0, 2)), (60_000, note_off(57, 1)), (70_000, note_off(69, 2))];
    let mut x = make(&v, sr);
    let (l, _) = render_inst(&mut x, &ev, 72_000, 256, sr);
    assert!(x.active_voices() <= 1);
    // the level does not dip at the second note (no retrigger)
    let lvl = |a: usize| rms(&l[a..a + 960]);
    assert!(lvl(24_000) > 0.8 * lvl(22_000), "{} vs {}", lvl(24_000), lvl(22_000));
    // 110 Hz before, 220 Hz once the 100 ms linear glide is over
    assert!((freq_of(&l[14_000..23_000], sr) - 110.0).abs() < 0.5);
    assert!((freq_of(&l[30_000..40_000], sr) - 220.0).abs() < 0.5);
    // and halfway through the glide it is in between
    let mid = freq_of(&l[25_900..26_900], sr);
    assert!(mid > 130.0 && mid < 200.0, "{mid}");
}

#[test]
fn pitch_bend_and_tuning_move_the_pitch() {
    let sr = 48_000.0;
    let mut v = preset("Sine Sub");
    v[idx("bus_on")] = 0.0;
    v[idx("bend_up")] = 12.0;
    let freq = |ev: &[(usize, InstMsg)]| {
        let mut x = make(&v, sr);
        let (l, _) = render_inst(&mut x, ev, 24_000, 128, sr);
        freq_of(&l[9_600..], sr)
    };
    let base = freq(&[(0, note_on(69, 1.0, 1))]);
    let bent = freq(&[(0, InstMsg::Bend(1.0)), (0, note_on(69, 1.0, 1))]);
    let tuned = freq(&[(0, InstMsg::NoteOn { key: 69, vel: 1.0, id: 1, tuning: 50.0 })]);
    assert!((base - 220.0).abs() < 0.3, "{base}");
    assert!((bent / base - 2.0).abs() < 0.01, "{bent}");
    assert!((1200.0 * (tuned / base).log2() - 50.0).abs() < 1.0, "{tuned}");
}

#[test]
fn the_matrix_routes_sources_to_destinations() {
    let sr = 48_000.0;
    // the mod wheel through a free slot opens the filter
    let mut v = defaults();
    v[idx("cutoff")] = 30.0;
    v[idx("m20_src")] = src::WHEEL as f32;
    v[idx("m20_dst")] = dst::filt(0, dst::FCUT) as f32;
    v[idx("m20_amt")] = 60.0;
    let brightness = |wheel: f32| {
        let mut x = make(&v, sr);
        let ev = vec![(0, InstMsg::Control { cc: 1, value: wheel }), (0, note_on(48, 1.0, 1))];
        let (l, _) = render_inst(&mut x, &ev, 24_000, 128, sr);
        let d: Vec<f32> = l.windows(2).map(|w| w[1] - w[0]).collect();
        rms(&d[12_000..]) / rms(&l[12_000..])
    };
    let (open, closed) = (brightness(1.0), brightness(0.0));
    assert!(open > 2.0 * closed, "{open} vs {closed}");
}

#[test]
fn the_arp_plays_on_the_grid() {
    let sr = 48_000.0;
    let mut v = preset("Bounce Arp");
    v[idx("arp_swing")] = 0.0;
    v[idx("bus_on")] = 0.0;
    v[idx("amp_release")] = 1.0;
    let mut x = make(&v, sr);
    let ev = vec![(1000, note_on(60, 1.0, 1)), (1000, note_on(64, 1.0, 2)), (40_000, note_off(60, 1)), (40_000, note_off(64, 2))];
    let (l, _) = render_inst(&mut x, &ev, 48_000, 100, sr);
    // 1/16 at 128 bpm = 5625 samples: an onset at each step from the first key
    let step = 60.0 / BPM * 0.25 * sr as f64;
    for k in 1..6 {
        let t = 1000 + (k as f64 * step).ceil() as usize;
        assert!(rms(&l[t - 300..t - 10]) < 0.5 * rms(&l[t + 10..t + 300]) + 1e-4, "step {k}");
    }
}

// ------------------------------------------------------------------ the Classic engine

/// The built-in synth driven the way the engine drives it, block by block: each block is
/// rendered in the pieces its events cut it into.
fn reference(
    chan: u64,
    patch: &crate::poly::Patch,
    keys: Option<&crate::keys::KeysBank>,
    events: &[(usize, InstMsg)],
    n: usize,
    bs: usize,
    sr: f32,
) -> (Vec<f32>, Vec<f32>) {
    // the engine's audio thread renders with denormals flushed, and so does Vertex
    let _nd = crate::processor::NoDenormals::new();
    let mut s = crate::poly::SynthInst::new(chan, *patch, sr);
    let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
    let mut ev = events.to_vec();
    ev.sort_by_key(|e| e.0);
    let mut k = 0;
    let mut at = 0;
    while at < n {
        let end = (at + bs).min(n);
        let mut pos = at;
        loop {
            while k < ev.len() && ev[k].0 <= pos && ev[k].0 < end {
                match ev[k].1 {
                    InstMsg::NoteOn { key, vel, .. } => s.key_down(key, vel, crate::synth::Dest::Insert(0)),
                    InstMsg::NoteOff { key, .. } => s.key_up(key),
                    InstMsg::Control { cc: 64, value } => s.sustain(value >= 0.5),
                    InstMsg::Control { cc: 1, value } => s.set_wheel(value),
                    InstMsg::Control { .. } => {}
                    InstMsg::Bend(v) => s.set_bend((v - 0.5) * 2.0 * crate::midi::BEND_RANGE),
                }
                k += 1;
            }
            let stop = if k < ev.len() && ev[k].0 < end { ev[k].0 } else { end };
            s.render_layered(&mut l[pos..stop], &mut r[pos..stop], BPM, keys);
            pos = stop;
            if pos >= end {
                break;
            }
        }
        at = end;
    }
    (l, r)
}

/// Renders both sides and asserts bit identity; returns whether the reference made sound (a
/// hybrid preset whose layer is a disk instrument may have its synth part turned down).
fn classic_matches(
    chan: u64,
    name: &str,
    patch: &crate::poly::Patch,
    keys: Option<std::sync::Arc<crate::keys::KeysBank>>,
    bs: usize,
) -> bool {
    let sr = 48_000.0;
    let n = 36_000;
    let ev = gestures(sr);
    let (rl, rr) = reference(chan, patch, keys.as_deref(), &ev, n, bs, sr);
    let mut v = defaults();
    v[idx("engine")] = 1.0;
    let mut x = Vertex::new();
    x.set_channel(chan);
    x.set_values(&v);
    x.set_classic(*patch, keys);
    x.prepare(sr, 2048);
    let (l, r) = render_inst(&mut x, &ev, n, bs, sr);
    let same = l.iter().zip(&rl).all(|(a, b)| a.to_bits() == b.to_bits()) && r.iter().zip(&rr).all(|(a, b)| a.to_bits() == b.to_bits());
    assert!(same, "{name} (block {bs}): not bit-identical, max diff {}", max_diff(&l, &rl).max(max_diff(&r, &rr)));
    rms(&rl) > 0.0
}

#[test]
fn classic_is_bit_identical_for_every_synth_preset() {
    let all = crate::poly::presets::all();
    assert!(all.len() >= 70, "{}", all.len());
    for (i, p) in all.iter().enumerate() {
        assert!(classic_matches(3 + i as u64, p.name, &p.patch, None, [64, 256, 1000][i % 3]), "{}: silent", p.name);
    }
}

#[test]
fn classic_is_bit_identical_for_every_hybrid_preset() {
    let all = crate::poly::hybrid::all();
    assert_eq!(all.len(), 41);
    let (mut with_layer, mut audible) = (0, 0);
    for (i, p) in all.iter().enumerate() {
        // texture layers are rendered here; disk instruments are not in the test tree, so
        // those presets play their synth part (the same on both sides)
        let keys = p.instrument.strip_prefix("tex:").and_then(|id| {
            let info = crate::poly::textures::info(id)?;
            let a = crate::poly::textures::render(id)?;
            Some(std::sync::Arc::new(crate::keys::KeysBank::single(&a, info.held)))
        });
        with_layer += keys.is_some() as usize;
        audible += classic_matches(500 + i as u64, p.name, &p.patch, keys, [128, 512][i % 2]) as usize;
    }
    assert!(with_layer > 0);
    assert!(audible >= all.len() / 2, "only {audible} hybrid presets made sound");
}

#[test]
fn classic_patch_and_layer_swap_on_the_audio_thread() {
    let mut x = make(&defaults(), 48_000.0);
    let p = crate::poly::presets::all()[5].patch;
    let back = x.swap_data(Box::new(classic::ClassicPatch(p))).unwrap();
    assert!(back.downcast::<classic::ClassicPatch>().is_ok());
    let back = x.swap_data(Box::new(classic::ClassicLayer(None))).unwrap();
    assert!(back.downcast::<classic::ClassicLayer>().is_ok());
    let vals: Box<[f32; COUNT]> = kit::values_box::<COUNT>(pr::params());
    let back = x.swap_data(vals).unwrap();
    assert!(back.downcast::<[f32; COUNT]>().is_ok());
    let other = x.swap_data(Box::new(5u32)).unwrap();
    assert!(other.downcast::<u32>().is_ok());
    x.set_plugin_param(CLASSIC_PARAM_BASE, 0.5);
}

#[test]
fn engine_switch_carries_the_held_keys_over() {
    let sr = 48_000.0;
    let mut x = make(&defaults(), sr);
    let mut l = vec![0f32; 1024];
    let mut r = vec![0f32; 1024];
    x.process(&[InstEvent { offset: 0, msg: note_on(60, 0.9, 1) }], &mut l, &mut r, &ctx(sr, 0.0));
    let row = idx("engine");
    x.set_plugin_param(row as u32, 1.0);
    for _ in 0..20 {
        x.process(&[], &mut l, &mut r, &ctx(sr, 0.0));
    }
    assert_eq!(x.active_voices(), 0, "the Full engine let go");
    assert!(rms(&l) > 1e-3, "the Classic engine plays the held key");
    x.set_plugin_param(row as u32, 0.0);
    for _ in 0..20 {
        x.process(&[], &mut l, &mut r, &ctx(sr, 0.0));
    }
    assert_eq!(x.active_voices(), 1);
    assert!(rms(&l) > 1e-3);
}

// ------------------------------------------------------------------ CPU

/// 16 voices of the default patch for 4 s: prints the real-time factor. The ceiling is
/// generous (test builds, shared machines); the doc's §9 budget is for release builds. A timing
/// check: run with `--ignored`.
#[test]
#[ignore]
fn cpu_sixteen_voices_of_the_default_patch() {
    let sr = 48_000.0;
    let mut x = make(&defaults(), sr);
    let n = (4.0 * sr) as usize;
    let keys: Vec<(usize, InstMsg)> = (0..16).map(|i| (0, note_on(40 + 3 * i as u8, 0.8, i))).collect();
    let t = std::time::Instant::now();
    let (l, _) = render_inst(&mut x, &keys, n, 128, sr);
    let secs = t.elapsed().as_secs_f64();
    let rtf = secs / 4.0;
    println!("16 voices, default patch: {:.1} % of real time ({secs:.3} s for 4 s)", rtf * 100.0);
    assert!(all_finite(&l));
    assert_eq!(x.active_voices(), 16);
    let ceiling = if cfg!(debug_assertions) { 2.0 } else { 0.5 };
    assert!(rtf < ceiling, "real-time factor {rtf}");
}
