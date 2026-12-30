//! Vertex M3's tests: every M1 and M2 preset keeps its sound bit for bit, then the M3 checks.

use super::params as pr;
#[allow(unused_imports)]
use super::params::COUNT;
use super::presets::PRESETS;
use super::tests_m2::{fingerprint, preset};
use super::*;
use crate::dsp::suite::testkit::*;
use crate::processor::{InstMsg, Instrument};

#[test]
#[ignore]
fn print_fingerprints() {
    for p in PRESETS {
        println!("    (\"{}\", 0x{:016x}),", p.preset.name, fingerprint(&preset(p.preset.name)));
    }
}

/// The M2 presets' fingerprints, taken on M2's code before any M3 change (the M1 presets are
/// checked by `tests_m2`).
const M2_SOUND: &[(&str, u64)] = &[
    ("Acid Start", 0x78a8d38f68402197),
    ("Square Squelch", 0x8270701e1780fd01),
    ("Warehouse Acid", 0x257694c7ecc03c6f),
    ("Rubber Acid House", 0x892fc21504508bd2),
    ("Twin Acid", 0x440d51a800e55f45),
    ("Clean Low Grit", 0xec988970b6ab2200),
    ("Skippy Sub", 0x1901faf99a6afd06),
    ("Bounce Steps", 0x6e63f4cce9627608),
    ("Step Chords", 0xc721ef249f51f81d),
    ("One Finger Chords", 0x460f9d44b987c976),
    ("Dub Chord", 0x675f4ae2902c22c9),
    ("Gesture Riddim", 0xcecc9a502b302341),
    ("Harmonic Stab", 0xeacaa3e284e50446),
    ("Chord Shape Stab", 0x49442e78560dcdb5),
    ("Felt Keys", 0xde4a9acd604523eb),
    ("Marimba Knock", 0x62b3ad6575a9b4c5),
    ("Glass Pluck", 0xde34746a514cfae9),
    ("Grain Halo", 0xab904756f600913e),
    ("Init Sample", 0xbff9c13c25f71c63),
    ("Init Multisample", 0xf39bf259dd078450),
    ("Clip Bass", 0xf118122f6a18efb2),
];

// The fingerprints were taken on Linux: another system's maths library rounds the last bits of a
// sine or a power differently, so the exact comparison means something there only.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "bit-exact fingerprints of the Linux maths library")]
fn m2_presets_keep_their_sound_bit_for_bit() {
    let mut bad = vec![];
    for &(name, want) in M2_SOUND {
        let got = fingerprint(&preset(name));
        if got != want {
            bad.push((name, format!("0x{got:016x}")));
        }
    }
    assert!(bad.is_empty(), "changed: {bad:?}");
}

#[test]
#[ignore]
fn print_table() {
    let mut s = String::new();
    for (i, d) in pr::params().iter().enumerate() {
        if d.id.starts_with("acid_s") && !d.id.starts_with("acid_s1_")
            || d.id.starts_with('m') && d.id[1..2].parse::<u8>().is_ok() && !d.id.starts_with("m1_")
        {
            continue;
        }
        let o = d.options.map(|o| o.join("|")).unwrap_or_default();
        s += &format!("{i} {} [{}..{} def {} {}] {}\n", d.id, d.min, d.max, d.def, d.unit, o);
    }
    s += "SRC\n";
    for (i, n) in pr::src_names().iter().enumerate() {
        s += &format!("{i}={n}; ");
    }
    s += "\nDST\n";
    for (i, n) in pr::dst_names().iter().enumerate() {
        s += &format!("{i}={n}; ");
    }
    std::fs::write(std::env::temp_dir().join("vertex-table.txt"), s).unwrap();
}

// ------------------------------------------------------------------ the M3 library

/// What the library tests read of one preset: its level by the doc's probe, a coarse spectral
/// picture over time (for the near-duplicate check) and how mono its lows are.
struct Probe {
    name: &'static str,
    tags: &'static [&'static str],
    lufs: f64,
    tp: f64,
    feat: Vec<f32>,
    /// Side energy below 150 Hz relative to mid energy below 150 Hz (dB).
    low_side_db: f32,
}

/// The doc's levelling probe (as `tests::presets_are_levelled`): C3 for basses and monos, C4
/// otherwise, velocity 100; a held sound is one 2 s note, a pluck or stab is played as eighths
/// at 128 BPM.
fn probe_render(v: &[f32], layer_b: Option<Vec<f32>>, bass: bool, sr: f32) -> (Vec<f32>, Vec<f32>) {
    let mono = v[pr::GLOBAL + pr::g::VOICING] >= 0.5;
    let key = if mono || bass { 48 } else { 60 };
    let mut x = Vertex::new();
    x.set_values(v);
    x.prepare(sr, 2048);
    x.set_layer_b(layer_b.as_deref());
    let ev: Vec<(usize, InstMsg)> = if v[pr::index_of("amp_sustain").unwrap()] <= 0.0 {
        let step = 60.0 / BPM / 2.0 * sr as f64;
        (0..17)
            .flat_map(|i| {
                [((i as f64 * step) as usize, note_on(key, 100.0 / 127.0, 1)), ((i as f64 * step + 0.6 * step) as usize, note_off(key, 1))]
            })
            .collect()
    } else {
        vec![(0, note_on(key, 100.0 / 127.0, 1)), ((2.0 * sr) as usize, note_off(key, 1))]
    };
    render_inst(&mut x, &ev, (4.0 * sr) as usize, 128, sr)
}

fn one_pole_lp(x: &[f32], hz: f32, sr: f32) -> Vec<f32> {
    let a = (-std::f32::consts::TAU * hz / sr).exp();
    let (mut y1, mut y2) = (0f32, 0f32);
    x.iter()
        .map(|&s| {
            y1 = s + a * (y1 - s);
            y2 = y1 + a * (y2 - y1);
            y2
        })
        .collect()
}

fn features(m: &[f32], sr: f32) -> Vec<f32> {
    use realfft::RealFftPlanner;
    const N: usize = 4096;
    const BANDS: usize = 20;
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(N);
    let mut buf = fft.make_input_vec();
    let mut spec = fft.make_output_vec();
    let segs = [(0.0, 0.3), (0.3, 1.5), (1.5, 2.5), (2.5, 3.9)];
    let edges: Vec<f32> = (0..=BANDS).map(|i| 40.0 * (16_000f32 / 40.0).powf(i as f32 / BANDS as f32)).collect();
    let mut out = vec![0f32; segs.len() * BANDS];
    for (si, &(a, b)) in segs.iter().enumerate() {
        let (s0, s1) = ((a * sr) as usize, (b * sr) as usize);
        let mut at = s0;
        while at + N <= s1.max(s0 + N).min(m.len()) {
            for i in 0..N {
                let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos();
                buf[i] = m[at + i] * w;
            }
            fft.process(&mut buf, &mut spec).unwrap();
            for (k, c) in spec.iter().enumerate() {
                let f = k as f32 * sr / N as f32;
                if let Some(bi) = edges.windows(2).position(|e| f >= e[0] && f < e[1]) {
                    out[si * BANDS + bi] += c.norm_sqr();
                }
            }
            at += N / 2;
        }
    }
    let total: f32 = out.iter().sum::<f32>().max(1e-20);
    out.iter().map(|p| (10.0 * (p / total).max(1e-8).log10()).max(-60.0)).collect()
}

fn library() -> &'static [Probe] {
    static L: std::sync::OnceLock<Vec<Probe>> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        let sr = 48_000.0;
        let all: Vec<_> = super::presets::list().collect();
        let mut out: Vec<Option<Probe>> = (0..all.len()).map(|_| None).collect();
        std::thread::scope(|s| {
            for (ci, chunk) in out.chunks_mut(all.len().div_ceil(4)).enumerate() {
                let all = &all;
                s.spawn(move || {
                    let base = ci * all.len().div_ceil(4);
                    for (k, slot) in chunk.iter_mut().enumerate() {
                        let p = all[base + k];
                        let v = preset(p.preset.name);
                        let bass = p.preset.tags.contains(&"bass");
                        let (l, r) = probe_render(&v, super::presets::layer_b(p.preset.name), bass, sr);
                        let (lufs, tp) = crate::poly::lab::loudness(&l, &r, sr);
                        let m: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
                        let sd: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a - b)).collect();
                        let (lm, ls) = (one_pole_lp(&m, 150.0, sr), one_pole_lp(&sd, 150.0, sr));
                        let e = |x: &[f32]| x.iter().map(|s| s * s).sum::<f32>().max(1e-20);
                        *slot = Some(Probe {
                            name: p.preset.name,
                            tags: p.preset.tags,
                            lufs,
                            tp,
                            feat: features(&m, sr),
                            low_side_db: 10.0 * (e(&ls) / e(&lm)).log10(),
                        });
                    }
                });
            }
        });
        out.into_iter().map(|p| p.unwrap()).collect()
    })
}

/// Off by default: prints each preset's level (the trim each needs is −18.5 minus it).
#[test]
#[ignore]
fn measure_levels() {
    let mut s = String::new();
    for p in library() {
        s += &format!("{}\t{:.2}\t{:.2}\n", p.name, p.lufs, p.tp);
    }
    std::fs::write(std::env::temp_dir().join("vertex-levels.txt"), s).unwrap();
}

#[test]
fn layered_presets_have_their_layer_b() {
    for (name, base, _) in super::presets_m3b::LAYER_B {
        assert!(super::presets::find(name).is_some() && super::presets::find(base).is_some(), "{name}");
        assert!(super::presets::layer_b(name).is_some(), "{name}");
    }
}

#[test]
fn the_library_has_about_two_hundred_presets_with_unique_names() {
    let names: Vec<_> = super::presets::list().map(|p| p.preset.name).collect();
    let set: std::collections::HashSet<_> = names.iter().collect();
    assert_eq!(set.len(), names.len(), "duplicate names");
    assert!(names.len() >= 200, "{} presets", names.len());
}

/// Every M3 preset sits at −18.5 LUFS ±1 and at most −3 dBTP by the doc's probe (M1's and M2's
/// Start-here presets are checked by `tests::presets_are_levelled`).
#[test]
fn m3_presets_are_levelled() {
    let m3: std::collections::HashSet<_> =
        super::presets_m3::HOUSE.iter().chain(super::presets_m3b::CLASSIC).map(|p| p.preset.name).collect();
    let bad: Vec<_> = library()
        .iter()
        .filter(|p| m3.contains(p.name) && ((p.lufs + 18.5).abs() > 1.0 || p.tp > -3.0))
        .map(|p| format!("{} {:.1} LUFS {:.1} dBTP", p.name, p.lufs, p.tp))
        .collect();
    assert!(bad.is_empty(), "off level: {bad:#?}");
}

/// The rap library is levelled like M3's; its effects (risers, impacts) only have to be heard and stay clear of full scale.
#[test]
fn rap_presets_are_levelled() {
    let mut bad = vec![];
    for p in library().iter() {
        let Some(r) = super::presets_rap::RAP.iter().find(|r| r.preset.name == p.name) else { continue };
        let fx = r.preset.tags.contains(&"fx");
        println!(
            "RAP|{}|{}|{:.2}|{:.2}|{:.1}|{}",
            p.name,
            r.preset.tags[1],
            p.lufs,
            p.tp,
            p.low_side_db,
            r.preset.values.iter().find(|v| v.0 == "trim").map_or(0.0, |v| v.1)
        );
        let off = if fx {
            p.lufs < -34.0 || p.tp > -3.0
        } else {
            p.lufs > -17.5 || p.tp > -3.0 || p.lufs < -23.5 /* short, peaky ones may stay a little under */
        };
        if off || r.preset.tags.contains(&"bass") && p.low_side_db > -30.0 {
            bad.push(format!("{} {:.1} LUFS {:.1} dBTP lows {:.0}", p.name, p.lufs, p.tp, p.low_side_db));
        }
    }
    assert!(bad.is_empty(), "off: {bad:#?}");
}

/// A bass sits in a house mix only if its lows are mono: below 150 Hz the side signal stays
/// 30 dB under the mid for every M3 preset tagged "bass" (M1's and M2's keep their sound).
#[test]
fn bass_presets_keep_their_lows_mono() {
    let m3: std::collections::HashSet<_> =
        super::presets_m3::HOUSE.iter().chain(super::presets_m3b::CLASSIC).map(|p| p.preset.name).collect();
    let bad: Vec<_> = library()
        .iter()
        .filter(|p| m3.contains(p.name) && p.tags.contains(&"bass") && p.low_side_db > -30.0)
        .map(|p| format!("{} {:.1} dB", p.name, p.low_side_db))
        .collect();
    assert!(bad.is_empty(), "wide lows: {bad:#?}");
}

/// No two presets render alike: the spectral picture over time (4 segments × 20 bands, level
/// normalised) of every pair differs by at least 1.2 dB on average. (The picture is coarse:
/// it misses glide, beating and note-module behaviour, so it only catches true look-alikes;
/// measured, clearly different patches sit from about 1.4 dB up.)
#[test]
fn no_two_presets_sound_alike() {
    let lib = library();
    let mut close = vec![];
    let mut min = (f32::MAX, "", "");
    for i in 0..lib.len() {
        for j in i + 1..lib.len() {
            let d = lib[i].feat.iter().zip(&lib[j].feat).map(|(a, b)| (a - b).abs()).sum::<f32>() / lib[i].feat.len() as f32;
            if d < min.0 {
                min = (d, lib[i].name, lib[j].name);
            }
            if d < 1.2 {
                close.push(format!("{} / {}: {d:.2} dB", lib[i].name, lib[j].name));
            }
        }
    }
    println!("closest pair: {} / {} at {:.2} dB", min.1, min.2, min.0);
    assert!(close.is_empty(), "near-duplicates: {close:#?}");
}

// ------------------------------------------------------------------ MPE, tuning, note output

use super::mpe::{ExprEvent, ExprKind, ALL_NOTES};
use crate::processor::InstEvent;

fn vidx(id: &str) -> usize {
    pr::index_of(id).unwrap_or_else(|| panic!("no row {id}"))
}

fn base() -> Vec<f32> {
    let mut v = vec![0f32; pr::COUNT];
    kit::defaults_into(pr::params(), &mut v);
    v
}

/// A plain sine patch (Analog sine, no unison, no effects) for pitch checks.
fn sine_patch() -> Vec<f32> {
    let mut v = base();
    for (id, x) in [("osca_mode", 1.0), ("osca_wave", 4.0), ("osca_unison", 1.0), ("spread", 0.0), ("space", 0.0), ("osca_rand", 0.0)] {
        v[vidx(id)] = x;
    }
    v
}

fn make_v(v: &[f32], sr: f32) -> Vertex {
    let mut x = Vertex::new();
    x.set_values(v);
    x.prepare(sr, 2048);
    x
}

/// Renders with per-note expression, in blocks of `bs`, events at absolute frames.
fn render_expr(
    x: &mut Vertex,
    ev: &[(usize, InstMsg)],
    ex: &[(usize, i32, ExprKind, f32)],
    n: usize,
    bs: usize,
    sr: f32,
) -> (Vec<f32>, Vec<f32>) {
    let ctx = ctx(sr, 0.0);
    let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
    let mut at = 0;
    while at < n {
        let m = bs.min(n - at);
        let e: Vec<InstEvent> =
            ev.iter().filter(|e| e.0 >= at && e.0 < at + m).map(|e| InstEvent { offset: (e.0 - at) as u32, msg: e.1 }).collect();
        let x2: Vec<ExprEvent> = ex
            .iter()
            .filter(|e| e.0 >= at && e.0 < at + m)
            .map(|e| ExprEvent { offset: (e.0 - at) as u32, id: e.1, kind: e.2, value: e.3 })
            .collect();
        x.process_expr(&e, &x2, &mut l[at..at + m], &mut r[at..at + m], &ctx);
        at += m;
    }
    (l, r)
}

fn freq(s: &[f32], sr: f32) -> f64 {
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
fn per_note_expression_reaches_only_its_own_voice() {
    let sr = 48_000.0;
    let mut x = make_v(&base(), sr);
    let ev = [(0, note_on(60, 0.8, 1)), (0, note_on(64, 0.8, 2))];
    let ex = [(100, 2, ExprKind::Pressure, 0.8), (100, 1, ExprKind::Bend, 0.5), (200, 2, ExprKind::Timbre, 0.3)];
    render_expr(&mut x, &ev, &ex, 1024, 128, sr);
    let v1 = x.voices.iter().find(|v| v.on && v.id == 1).unwrap();
    let v2 = x.voices.iter().find(|v| v.on && v.id == 2).unwrap();
    assert_eq!((v1.xpress, v1.xbend_st, v1.xtimb), (0.0, 24.0, 0.0));
    assert_eq!((v2.xpress, v2.xbend_st, v2.xtimb), (0.8, 0.0, 0.3));
    // the bend moves that note's pitch by its share of the MPE bend range
    let mut v = sine_patch();
    v[vidx("mpe_bend")] = 24.0;
    let mut x = make_v(&v, sr);
    let ev = [(0, note_on(57, 0.8, 7))];
    let ex = [(0, 7, ExprKind::Bend, 2.0 / 24.0)];
    let (l, _) = render_expr(&mut x, &ev, &ex, 24_000, 256, sr);
    let f = freq(&l[4800..], sr);
    assert!(cents(f, 220.0 * 2f64.powf(2.0 / 12.0)).abs() < 1.0, "{f}");
    // pressure as a matrix source: louder with more pressure
    let mut v = base();
    v[vidx("m11_src")] = super::params::src::PRESSURE as f32;
    v[vidx("m11_dst")] = super::params::dst::AMP as f32;
    v[vidx("m11_amt")] = -80.0;
    let quiet = rms(&render_expr(&mut make_v(&v, sr), &ev, &[(0, 7, ExprKind::Pressure, 1.0)], 9600, 128, sr).0[4800..]);
    let loud = rms(&render_expr(&mut make_v(&v, sr), &ev, &[(0, 7, ExprKind::Pressure, 0.0)], 9600, 128, sr).0[4800..]);
    assert!(loud > 2.0 * quiet, "{loud} {quiet}");
    // channel pressure drives Aftertouch for everyone
    let mut x = make_v(&base(), sr);
    render_expr(&mut x, &ev, &[(0, ALL_NOTES, ExprKind::Pressure, 1.0)], 4800, 128, sr);
    assert!(x.ctl.at_v > 0.9 && x.fd.glob[super::params::src::AFTERTOUCH] > 0.9);
}

#[test]
fn tuning_retunes_the_notes_and_equal_changes_nothing() {
    let sr = 48_000.0;
    let ev = [(0, note_on(67, 0.8, 1))];
    let pitch = |v: &[f32], data: Option<Box<super::tuning::TuningTable>>| {
        let mut x = make_v(v, sr);
        if let Some(d) = data {
            x.swap_data(d);
        }
        let (l, _) = render_inst(&mut x, &ev, 48_000, 256, sr);
        (freq(&l[4800..], sr), l)
    };
    let (et, et_l) = pitch(&sine_patch(), None);
    assert!(cents(et, 391.995).abs() < 0.5);
    let mut v = sine_patch();
    v[vidx("tuning")] = 2.0; // Just, in C
    let (just, _) = pitch(&v, None);
    assert!((cents(just, et) - 1.955).abs() < 0.3, "{}", cents(just, et));
    v[vidx("tuning_amount")] = 50.0;
    let (half, _) = pitch(&v, None);
    assert!((cents(half, et) - 0.98).abs() < 0.3, "{}", cents(half, et));
    let mut t = super::tuning::TuningTable::default();
    t.cents[67] = 50.0;
    let mut v = sine_patch();
    v[vidx("tuning")] = 1.0; // the loaded table
    let (loaded, _) = pitch(&v, Some(Box::new(t)));
    assert!((cents(loaded, et) - 50.0).abs() < 0.3);
    // Equal with a table loaded is the untouched sound, bit for bit
    let mut t = super::tuning::TuningTable::default();
    t.cents[67] = 50.0;
    let (_, eq_l) = pitch(&sine_patch(), Some(Box::new(t)));
    assert_eq!(et_l, eq_l);
}

/// Note output: the notes played, at the frames they play, whatever the block size.
#[test]
fn note_output_matches_what_plays() {
    let sr = 48_000.0;
    let collect = |v: &[f32], ev: &[(usize, InstMsg)], bs: usize| {
        let mut x = make_v(v, sr);
        let ctx = ctx(sr, 0.0);
        let n = 48_000;
        let (mut l, mut r) = (vec![0f32; bs], vec![0f32; bs]);
        let mut out = vec![];
        let mut at = 0;
        while at < n {
            let m = bs.min(n - at);
            let e: Vec<InstEvent> =
                ev.iter().filter(|e| e.0 >= at && e.0 < at + m).map(|e| InstEvent { offset: (e.0 - at) as u32, msg: e.1 }).collect();
            x.process(&e, &mut l[..m], &mut r[..m], &ctx);
            out.extend(x.note_out().iter().map(|e| (at + e.offset as usize, e.msg)));
            at += m;
        }
        out
    };
    // played keys pass straight through
    let ev = [(100, note_on(60, 0.7, 1)), (3000, note_off(60, 1))];
    let out = collect(&base(), &ev, 128);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].0, 100);
    assert!(matches!(out[0].1, InstMsg::NoteOn { key: 60, .. }));
    assert_eq!(out[1].0, 3000);
    // the arp's notes, on the grid, the same at every block size
    let mut v = base();
    v[vidx("arp_mode")] = 1.0;
    let ev = [(0, note_on(60, 0.7, 1)), (0, note_on(64, 0.7, 2)), (40_000, note_off(60, 1)), (40_000, note_off(64, 2))];
    let a = collect(&v, &ev, 64);
    let b = collect(&v, &ev, 512);
    assert_eq!(a, b);
    let ons: Vec<usize> = a.iter().filter(|e| matches!(e.1, InstMsg::NoteOn { .. })).map(|e| e.0).collect();
    assert!(ons.len() > 6);
    let step = 60.0 / BPM / 4.0 * sr as f64;
    for w in ons.windows(2) {
        assert!(((w[1] - w[0]) as f64 - step).abs() <= 1.0, "{:?}", &ons[..6]);
    }
}

// ------------------------------------------------------------------ Layers, Morph, multi-out

fn layered(a: &[f32], b: &[f32], sr: f32) -> Vertex {
    let mut x = make_v(a, sr);
    x.set_layer_b(Some(b));
    x
}

fn saw_patch() -> Vec<f32> {
    let mut v = sine_patch();
    v[vidx("osca_wave")] = 0.0;
    v
}

#[test]
fn single_with_a_layer_loaded_is_the_engine_alone_bit_for_bit() {
    let sr = 48_000.0;
    let ev = [(0, note_on(60, 0.8, 1)), (9000, note_off(60, 1))];
    let a = render_inst(&mut make_v(&base(), sr), &ev, 24_000, 128, sr);
    let b = render_inst(&mut layered(&base(), &saw_patch(), sr), &ev, 24_000, 128, sr);
    assert_eq!(a, b);
}

#[test]
fn layers_route_each_note_to_its_layer() {
    let sr = 48_000.0;
    let count = |mode: f32, ev: &[(usize, InstMsg)], setup: &dyn Fn(&mut Vec<f32>)| {
        let mut a = sine_patch();
        a[vidx("layer_mode")] = mode;
        setup(&mut a);
        let mut x = layered(&a, &saw_patch(), sr);
        render_inst(&mut x, ev, 2048, 128, sr);
        (x.active_voices(), x.layer_b().unwrap().active_voices())
    };
    let low_high = [(0, note_on(48, 0.5, 1)), (0, note_on(72, 0.5, 2)), (0, note_on(74, 0.95, 3))];
    assert_eq!(count(1.0, &low_high, &|_| {}), (1, 2), "split at 60");
    assert_eq!(count(2.0, &low_high, &|_| {}), (3, 3), "stack");
    assert_eq!(count(3.0, &low_high, &|_| {}), (2, 1), "velocity");
    let chan = [(0, note_on(60, 0.5, 1 << 16 | 1)), (0, note_on(62, 0.5, 1)), (0, note_on(64, 0.5, 1 << 16 | 2))];
    assert_eq!(count(4.0, &chan, &|_| {}), (1, 2), "channel 2");
    // note-offs follow their note to its layer
    let mut a = sine_patch();
    a[vidx("layer_mode")] = 1.0;
    a[vidx("amp_release")] = 1.0;
    let mut x = layered(&a, &saw_patch(), sr);
    render_inst(&mut x, &[(0, note_on(72, 0.5, 1)), (512, note_off(72, 1))], 9600, 128, sr);
    assert_eq!(x.layer_b().unwrap().active_voices(), 0);
}

/// Two-voice acid: in Stack with the note feed, Layer B plays Layer A's Acid pattern (its
/// slides and accents) on its own voice.
#[test]
fn stack_feeds_layer_b_from_layer_a_s_note_module() {
    let sr = 48_000.0;
    let mut a = preset("Acid Start");
    a[vidx("layer_mode")] = 2.0;
    let mut b = preset("Acid Voice Only");
    b[vidx("osca_oct")] = -1.0;
    let mut x = layered(&a, &b, sr);
    let ctx = ctx(sr, 0.0);
    let (mut l, mut r) = (vec![0f32; 256], vec![0f32; 256]);
    let mut a_ons = 0;
    for blk in 0..200 {
        let e = if blk == 0 { vec![InstEvent { offset: 0, msg: note_on(48, 0.8, 1) }] } else { vec![] };
        x.process(&e, &mut l, &mut r, &ctx);
        a_ons += x.note_out().iter().filter(|e| matches!(e.msg, InstMsg::NoteOn { .. })).count();
        assert!(all_finite(&l) && all_finite(&r));
    }
    let lb = x.layer_b().unwrap();
    assert!(a_ons >= 8, "{a_ons}");
    assert!(lb.active_voices() > 0 && lb.lead_voice().is_some());
    // B plays the line an octave down: its lead voice key matches A's newest note
    assert_eq!(lb.lead_voice().unwrap().key, x.lead_voice().unwrap().key);
}

#[test]
fn morph_interpolates_and_crossfades_structure_without_clicks() {
    let sr = 48_000.0;
    let ev = [(0, note_on(57, 0.8, 1))];
    // one structure: morph 0 is patch A bit for bit, morph 1 settles on patch B
    let mut a = saw_patch();
    a[vidx("cutoff")] = 40.0;
    a[vidx("layer_mode")] = 5.0;
    let mut b = saw_patch();
    b[vidx("cutoff")] = 85.0;
    let mut plain = a.clone();
    plain[vidx("layer_mode")] = 0.0;
    let ref_a = render_inst(&mut make_v(&plain, sr), &ev, 24_000, 128, sr);
    assert_eq!(render_inst(&mut layered(&a, &b, sr), &ev, 24_000, 128, sr), ref_a);
    let mut a1 = a.clone();
    a1[vidx("morph")] = 100.0;
    let (ml, _) = render_inst(&mut layered(&a1, &b, sr), &ev, 48_000, 128, sr);
    let (bl, _) = render_inst(&mut make_v(&b, sr), &ev, 48_000, 128, sr);
    let d: Vec<f32> = ml[24_000..].iter().zip(&bl[24_000..]).map(|(x, y)| x - y).collect();
    assert!(rms(&d) < 0.01 * rms(&bl[24_000..]), "{} vs {}", rms(&d), rms(&bl[24_000..]));
    // two structures (an Analog saw and a wavetable with unison): both play, and a full sweep
    // of the morph knob mid-note is click-free
    let mut b2 = base();
    b2[vidx("osca_unison")] = 5.0;
    let mut x = layered(&a, &b2, sr);
    let ctx = ctx(sr, 0.0);
    let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
    let mut all = vec![];
    for blk in 0..400 {
        if (100..300).contains(&blk) {
            x.set_plugin_param(vidx("morph") as u32, (blk - 100) as f32 / 200.0);
        }
        let e = if blk == 0 { vec![InstEvent { offset: 0, msg: note_on(57, 0.8, 1) }] } else { vec![] };
        x.process(&e, &mut l, &mut r, &ctx);
        all.extend_from_slice(&l);
    }
    assert!(x.layer_b().unwrap().active_voices() > 0);
    let sweep = click_score(&all[100 * 128..300 * 128]);
    let steady = click_score(&all[20 * 128..100 * 128]).max(click_score(&all[300 * 128..]));
    assert!(sweep <= 2.0 * steady + 1e-3, "sweep {sweep} steady {steady}");
}

#[test]
fn multi_out_stems_sum_to_the_main_mix() {
    let sr = 48_000.0;
    let mut a = saw_patch();
    a[vidx("layer_mode")] = 2.0;
    a[vidx("layer_b_level")] = -6.0;
    a[vidx("voice_split")] = 1.0;
    a[vidx("osca_oct")] = -1.0;
    let mut x = layered(&a, &sine_patch(), sr);
    let ctx = ctx(sr, 0.0);
    let n = 256;
    let mut bufs = vec![vec![0f32; n]; 8];
    let mut lows = 0.0;
    for blk in 0..40 {
        let e = if blk == 0 { vec![InstEvent { offset: 0, msg: note_on(45, 0.6, 1) }] } else { vec![] };
        let [l, r, al, ar, bl, br, ll, lr] = &mut bufs[..] else { unreachable!() };
        let mut out = MultiOut { a: (al, ar), b: (bl, br), low: (ll, lr) };
        x.process_multi(&e, &[], l, r, &mut out, &ctx);
        for i in 0..n {
            assert!((bufs[0][i] - bufs[2][i] - bufs[4][i]).abs() < 1e-5);
            assert!((bufs[1][i] - bufs[3][i] - bufs[5][i]).abs() < 1e-5);
            assert_eq!(bufs[6][i], bufs[7][i]);
        }
        lows += rms(&bufs[6]);
    }
    assert!(lows > 0.0, "the voice split's lows reach the Low pair");
}

// ------------------------------------------------------------------ Input

/// Input mode: the voice plays the audio it is given (gated by its envelope), rings it at the
/// note's pitch as Position rises, and is silent without input or without a note.
#[test]
fn input_mode_plays_the_audio_it_is_given() {
    let sr = 48_000.0;
    let mut v = base();
    for (id, x) in [("osca_mode", 10.0), ("osca_unison", 1.0), ("spread", 0.0), ("space", 0.0), ("osca_pos", 0.0), ("osca_level", 100.0)] {
        v[vidx(id)] = x;
    }
    let run = |v: &[f32], with_input: bool, note: bool| {
        let mut x = make_v(v, sr);
        let ctx = ctx(sr, 0.0);
        let n = 256;
        let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
        let mut out = vec![];
        let mut ph = 0f32;
        for blk in 0..60 {
            let src: Vec<f32> = (0..n)
                .map(|_| {
                    ph = (ph + 330.0 / sr).fract();
                    0.5 * (std::f32::consts::TAU * ph).sin()
                })
                .collect();
            if with_input {
                x.set_input(&src, &src);
            }
            let e = if blk == 0 && note { vec![InstEvent { offset: 0, msg: note_on(60, 0.8, 1) }] } else { vec![] };
            x.process(&e, &mut l, &mut r, &ctx);
            assert!(all_finite(&l) && all_finite(&r));
            out.extend_from_slice(&l);
        }
        out
    };
    let played = run(&v, true, true);
    assert!(rms(&played[4800..]) > 0.05, "{}", rms(&played[4800..]));
    // the plain input keeps its pitch
    assert!(cents(freq(&played[4800..], sr), 330.0).abs() < 5.0);
    assert!(rms(&run(&v, false, true)) < 1e-6, "no input, no sound");
    assert!(rms(&run(&v, true, false)) < 1e-6, "no note, no sound");
    // fully ringed: the 330 Hz input times a C4 sine moves the energy off 330 Hz
    let mut ringed = v.clone();
    ringed[vidx("osca_pos")] = 100.0;
    let y = run(&ringed, true, true);
    assert!(rms(&y[4800..]) > 0.02 && cents(freq(&y[4800..], sr), 330.0).abs() > 50.0);
}

/// M3 fix: the first user table is choice 17 ("User 1"), not an internal analog shape.
#[test]
fn user_table_choices_reach_the_user_tables() {
    let sr = 48_000.0;
    let mut v = sine_patch();
    v[vidx("osca_mode")] = 0.0;
    v[vidx("osca_table")] = 16.0;
    v[vidx("osca_pos")] = 0.0;
    let mut x = make_v(&v, sr);
    // a user table of a pure sine: the output has no harmonics
    x.swap_data(Box::new(super::table_edit::UserTables::new(vec![super::table_edit::from_harmonics(&[vec![1.0]])])));
    let (l, _) = render_inst(&mut x, &[(0, note_on(57, 0.8, 1))], 9600, 128, sr);
    let y = &l[4800..];
    // a sine's second difference is small next to a saw's
    let d2 = y.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0f32, f32::max);
    assert!(d2 < 0.01 * peak(y).max(1e-6) * 10.0, "{d2} vs {}", peak(y));
}

// ------------------------------------------------------------------ Suite slot

/// A stand-in hosted engine: halves the level.
struct Half;
impl crate::processor::Processor for Half {
    fn prepare(&mut self, _: f32, _: usize) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32], _: &crate::processor::ProcessCtx) {
        l.iter_mut().chain(r.iter_mut()).for_each(|x| *x *= 0.5);
    }
}

fn with_suite(v: &[f32], engine: Box<dyn crate::processor::Processor>, sr: f32) -> Vertex {
    let mut x = make_v(v, sr);
    x.swap_data(Box::new(super::suite_slot::SuiteSlotData { slot: 0, engine: Some(engine) }));
    x
}

#[test]
fn the_suite_slot_hosts_an_engine_at_its_place() {
    let sr = 48_000.0;
    let ev = [(0, note_on(57, 0.8, 1))];
    let dry = render_inst(&mut make_v(&saw_patch(), sr), &ev, 24_000, 128, sr).0;
    // loaded but Off: untouched, bit for bit
    assert_eq!(render_inst(&mut with_suite(&saw_patch(), Box::new(Half), sr), &ev, 24_000, 128, sr).0, dry);
    // Main: half the level once faded in
    let mut v = saw_patch();
    v[vidx("suite1_pos")] = 1.0;
    let half = render_inst(&mut with_suite(&v, Box::new(Half), sr), &ev, 24_000, 128, sr).0;
    let ratio = rms(&half[9600..]) / rms(&dry[9600..]);
    assert!((ratio - 0.5).abs() < 0.01, "{ratio}");
    // mix 50 %: three quarters
    v[vidx("suite1_mix")] = 50.0;
    let mixed = render_inst(&mut with_suite(&v, Box::new(Half), sr), &ev, 24_000, 128, sr).0;
    assert!((rms(&mixed[9600..]) / rms(&dry[9600..]) - 0.75).abs() < 0.01);
    // on Bus A's return: only what is sent there
    let mut v = saw_patch();
    v[vidx("suite1_pos")] = 2.0;
    v[vidx("busa_send")] = 100.0;
    v[vidx("busa_s1_type")] = 14.0; // Gain
    let bus = render_inst(&mut with_suite(&v, Box::new(Half), sr), &ev, 24_000, 128, sr).0;
    v[vidx("suite1_pos")] = 0.0;
    let bus_dry = render_inst(&mut make_v(&v, sr), &ev, 24_000, 128, sr).0;
    assert!(rms(&bus[9600..]) < rms(&bus_dry[9600..]) && rms(&bus[9600..]) > rms(&dry[9600..]));
}

/// Forge's own engine in the slot (the suite's drive, hosted with the patch), moved between
/// places mid-note without a click.
#[test]
fn forge_runs_in_the_suite_slot_and_moves_without_clicks() {
    let sr = 48_000.0;
    let mut forge = crate::dsp::suite::forge::Forge::new();
    crate::processor::Processor::prepare(&mut forge, sr, super::TICK);
    let mut v = saw_patch();
    v[vidx("suite1_pos")] = 1.0;
    v[vidx("busa_send")] = 60.0;
    let mut x = with_suite(&v, Box::new(forge), sr);
    let ctx = ctx(sr, 0.0);
    let (mut l, mut r) = (vec![0f32; 128], vec![0f32; 128]);
    let mut all = vec![];
    for blk in 0..300 {
        if blk == 120 {
            x.set_plugin_param(vidx("suite1_pos") as u32, 2.0 / 3.0); // to Bus A
        }
        let e = if blk == 0 { vec![InstEvent { offset: 0, msg: note_on(57, 0.8, 1) }] } else { vec![] };
        x.process(&e, &mut l, &mut r, &ctx);
        assert!(all_finite(&l) && all_finite(&r));
        all.extend_from_slice(&l);
    }
    assert!(rms(&all[24_000..]) > 1e-3);
    let mv = click_score(&all[118 * 128..126 * 128]);
    let steady = click_score(&all[60 * 128..118 * 128]).max(click_score(&all[160 * 128..]));
    assert!(mv <= 2.0 * steady + 1e-3, "move {mv} steady {steady}");
}
