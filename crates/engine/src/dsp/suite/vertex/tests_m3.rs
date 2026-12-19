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

#[test]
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
    std::fs::write("/home/claude/vm3-table.txt", s).unwrap();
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
fn probe_render(v: &[f32], bass: bool, sr: f32) -> (Vec<f32>, Vec<f32>) {
    let mono = v[pr::GLOBAL + pr::g::VOICING] >= 0.5;
    let key = if mono || bass { 48 } else { 60 };
    let mut x = Vertex::new();
    x.set_values(v);
    x.prepare(sr, 2048);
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
                        let (l, r) = probe_render(&v, bass, sr);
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
    std::fs::write("/home/claude/vm3-levels.txt", s).unwrap();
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
